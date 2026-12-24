//! Disabled live authorization and a separately executable same-user fixture.
use std::path::{Component, Path, PathBuf};

#[cfg(all(any(test, feature = "reviewed-admin-lab"), target_os = "macos"))]
#[path = "admin_walk.rs"]
mod walk;

const USAGE: &str =
    "expected: --scope /absolute/directory --literal TEXT --acknowledge-download --authorize-with-sudo";
const WARNING: &str =
    "Direct search can download online-only files. This is a one-operation exception only.";

#[derive(Debug, PartialEq, Eq)]
struct Request {
    scope: PathBuf,
    literal: String,
}

fn parse(args: &[String]) -> Result<Request, &'static str> {
    let [scope_flag, scope, literal_flag, literal, ack, sudo] = args else {
        return Err(USAGE);
    };
    if scope_flag != "--scope"
        || literal_flag != "--literal"
        || ack != "--acknowledge-download"
        || sudo != "--authorize-with-sudo"
    {
        return Err(USAGE);
    }
    let path = Path::new(scope);
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        || path
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .count()
            < 2
        || path.parent().is_none_or(|parent| {
            matches!(parent.to_str(), Some("/Users" | "/Volumes" | "/private"))
        })
        || scope.chars().any(char::is_control)
        || literal.is_empty()
        || literal.len() > 1024
        || literal.chars().any(char::is_control)
    {
        return Err("provide one specific absolute directory and a nonempty literal");
    }
    Ok(Request {
        scope: path.into(),
        literal: literal.clone(),
    })
}

#[cfg(target_os = "macos")]
fn elevated() -> bool {
    extern "C" {
        fn getuid() -> u32;
        fn geteuid() -> u32;
    }
    unsafe { getuid() == 0 || getuid() != geteuid() }
}
#[cfg(not(target_os = "macos"))]
fn elevated() -> bool {
    true
}

/// Read-only session evidence. No environment variables are accepted as evidence.
#[cfg(target_os = "macos")]
fn foreground_console_owner() -> bool {
    use std::{
        ffi::c_int,
        fs,
        os::{fd::AsRawFd, unix::fs::MetadataExt},
    };
    const CALLER: u32 = u32::MAX;
    const IS_ROOT: u32 = 0x0001;
    const GRAPHIC_ACCESS: u32 = 0x0010;
    const IS_REMOTE: u32 = 0x1000;
    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SessionGetInfo(session: u32, id: *mut u32, flags: *mut u32) -> i32;
    }
    extern "C" {
        fn getuid() -> u32;
        fn getpgrp() -> c_int;
        fn tcgetpgrp(fd: c_int) -> c_int;
        fn isatty(fd: c_int) -> c_int;
    }
    if elevated() {
        return false;
    }
    let mut id = 0;
    let mut flags = 0;
    if unsafe { SessionGetInfo(CALLER, &mut id, &mut flags) } != 0
        || flags & GRAPHIC_ACCESS == 0
        || flags & (IS_ROOT | IS_REMOTE) != 0
    {
        return false;
    }
    let Ok(console) = fs::metadata("/dev/console") else {
        return false;
    };
    if console.uid() != unsafe { getuid() } {
        return false;
    }
    let Ok(tty) = fs::File::open("/dev/tty") else {
        return false;
    };
    let pgid = unsafe { getpgrp() };
    pgid > 0
        && unsafe {
            isatty(0) == 1
                && isatty(2) == 1
                && tcgetpgrp(tty.as_raw_fd()) == pgid
                && tcgetpgrp(0) == pgid
                && tcgetpgrp(2) == pgid
        }
}

#[cfg(not(target_os = "macos"))]
fn foreground_console_owner() -> bool {
    false
}

#[cfg(all(feature = "reviewed-admin-lab", target_os = "macos"))]
mod reviewed {
    use super::*;
    use std::{
        ffi::{c_char, c_int, c_void, CString},
        fs,
        io::{self, Write},
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
        process::Command,
    };

    const INSTALL: &str = "/Library/Application Support/BashMac-Lab/bin/bashmac";
    const GATE: &str = "/Library/Application Support/BashMac-Lab/ENABLE_DIRECT_SEARCH";

    extern "C" {
        fn bm_confirm_owner(prompt: *const c_char) -> c_int;
        fn acl_get_link_np(path: *const c_char, ty: c_int) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, which: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_free(acl: *mut c_void) -> c_int;
        fn getiopolicy_np(kind: c_int, scope: c_int) -> c_int;
        fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
    }

