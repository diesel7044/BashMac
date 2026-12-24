#![cfg(target_os = "macos")]
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU32, Ordering},
};
const BIN: &str = env!("CARGO_BIN_EXE_bashmac");
static SEQ: AtomicU32 = AtomicU32::new(0);
struct Case {
    root: PathBuf,
    sh: PathBuf,
    cloud: PathBuf,
}
impl Case {
    fn new() -> Self {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "bashmac-auto-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let sh = root.join("links");
        let cloud = root.join("test provider");
        fs::create_dir(&cloud).unwrap();
        let c = Self { root, sh, cloud };
        assert!(c
            .base()
            .args(["pilot", "prepare"])
            .arg(&c.sh)
            .status()
            .unwrap()
            .success());
        c
    }
    fn base(&self) -> Command {
        let mut c = Command::new(BIN);
        c.current_dir(&self.root);
        c
    }
    fn profile(&self) -> Command {
        let mut c = self.base();
        c.args(["pilot", "supervise"])
            .arg(&self.sh)
            .arg("--provider")
            .arg(&self.cloud)
            .arg("--");
        c
    }
    fn ssh(&self) -> Command {
        let mut c = self.base();
        c.args(["pilot", "ssh-entry"])
            .arg(&self.sh)
            .arg("--provider")
            .arg(&self.cloud);
        c
    }
    fn outside(&self) -> PathBuf {
        let p = self.root.join("local");
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
} // only fixtures created by this process
fn msg(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn resolved(base: &Path, f: &str) -> PathBuf {
    base.join(f)
}
#[test]
fn native_local_recursive_grep_and_bsd_find_work_without_wrapping_each_command() {
    let t = Case::new();
    let l = t.outside();
    fs::write(l.join("hit"), "ABCD\n").unwrap();
    let a = t
        .profile()
        .args([
            "/bin/zsh",
            "-f",
            "-c",
            "grep -rFn ABCD \"$1\"; find \"$1\" -maxdepth 1 -name hit",
            "lab",
        ])
        .arg(&l)
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert!(out(&a).contains("hit:1:ABCD") && out(&a).contains("hit\n"));
    assert!(!msg(&a).contains("Spotlight"))
}
#[test]
fn explicit_system_path_in_profile_gets_native_mapping() {
    let t = Case::new();
    let f = t.outside().join("five");
    fs::write(&f, b"hello").unwrap();
    let a = t
        .profile()
        .args(["/usr/bin/stat", "-c", "%s"])
        .arg(f)
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert_eq!(out(&a), "5\n");
}
#[test]
fn ordinary_unsupported_linux_command_refused_inside_real_nested_shell() {
    let t = Case::new();
    let script = t.outside().join("nested.sh");
    fs::write(&script, b"systemctl status fake\n").unwrap();
    let a = t
        .profile()
        .args(["/bin/zsh", "-f", "-c", "/bin/sh \"$1\"", "test"])
        .arg(script)
        .output()
        .unwrap();
    assert_eq!(a.status.code(), Some(126));
    assert!(msg(&a).contains("Use a macOS command, not a Linux command"));
}
#[test]
fn known_filename_query_uses_native_spotlight_empty_never_traverses() {
    let t = Case::new();
    let a = t
        .profile()
        .arg("find")
        .arg(&t.cloud)
        .args(["-name", "neverBashMacUniqueFixture.zzz"])
        .output()
        .unwrap();
    assert_eq!(a.status.code(), Some(1), "{a:?}");
    assert!(out(&a).is_empty());
    assert!(msg(&a).contains("existing Spotlight index") && msg(&a).contains("No indexed matches"));
}
#[test]
fn content_filenames_query_routes_to_index_line_query_does_not_read() {
    let t = Case::new();
    let a = t
        .profile()
        .args(["grep", "-rFl", "ZzUnseenUniqueFixture"])
        .arg(&t.cloud)
        .output()
        .unwrap();
    assert_eq!(a.status.code(), Some(1), "{a:?}");
    assert!(msg(&a).contains("indexed candidate paths"));
    fs::write(t.cloud.join("never-read"), "body-marker\n").unwrap();
    let b = t
        .profile()
        .args(["grep", "-rFn", "body-marker"])
        .arg(&t.cloud)
        .output()
        .unwrap();
    assert_eq!(b.status.code(), Some(126));
    assert!(out(&b).is_empty() && msg(&b).contains("no recursive"));
}
#[test]
fn trash_and_excluded_dirs_have_no_body_fallback() {
    let t = Case::new();
    for name in [".Trash", "synthetic.noindex"] {
        let d = t.cloud.join(name);
        fs::create_dir(&d).unwrap();
        fs::write(d.join("visible-but-not-read"), "pass").unwrap();
        let a = t
            .profile()
            .args(["rg", "-Fl", "pass"])
            .arg(&d)
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(126), "{a:?}");
        assert!(out(&a).is_empty() && msg(&a).contains("not indexed"));
    }
}
#[test]
fn alias_and_ancestor_scopes_covered_and_indirect_find_actions_refused() {
    let t = Case::new();
    let alias = resolved(&t.root, "alias");
    symlink(&t.cloud, &alias).unwrap();
    for dir in [&alias, &t.root] {
        let a = t
            .profile()
            .arg("find")
            .arg(dir)
            .args(["-exec", "/usr/bin/true", "{}", ";"])
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(126), "{a:?}");
        assert!(out(&a).is_empty() && msg(&a).contains("protected-scope"));
    }
}
#[test]
fn explicitly_local_file_in_provider_still_works() {
    let t = Case::new();
    let p = t.cloud.join("local.txt");
    fs::write(&p, "known literal\n").unwrap();
    let a = t
        .profile()
        .arg("grep")
        .arg("known")
        .arg(p)
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert_eq!(out(&a), "known literal\n");
}
#[test]
fn ssh_adapter_tests_command_and_stdin_without_live_sshd() {
    use std::io::Write;
    use std::process::Stdio;
    let t = Case::new();
    let o = t
        .ssh()
        .env("SSH_ORIGINAL_COMMAND", "uname --kernel-name")
        .output()
        .unwrap();
    assert_eq!(out(&o), "Darwin\n");
    let mut p = t
        .ssh()
        .env_remove("SSH_ORIGINAL_COMMAND")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(b"systemctl status fake\n")
        .unwrap();
    let o = p.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(126));
    assert!(msg(&o).contains("Use a macOS command"));
}
#[test]
fn stdout_of_existing_nonprofile_app_does_not_change() {
    let t = Case::new();
    let o = t
        .profile()
        .args(["/usr/bin/printf", "%s", "ordinary"])
        .output()
        .unwrap();
    assert_eq!(out(&o), "ordinary");
    let test = t
        .base()
        .args(["pilot", "prepare"])
        .arg(&t.sh)
        .output()
        .unwrap();
    assert_eq!(test.status.code(), Some(126));
}
#[test]
fn admin_denial_cannot_be_authorized_by_environment() {
    let t = Case::new();
    let o = t
        .base()
        .env("SUDO_USER", "owner")
        .env("SUDO_UID", "501")
        .args(["pilot", "admin-direct", "--scope"])
        .arg(&t.cloud)
        .args(["--literal", "word", "--acknowledge-download"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(out(&o).is_empty());
}
#[test]
fn existing_script_and_its_absolute_child_inherit_no_hydration() {
    let t = Case::new();
    let script = t.outside().join("job.sh");
    fs::write(
        &script,
        b"/bin/zsh -f -c 'exec \"$1\" pilot policy' nested \"$1\"\n",
    )
    .unwrap();
    let a = t
        .profile()
        .args(["/bin/sh"])
        .arg(script)
        .arg(BIN)
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert_eq!(out(&a), "dataless-materialization=off\n");
}
#[test]
fn recursive_directory_option_cannot_fall_back_to_opening_bodies() {
    let t = Case::new();
    fs::write(t.cloud.join("line"), "never-body\n").unwrap();
    for switch in ["-drecurse", "--directories=recurse"] {
        let a = t
            .profile()
            .arg("grep")
            .args([switch, "-n", "never-body"])
            .arg(&t.cloud)
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(126));
        assert!(out(&a).is_empty());
    }
    let a = t
        .profile()
        .args(["grep", "-d", "recurse", "-n", "never-body"])
        .arg(&t.cloud)
        .output()
        .unwrap();
    assert_eq!(a.status.code(), Some(126));
    assert!(out(&a).is_empty());
}
#[test]
fn bsd_find_options_and_rgrep_recursion_honor_provider_scope() {
    let t = Case::new();
    for prefix in [["-E", "-f"], ["-X", "-f"]] {
        let a = t
            .profile()
            .arg("find")
            .args(prefix)
            .arg(&t.cloud)
            .args(["-exec", "/usr/bin/true", "{}", ";"])
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(126), "{a:?}");
    }
    let b = t
        .profile()
        .arg("rgrep")
        .args(["-n", "needle"])
        .arg(&t.cloud)
        .output()
        .unwrap();
    assert_eq!(b.status.code(), Some(126));
}
#[test]
fn supported_native_grep_long_flag_is_not_rejected_locally() {
    let t = Case::new();
    let f = t.outside().join("file");
    fs::write(&f, "hello\n").unwrap();
    let a = t
        .profile()
        .args(["grep", "--line-buffered", "hello"])
        .arg(f)
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert_eq!(out(&a), "hello\n");
}
#[test]
fn prepared_profile_entries_need_no_per_command_prefix() {
    use std::{io::Write, process::Stdio};
    let t = Case::new();
    let a = Command::new(t.sh.join("bashmac-agent"))
        .current_dir(&t.root)
        .args(["/bin/zsh", "-flc", "uname --kernel-name"])
        .output()
        .unwrap();
    assert_eq!(out(&a), "Darwin\n", "{a:?}");
    let mut p = Command::new(t.sh.join("bashmac-terminal"))
        .current_dir(&t.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(b"uname --kernel-name\n")
        .unwrap();
    let o = p.wait_with_output().unwrap();
    assert_eq!(out(&o), "Darwin\n");
    let b = Command::new(t.sh.join("bashmac-ssh"))
        .current_dir(&t.root)
        .env("SSH_ORIGINAL_COMMAND", "uname --kernel-name")
        .output()
        .unwrap();
    assert_eq!(out(&b), "Darwin\n");
}
#[test]
fn native_mdfind_case_modifier_matches_an_indexed_os_app_if_present() {
    let system = Path::new("/System/Applications");
    if !system.is_dir() {
        return;
    }
    let exact = Command::new("/usr/bin/mdfind")
        .args([
            "-onlyin",
            "/System/Applications",
            "kMDItemFSName == \"Calculator.app\"",
        ])
        .output()
        .unwrap();
    if !out(&exact).contains("/System/Applications/Calculator.app") {
        return;
    } // index can be disabled
    let t = Case::new();
    let r = t
        .base()
        .args(["pilot", "supervise"])
        .arg(&t.sh)
        .args([
            "--provider",
            "/System/Applications",
            "--",
            "find",
            "/System/Applications",
            "-iname",
            "calculator.app",
        ])
        .output()
        .unwrap();
    assert!(
        r.status.success() && out(&r).contains("/System/Applications/Calculator.app"),
        "{r:?}"
    );
}
#[test]
fn posix_adapter_preserves_positional_parameters_for_existing_runners() {
    let t = Case::new();
    let p = t.outside().join("a file");
    fs::write(&p, "123456").unwrap();
    let o = Command::new(t.sh.join("bashmac-posix"))
        .args(["-c", "stat -c %s \"$1\"", "sh"])
        .arg(p)
        .output()
        .unwrap();
    assert_eq!(out(&o), "6\n", "{o:?}");
}
#[test]
fn accidental_extra_program_in_the_staged_path_fails_closed() {
    let t = Case::new();
    fs::write(t.sh.join("unexpected-tool"), b"not executable").unwrap();
    let a = t.profile().args(["/usr/bin/true"]).output().unwrap();
    assert_eq!(a.status.code(), Some(126));
    assert!(msg(&a).contains("Unexpected entry"));
}
fn tag(t: &Case) -> String {
    t.root.file_name().unwrap().to_string_lossy().into_owned()
}
#[test]
fn new_launch_links_and_native_readers_preserve_bytes_flags_and_gnut_translations() {
    use std::io::Write;
    use std::process::Stdio;
    let t = Case::new();
    for n in ["brctl", "fileproviderctl", "sqlite3", "cat", "tail"] {
        assert!(
            fs::symlink_metadata(t.sh.join(n))
                .is_ok_and(|m| m.is_symlink()),
            "missing staged link {n}"
        );
    }
    let l = t.outside();
    let text = l.join("lines");
    fs::write(&text, "alpha\nbeta\ngamma\n").unwrap();
    let binary = l.join("bytes");
    let mut data = b"alpha\nbeta\n".to_vec();
    data.extend_from_slice(&[0, 0xff, 0xfe]);
    fs::write(&binary, &data).unwrap();
    let a = t.profile().arg("cat").arg(&binary).output().unwrap();
    assert!(a.status.success(), "{a:?}");
    assert_eq!(a.stdout, data);
    let mut p = t
        .profile()
        .arg("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(b"from stdin\n").unwrap();
    let o = p.wait_with_output().unwrap();
    assert!(o.status.success(), "{o:?}");
    assert_eq!(o.stdout, b"from stdin\n");
    let b = t
        .profile()
        .args(["tail", "-n", "2"])
        .arg(&text)
        .output()
        .unwrap();
    assert!(b.status.success(), "{b:?}");
    assert_eq!(b.stdout, b"beta\ngamma\n");
    let c = t
        .profile()
        .args(["head", "--lines=2"])
        .arg(&text)
        .output()
        .unwrap();
    assert!(c.status.success(), "{c:?}");
    assert_eq!(c.stdout, b"alpha\nbeta\n");
    let d = t
        .profile()
        .args(["wc", "--lines"])
        .arg(&text)
        .output()
        .unwrap();
    assert!(d.status.success(), "{d:?}");
    assert!(out(&d).trim_start().starts_with('3'), "{d:?}");
    let e = t
        .profile()
        .arg("cat")
        .arg(l.join("absent"))
        .output()
        .unwrap();
    assert_eq!(e.status.code(), Some(1), "{e:?}");
    assert!(msg(&e).contains("No such file or directory"));
}
#[test]
fn icloud_locking_commands_refuse_with_explicit_recovery_steps() {
    let t = Case::new();
    for (name, sub) in [
        ("brctl", "status"),
        ("brctl", "dump"),
        ("brctl", "diagnose"),
        ("brctl", "monitor"),
        ("fileproviderctl", "dump"),
        ("fileproviderctl", "diagnose"),
        ("fileproviderctl", "check"),
        ("fileproviderctl", "repair"),
    ] {
        let o = t.profile().args([name, sub]).output().unwrap();
        assert_eq!(o.status.code(), Some(126), "{name} {sub}: {o:?}");
        assert!(out(&o).is_empty());
        let m = msg(&o);
        assert!(m.contains("ls -lO FILE") && m.contains("dataless"), "{m}");
        assert!(m.contains("brctl download FILE"), "{m}");
    }
    let ok = t.profile().args(["brctl", "--help"]).output().unwrap();
    assert_ne!(ok.status.code(), Some(126), "{ok:?}");
    assert!(!msg(&ok).contains("BashMac:"));
    let ok = t
        .profile()
        .args(["fileproviderctl", "--help"])
        .output()
        .unwrap();
    assert_ne!(ok.status.code(), Some(126), "{ok:?}");
    assert!(!msg(&ok).contains("BashMac:"));
}
#[test]
fn sqlite3_provider_databases_are_refused_with_clone_guidance() {
    let t = Case::new();
    for p in [
        "/Users/me/Library/Application Support/CloudDocs/store.db",
        "file:///Users/me/Library/Application%20Support/CloudDocs/store.db?mode=ro",
        "file:///Users/me/Library/Application Support/FileProvider/abc/store.db",
    ] {
        let o = t
            .profile()
            .args(["sqlite3", p, "select 1;"])
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(126), "{p}: {o:?}");
        let m = msg(&o);
        assert!(m.contains("cp -c") && m.contains("tmp"), "{m}");
    }
    let o = t
        .profile()
        .args(["sqlite3", ":memory:", "select 42;"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert_eq!(out(&o), "42\n");
}
#[test]
fn verified_rm_forms_move_to_native_trash() {
    let t = Case::new();
    let l = t.outside();
    let tag = tag(&t);
    let one = l.join(format!("{tag}-one"));
    fs::write(&one, "a").unwrap();
    let o = t.profile().args(["rm", "-f"]).arg(&one).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(!one.exists());
    let two = l.join(format!("{tag}-two"));
    fs::write(&two, "b").unwrap();
    let o = t
        .profile()
        .args(["rm", "-v", "--"])
        .arg(&two)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(!two.exists());
    assert!(msg(&o).contains("Moved") || out(&o).contains("Moved"), "{o:?}");
    let dir = l.join(format!("{tag}-dir"));
    fs::create_dir_all(dir.join("inner")).unwrap();
    fs::write(dir.join("inner/leaf"), "c").unwrap();
    let o = t.profile().args(["rm", "-rfR"]).arg(&dir).output().unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(!dir.exists());
    let empty = l.join(format!("{tag}-empty"));
    fs::create_dir(&empty).unwrap();
    let o = t
        .profile()
        .args(["rm", "-d"])
        .arg(&empty)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(!empty.exists());
    let o = t
        .profile()
        .args(["rm", "-f", "/nonexistent/bashmac-fixture/absent"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
}
#[test]
fn rm_errors_like_rm_for_missing_operand_and_folder_without_recursive() {
    let t = Case::new();
    let l = t.outside();
    let d = l.join(format!("{}-keepdir", tag(&t)));
    fs::create_dir(&d).unwrap();
    let o = t
        .profile()
        .args(["rm", "/nonexistent/bashmac-fixture/absent"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(msg(&o).contains("No such file or directory"));
    let o = t.profile().arg("rm").arg(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(msg(&o).contains("Is a directory"));
    assert!(d.is_dir());
    fs::write(d.join("child"), "keep").unwrap();
    let o = t.profile().args(["rm", "-d"]).arg(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(msg(&o).contains("Directory not empty"));
    assert!(d.join("child").is_file());
}
#[test]
fn rm_refuses_protected_paths_and_unverified_flags() {
    let t = Case::new();
    let l = t.outside();
    let f = l.join(format!("{}-protected", tag(&t)));
    fs::write(&f, "keep").unwrap();
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    for p in [
        "/".to_string(),
        home.to_string_lossy().into_owned(),
        home.join("Library").to_string_lossy().into_owned(),
        home.join(".Trash").to_string_lossy().into_owned(),
        "/System".into(),
        "/usr".into(),
        "/bin".into(),
        "/Applications".into(),
    ] {
        let o = t.profile().args(["rm", "-rf"]).arg(&p).output().unwrap();
        assert_eq!(o.status.code(), Some(126), "{p}: {o:?}");
        assert!(msg(&o).contains("protected"), "{o:?}");
    }
    for p in [
        home.join("Desktop").to_string_lossy().into_owned(),
        home.join("Library/Mobile Documents/com~apple~CloudDocs")
            .to_string_lossy()
            .into_owned(),
    ] {
        if Path::new(&p).exists() {
            let o = t.profile().args(["rm", "-rf"]).arg(&p).output().unwrap();
            assert_eq!(o.status.code(), Some(126), "{p}: {o:?}");
        }
    }
    for flags in ["-i", "--force", "-P"] {
        let o = t.profile().args(["rm", flags]).arg(&f).output().unwrap();
        assert_eq!(o.status.code(), Some(126), "{flags}: {o:?}");
        assert!(f.is_file());
    }
}
#[test]
fn profile_sets_bash_env_only_when_the_shell_file_exists_and_bash_env_is_unset() {
    let t = Case::new();
    let envfile = t.root.join("shell.bash");
    fs::write(&envfile, b": agent-env-loaded\n").unwrap();
    let o = t
        .profile()
        .args(["/bin/bash", "-c", "printf '%s' \"$BASH_ENV\""])
        .env_remove("BASH_ENV")
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert_eq!(out(&o), envfile.to_string_lossy());
    let o = t
        .profile()
        .args(["/bin/bash", "-c", "printf '%s' \"$BASH_ENV\""])
        .env("BASH_ENV", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert_eq!(out(&o), "/dev/null");
}

#[test]
fn rm_of_the_current_folder_is_refused_and_a_forced_missing_file_is_fine() {
    let t = Case::new();
    let l = t.outside();
    for (args, code) in [
        (vec!["rm", "-rf", "."], 126),
        (vec!["rm", "-rf", ".."], 126),
        (vec!["rm", "-f", "no-such-file"], 0),
    ] {
        let a = t.profile().args(&args).current_dir(&l).output().unwrap();
        assert_eq!(a.status.code(), Some(code), "{args:?} {a:?}");
        assert!(l.exists());
    }
}
#[test]
fn listing_find_runs_in_provider_scope_but_actions_are_refused() {
    let t = Case::new();
    fs::write(t.cloud.join("survivor"), "ABCD\n").unwrap();
    let a = t
        .profile()
        .arg("find")
        .arg(&t.cloud)
        .args(["-maxdepth", "2", "-type", "f", "-name", "survivor"])
        .output()
        .unwrap();
    assert!(a.status.success(), "{a:?}");
    assert!(out(&a).contains("survivor") && !msg(&a).contains("BashMac:"));
    for extra in [
        vec!["-name", "survivor", "-exec", "/usr/bin/false", "{}", ";"],
        vec!["-name", "survivor", "-delete"],
        vec!["-name", "survivor", "-fprint", "x"],
    ] {
        let a = t
            .profile()
            .arg("find")
            .arg(&t.cloud)
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(126), "{a:?}");
        assert!(msg(&a).contains("protected-scope"));
        assert!(t.cloud.join("survivor").exists());
    }
}
