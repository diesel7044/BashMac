//! Native, isolated contract tests for the agent entry point. No installers,
//! active user scripts, global hooks or cloud documents are used.
#![cfg(target_os = "macos")]
use std::os::unix::fs::symlink;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
const BIN: &str = env!("CARGO_BIN_EXE_bashmac");
const WORDS: &str = "this command is running on macOS. Use a macOS command, not a Linux command.";
static N: AtomicUsize = AtomicUsize::new(0);
fn case() -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "bashmac-native-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&p).unwrap();
    p
}
fn call(p: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(p)
        .output()
        .unwrap()
}
fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn ok(o: &Output) {
    assert!(o.status.success(), "{}", stderr(o))
}
fn denied(o: &Output) {
    assert_eq!(o.status.code(), Some(126), "{}", stderr(o));
    assert!(stderr(o).contains(WORDS), "{}", stderr(o));
}

#[test]
fn native_and_gnu_spellings_match_apple_output() {
    let d = case();
    fs::write(d.join("a b"), b"one\ntwo\n").unwrap();
    for (input, native) in [
        (
            vec!["stat", "-c", "%s", "a b"],
            vec!["/usr/bin/stat", "-f", "%z", "a b"],
        ),
        (
            vec!["stat", "-f", "%z", "a b"],
            vec!["/usr/bin/stat", "-f", "%z", "a b"],
        ),
        (vec!["uname", "--kernel-name"], vec!["/usr/bin/uname", "-s"]),
        (
            vec!["nproc", "--all"],
            vec!["/usr/sbin/sysctl", "-n", "hw.ncpu"],
        ),
        (
            vec!["wc", "--lines", "a b"],
            vec!["/usr/bin/wc", "-l", "a b"],
        ),
    ] {
        let mut argv = vec!["run", "--"];
        argv.extend(input);
        let o = call(&d, &argv);
        ok(&o);
        let expected = Command::new(native[0])
            .args(&native[1..])
            .current_dir(&d)
            .output()
            .unwrap();
        assert_eq!(o.stdout, expected.stdout);
    }
}
#[test]
fn additional_gnu_flags_map_to_the_bsd_flags_and_checks_are_repeatable() {
    let d = case();
    fs::write(d.join("case.txt"), b"one\ntwo\n").unwrap();
    for (input, native) in [
        (vec!["uname", "--machine"], vec!["/usr/bin/uname", "-m"]),
        (
            vec!["ls", "--directory", "case.txt"],
            vec!["/bin/ls", "-d", "case.txt"],
        ),
        (
            vec!["head", "--lines=1", "case.txt"],
            vec!["/usr/bin/head", "-n", "1", "case.txt"],
        ),
        (
            vec!["grep", "--fixed-strings", "two", "case.txt"],
            vec!["/usr/bin/grep", "-F", "two", "case.txt"],
        ),
    ] {
        let mut a = vec!["run", "--"];
        a.extend(input);
        let o = call(&d, &a);
        ok(&o);
        let expected = Command::new(native[0])
            .args(&native[1..])
            .current_dir(&d)
            .output()
            .unwrap();
        assert_eq!(o.stdout, expected.stdout);
    }
}
#[test]
fn scoped_spotlight_is_a_real_native_search() {
    let d = case();
    let o = call(
        &d,
        &[
            "search",
            "--in",
            ".",
            "--name",
            "bashmac-unique-spotlight-test-no-such-file",
        ],
    );
    ok(&o);
    assert!(o.stdout.is_empty());
}
#[test]
fn space_missing_path_is_unknown_not_raw_free_or_zero() {
    let d = case();
    let o = call(&d, &["space", "nonexistent-volume"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("unknown, not zero"));
    assert!(o.stdout.is_empty());
}

#[test]
fn find_is_a_walk_even_without_spotlight() {
    let d = case();
    fs::write(d.join("not indexed.md"), b"").unwrap();
    for marker in ["-print", "-print0", "%p\\n", "%p\\0"] {
        let mut args = vec!["run", "--", "find", ".", "-type", "f", "-name", "*.md"];
        if marker.starts_with('%') {
            args.push("-printf")
        }
        args.push(marker);
        let o = call(&d, &args);
        ok(&o);
        let mut wanted = b"./not indexed.md".to_vec();
        wanted.push(if marker.ends_with('0') { 0 } else { b'\n' });
        assert_eq!(o.stdout, wanted);
    }
    let m = call(
        &d,
        &["verify", "--", "mdfind", "-onlyin", ".", "-name", "fixture"],
    );
    ok(&m);
    assert!(stdout(&m).contains("/usr/bin/mdfind"));
}
#[test]
fn literal_quoted_text_is_not_treated_as_code() {
    let d = case();
    let o = call(
        &d,
        &[
            "run",
            "--",
            "sh",
            "-c",
            "printf '%s' 'rm; systemctl $HOME | *'",
        ],
    );
    ok(&o);
    assert_eq!(stdout(&o), "rm; systemctl $HOME | *");
}
#[test]
fn direct_and_nested_linux_refusals_are_specific_and_redacted() {
    let d = case();
    let direct = call(
        &d,
        &["run", "--", "systemctl", "status", "sensitive-fixture-word"],
    );
    denied(&direct);
    assert!(
        stderr(&direct).contains("systemctl")
            && stderr(&direct).contains("launchctl list")
            && !stderr(&direct).contains("sensitive-fixture-word")
    );
    fs::write(
        d.join("job.sh"),
        "#!/bin/sh\nprintf 'should not appear'\nsystemctl status sensitive-fixture-word\n",
    )
    .unwrap();
    for args in [
        vec!["run", "--", "sh", "job.sh"],
        vec!["run", "--", "./job.sh"],
    ] {
        let o = call(&d, &args);
        denied(&o);
        assert!(o.stdout.is_empty());
        assert!(stderr(&o).contains("job.sh:3:") && !stderr(&o).contains("sensitive-fixture-word"));
    }
}
#[test]
fn static_script_runs_spaced_files_nested_commands_and_pipelines() {
    let d = case();
    fs::write(d.join("two words.txt"), b"foo\nbar\n").unwrap();
    fs::write(d.join("one.sh"), "#!/bin/sh\nstat -c %s 'two words.txt'\n").unwrap();
    fs::write(d.join("main.sh"),"#!/bin/zsh\n# local fixture\nsh one.sh; /bin/sh -c 'uname --kernel-name'\ncat 'two words.txt' | grep -F foo | wc --lines\n").unwrap();
    let o = call(&d, &["run", "--", "./main.sh"]);
    ok(&o);
    assert_eq!(
        stdout(&o).split_whitespace().collect::<Vec<_>>(),
        vec!["8", "Darwin", "1"]
    );
}
#[test]
fn unknown_flags_dynamic_forms_and_destructive_scripts_never_start_a_prefix() {
    let d = case();
    fs::write(d.join("keep"), b"unchanged").unwrap();
    for suffix in [
        "printf '%s' \"$HOME\"",
        "find . -delete",
        "ls --not-a-native-flag",
        "rm -rf keep",
        "printf a > file",
        "uname |",
        "true && false",
        "unknown-tool argument",
        "sh -c 'printf hi; apt status'",
    ] {
        let src = format!("#!/bin/sh\nrm keep\n{suffix}\n");
        fs::write(d.join("unsafe.sh"), src).unwrap();
        let o = call(&d, &["run", "--trash-root", ".", "--", "sh", "unsafe.sh"]);
        denied(&o);
        assert_eq!(fs::read(d.join("keep")).unwrap(), b"unchanged");
        assert!(!d.join("file").exists());
    }
}
#[test]
fn native_tools_do_not_use_ambient_path() {
    let d = case();
    let o = Command::new(BIN)
        .args(["run", "--", "uname", "-s"])
        .env("PATH", &d)
        .current_dir(&d)
        .output()
        .unwrap();
    ok(&o);
    assert_eq!(stdout(&o), "Darwin\n");
}
#[test]
fn trash_planning_requires_explicit_scope_and_never_overwrites() {
    let d = case();
    fs::create_dir(d.join("scope")).unwrap();
    fs::write(d.join("scope/one"), b"1").unwrap();
    fs::write(d.join("other"), b"o").unwrap();
    symlink(d.join("other"), d.join("scope/link")).unwrap();
    let good = call(
        &d,
        &["verify", "--trash-root", "scope", "--", "rm", "scope/one"],
    );
    ok(&good);
    assert!(stdout(&good).contains("/usr/bin/trash"));
    assert_eq!(fs::read(d.join("scope/one")).unwrap(), b"1");
    for argv in [
        vec!["run", "--", "rm", "scope/one"],
        vec!["run", "--trash-root", "scope", "--", "rm", "other"],
        vec!["run", "--trash-root", "scope", "--", "rm", "scope/link"],
        vec!["run", "--trash-root", "scope", "--", "rm", "scope"],
        vec!["run", "--trash-root", "scope", "--", "rm", "scope/../other"],
        vec!["run", "--trash-root", "scope", "--", "find", ".", "-delete"],
    ] {
        denied(&call(&d, &argv));
    }
    assert_eq!(fs::read(d.join("other")).unwrap(), b"o");
}
#[test]
fn status_and_scoped_disk_reading_use_native_capacity() {
    let d = case();
    let sp = call(&d, &["space"]);
    ok(&sp);
    assert!(stdout(&sp).contains("including purgeable"));
    let o = call(&d, &["run", "--", "df", "-h", "."]);
    ok(&o);
    assert!(stdout(&o).contains("Avail") && stdout(&o).lines().count() > 1);
}
#[test]
fn catches_no_shebang_ambiguous_programs_and_preserves_status() {
    let d = case();
    fs::write(d.join("cmd"), b"uname").unwrap();
    denied(&call(&d, &["run", "--", "./cmd"]));
    let a = call(&d, &["run", "--", "sh", "-c", "false"]);
    assert_eq!(a.status.code(), Some(1));
    let b = call(&d, &["run", "--", "sh", "-c", "false; sh -c ''"]);
    ok(&b);
    let c = call(&d, &["run", "--", "sh", "-c", "false | true"]);
    ok(&c);
}
#[test]
#[ignore = "opt-in: moves ONLY a generated, hard-linked fixture through macOS Trash and attempts exact restore"]
fn real_native_trash_on_one_disposable_file() {
    let d = case();
    let name = format!(
        "bashmac-disposable-test-{}-{}.txt",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    let p = d.join(&name);
    fs::write(&p, b"BashMac disposable test\n").unwrap();
    let backup = d.join("fixture-insurance");
    fs::hard_link(&p, &backup).unwrap();
    let o = call(&d, &["run", "--trash-root", ".", "--", "rm", name.as_str()]);
    ok(&o);
    assert!(!p.exists());
    assert_eq!(fs::read(&backup).unwrap(), b"BashMac disposable test\n");
    let known = PathBuf::from(std::env::var_os("HOME").unwrap())
        .join(".Trash")
        .join(&name);
    if known.is_file() {
        assert_eq!(fs::read(&known).unwrap(), fs::read(&backup).unwrap());
        fs::rename(known, &p).unwrap();
        assert!(p.is_file());
        println!("Verified byte-for-byte in native Trash and restored exact fixture.");
    } else {
        println!("Native trash returned success and source gone; retained fixture insurance. Exact Trash entry not readable.");
    }
}