    fn no_acl(path: &Path) -> bool {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let acl = unsafe { acl_get_link_np(path.as_ptr(), 0x100) };
        if acl.is_null() {
            // Darwin ENOATTR means the extended ACL does not exist; all other errors deny.
            return io::Error::last_os_error().raw_os_error() == Some(93);
        }
        let mut entry = std::ptr::null_mut();
        let result = unsafe { acl_get_entry(acl, 0, &mut entry) };
        let error = io::Error::last_os_error().raw_os_error();
        unsafe { acl_free(acl) };
        // No first entry: Darwin acl_get_entry reports EINVAL for an empty ACL.
        result == -1 && error == Some(22)
    }

    fn trusted(path: &Path) -> bool {
        path.ancestors().all(|part| {
            let Ok(meta) = fs::symlink_metadata(part) else {
                return false;
            };
            (if part == path {
                meta.is_file() && meta.nlink() == 1
            } else {
                meta.is_dir()
            }) && meta.uid() == 0
                && meta.mode() & 0o7022 == 0
                && no_acl(part)
        })
    }

    struct IoPolicy(c_int);
    impl IoPolicy {
        fn without_materialization() -> io::Result<Self> {
            let previous = unsafe { getiopolicy_np(3, 1) };
            if !matches!(previous, 0..=2) {
                return Err(io::Error::other(
                    "unrecognized thread materialization policy",
                ));
            }
            Self::set(1)?;
            Ok(Self(previous))
        }
        fn set(policy: c_int) -> io::Result<()> {
            if unsafe { setiopolicy_np(3, 1, policy) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
        fn restore(self) -> io::Result<()> {
            Self::set(self.0)
        }
    }
    impl Drop for IoPolicy {
        fn drop(&mut self) {
            let _ = Self::set(self.0);
        }
    }

    fn operation(request: Request) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
        let install = Path::new(INSTALL);
        let gate = Path::new(GATE);
        if std::env::current_exe()? != install || !trusted(install) || !trusted(gate) {
            return Err(
                "the reviewed lab is not installed on a trusted administrator-owned path".into(),
            );
        }
        // This is only for a single concrete vault or directory, never a
        // whole user home, bank of user homes, or volume.
        if !request.scope.starts_with("/Users")
            || request.scope.components().count() < 4
            || request.scope.as_os_str().len() > 384
        {
            return Err("select one specific directory inside /Users, inside (not equal to) its home directory".into());
        }
        let policy = IoPolicy::without_materialization()?;
        if fs::canonicalize(&request.scope)?.as_os_str() != request.scope.as_os_str() {
            return Err(
                "scope must be canonical; links or alternate spellings are not accepted".into(),
            );
        }
        let bound = walk::bind(&request.scope)?;
        let prompt = CString::new(format!(
            "Approve a one-time direct file CONTENT search in {} only? It can download online-only files. Next, macOS sudo authenticates only /usr/bin/true.",
            request.scope.display()
        ))?;
        if unsafe { bm_confirm_owner(prompt.as_ptr()) } != 1 || !foreground_console_owner() {
            return Err("local owner did not confirm this search".into());
        }
        eprintln!("Authenticating through /usr/bin/sudo -k /usr/bin/true; no scan runs as root.");
        if !Command::new("/usr/bin/sudo")
            .args(["-k", "/usr/bin/true"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .status()?
            .success()
        {
            return Err("administrator authentication failed".into());
        }
        if !foreground_console_owner() {
            return Err("foreground local console ownership changed before the scan".into());
        }
        IoPolicy::set(2)?;
        let result = walk::search_bound(bound, request.literal.as_bytes());
        policy.restore()?;
        Ok(result?)
    }

    pub(super) fn launch(request: Request) -> i32 {
        let worker =
            std::thread::spawn(move || operation(request).map_err(|error| error.to_string()));
        match worker.join() {
            Ok(Ok(hits)) => {
                // NUL framing prevents filenames with newlines becoming two records.
                let mut lock = io::stdout().lock();
                for path in hits {
                    if lock
                        .write_all(path.as_os_str().as_bytes())
                        .and_then(|_| lock.write_all(&[0]))
                        .is_err()
                    {
                        return 126;
                    }
                }
                eprintln!("Results are incomplete: limited to one device, 256 entries and 1 MiB per file. Links, special files and unknown entries are skipped. Paths are relative and NUL-delimited.");
                0
            }
            Ok(Err(error)) => {
                eprintln!("Direct search not completed: {error}.");
                126
            }
            Err(_) => {
                eprintln!("Direct search was stopped because the isolated scanning thread failed.");
                126
            }
        }
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    let parsed = match parse(args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("Direct search rejected: {error}");
            return 2;
        }
    };
    eprintln!("{WARNING}");
    if elevated() {
        eprintln!(
            "Direct search not performed: do not run BashMac elevated; root is not authorization."
        );
    } else if !foreground_console_owner() {
        eprintln!("Direct search not performed: a verified local console owner and foreground terminal are required.");
    } else {
        #[cfg(all(feature = "reviewed-admin-lab", target_os = "macos"))]
        {
            return reviewed::launch(parsed);
        }
        #[cfg(not(all(feature = "reviewed-admin-lab", target_os = "macos")))]
        {
            let _ = parsed;
            eprintln!("Direct search not performed: the reviewed lab option is not enabled. No files opened and no sudo invoked.");
        }
    }
    126
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::symlink,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_owned()).collect()
    }

    fn test_args(scope: &str) -> Vec<String> {
        args(&[
            "--scope",
            scope,
            "--literal",
            "needle",
            "--acknowledge-download",
            "--authorize-with-sudo",
        ])
    }

    const SUDO_AUTH: (&str, &[&str]) = ("/usr/bin/sudo", &["-k", "/usr/bin/true"]);

    fn authorized_fixture(
        request: &Request,
        root: bool,
        local_console_foreground: bool,
        confirm: impl FnOnce(&Path, &str, &[&str]) -> bool,
        authenticate_fixed_system_command: impl FnOnce(&str, &[&str]) -> bool,
    ) -> Result<Vec<PathBuf>, &'static str> {
        if root || !local_console_foreground || !confirm(&request.scope, SUDO_AUTH.0, SUDO_AUTH.1) {
            return Err("local owner declined or is not in the foreground");
        }
        if !authenticate_fixed_system_command(SUDO_AUTH.0, SUDO_AUTH.1) {
            return Err("authorization failed");
        }
        walk::search(&request.scope, request.literal.as_bytes()).map_err(|_| "safe scan failed")
    }

    #[test]
    fn rejects_broad_scope_traversal_root_and_implicit_auth() {
        for scope in [
            ".",
            "/",
            "/Users",
            "/Users/test",
            "/Volumes/disk",
            "/tmp/fixture/../other",
        ] {
            assert!(parse(&test_args(scope)).is_err(), "{scope}");
        }
        assert!(parse(&args(&[
            "--scope",
            "/tmp/fixture",
            "--literal",
            "needle",
            "--acknowledge-download"
        ]))
        .is_err());
    }

    #[test]
    fn no_environment_or_root_or_non_console_authorization() {
        let request = parse(&test_args("/nonexistent/synthetic-fixture")).unwrap();
        for (root, local) in [(true, true), (false, false)] {
            assert!(authorized_fixture(
                &request,
                root,
                local,
                |_, _, _| panic!("prompt invoked"),
                |_, _| panic!("authentication called")
            )
            .is_err());
        }
        assert!(authorized_fixture(&request, false, true, |_, _, _| true, |_, _| false).is_err());
        assert!(authorized_fixture(
            &request,
            false,
            true,
            |_, _, _| false,
            |_, _| panic!("authentication called")
        )
        .is_err());
        assert_eq!(run(&test_args("/nonexistent/synthetic-fixture")), 126);
    }

    #[test]
    fn authorized_fixture_is_same_user_exact_scope_only_no_symlinks() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("bashmac-auth-{stamp}"));
        fs::create_dir(&tmp).unwrap();
        let scope = tmp.join("scope");
        fs::create_dir(&scope).unwrap();
        fs::create_dir(scope.join("nested")).unwrap();
        let mut chunk = vec![b'a'; 8190];
        chunk.extend_from_slice(b"needle");
        fs::write(scope.join("nested/cross-chunk"), chunk).unwrap();
        fs::write(scope.join("unrelated"), b"no match").unwrap();
        let outside = tmp.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("private"), b"needle").unwrap();
        symlink(&outside, scope.join("external-dir")).unwrap();
        symlink(outside.join("private"), scope.join("external-file")).unwrap();
        symlink(&scope, tmp.join("symlink-scope")).unwrap();

        let request = parse(&test_args(scope.to_str().unwrap())).unwrap();
        let result = authorized_fixture(
            &request,
            false,
            true,
            |shown, program, argv| {
                shown == scope && program == "/usr/bin/sudo" && argv == ["-k", "/usr/bin/true"]
            },
            |program, argv| program == "/usr/bin/sudo" && argv == ["-k", "/usr/bin/true"],
        );
        assert_eq!(result.unwrap(), [PathBuf::from("nested/cross-chunk")]);
        assert!(walk::search(&tmp.join("symlink-scope"), b"needle").is_err());
        fs::remove_dir_all(tmp).unwrap();
    }
}
