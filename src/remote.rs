//! An explicit, opt-in outbound client, not an SSH daemon or a global SSH hook.
//! Authenticated target identity and a locally enrolled expectation are separate
//! from a remote OS label. Local redirects/expansions remain the caller's work.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, IsTerminal, Read},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type R<T> = Result<T, String>;
pub const HELP: &str = "bashmac pilot remote PROFILE probe\n\
bashmac pilot remote PROFILE run [--tty] -- 'REMOTE COMMAND'\n\
bashmac pilot remote PROFILE shell [--tty]\n\
Requires an explicitly enrolled direct SSH destination, dedicated single host pin,\n\
and expected OS. No enrollment, privilege change, or fallback is automatic.";
const UNPROTECTED: &str = "Remote Mac is not protected: the enrolled BashMac installation or its child policy could not be verified. The requested operation was not started.";
const NO_CONNECT: &str = "SSH pin, authentication, connectivity, or the fixed remote probe could not be verified. The requested operation was not started.";

#[derive(Debug, PartialEq)]
enum Operation<'a> {
    Probe,
    Shell(bool),
    Run(&'a str, bool),
}
fn operation<'a>(a: &[&'a str]) -> R<Operation<'a>> {
    match a {
        ["probe"] => Ok(Operation::Probe),
        ["shell"] => Ok(Operation::Shell(false)),
        ["shell", "--tty"] => Ok(Operation::Shell(true)),
        ["run", "--", c] if !c.is_empty() => Ok(Operation::Run(c, false)),
        ["run", "--tty", "--", c] if !c.is_empty() => Ok(Operation::Run(c, true)),
        _ => Err(HELP.into()),
    }
}
struct EnrolledGuard {
    root: String,
    version: String,
    digest: String,
}
struct Profile {
    host: String,
    port: u16,
    user: String,
    pins: String,
    identity: String,
    guard: Option<EnrolledGuard>,
}

// These paths also pass through ssh's own configuration grammar. Deliberately
// reject expansion characters, directory traversal and ambiguous whitespace.
fn fixed_path(s: &str) -> bool {
    let p = Path::new(s);
    p.is_absolute()
        && p.parent().is_some()
        && s.len() <= 768
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && !s.contains("//")
        && !s.ends_with('/')
        && s.split('/').all(|c| c != "." && c != "..")
}
fn user_id() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    unsafe { geteuid() }
}
fn local_file(s: &str, private: bool) -> R<fs::Metadata> {
    let p = Path::new(s);
    if !fixed_path(s) {
        return Err(
            "Enrollment inputs must be explicit absolute local paths with simple names.".into(),
        );
    }
    let canon = p
        .canonicalize()
        .map_err(|_| "Missing or inaccessible local enrollment file.")?;
    if crate::pilot::provider_root_or_child(&canon) || crate::sys::is_dataless(s) {
        return Err("Use local materialized enrollment files, not a cloud or Trash path.".into());
    }
    let m =
        fs::symlink_metadata(p).map_err(|_| "Missing or inaccessible local enrollment file.")?;
    if !m.is_file() || m.uid() != user_id() || m.mode() & if private { 0o077 } else { 0o022 } != 0 {
        return Err(
            "Enrollment file has the wrong type, owner or access mode. No connection was made."
                .into(),
        );
    }
    Ok(m)
}
fn read_small(s: &str, private: bool, limit: u64) -> R<String> {
    let m = local_file(s, private)?;
    if m.len() > limit {
        return Err("Enrollment file exceeds its small fixed size limit.".into());
    }
    let file = fs::File::open(s).map_err(|_| "Could not read the local enrollment file.")?;
    let opened = file
        .metadata()
        .map_err(|_| "Enrollment metadata unavailable.")?;
    if (m.dev(), m.ino()) != (opened.dev(), opened.ino()) {
        return Err("Enrollment file changed during verification.".into());
    }
    let mut data = String::new();
    file.take(limit + 1)
        .read_to_string(&mut data)
        .map_err(|_| "Enrollment file is not plain UTF-8 text.")?;
    if data.len() as u64 > limit {
        return Err("Enrollment file changed during verification.".into());
    }
    Ok(data)
}
fn parse_fields(s: &str) -> R<BTreeMap<&str, &str>> {
    let mut fields = BTreeMap::new();
    for l in s.lines() {
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (k, v) = l.split_once('=').ok_or("Invalid enrollment record.")?;
        if !matches!(
            k,
            "format"
                | "host"
                | "port"
                | "user"
                | "known_hosts"
                | "identity_file"
                | "os"
                | "guard_root"
                | "guard_version"
                | "guard_sha256"
        ) || v.is_empty()
            || fields.insert(k, v).is_some()
        {
            return Err("Unknown, repeated or empty enrollment field.".into());
        }
    }
    Ok(fields)
}
fn simple_id(s: &str, host: bool) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b) || (host && b == b'.'))
}
impl Profile {
    fn read(path: &str) -> R<Self> {
        let doc = read_small(path, true, 8192)?;
        let f = parse_fields(&doc)?;
        let g = |k: &str| f.get(k).copied().ok_or("Incomplete enrollment profile.");
        if g("format")? != "1" || !simple_id(g("host")?, true) || !simple_id(g("user")?, false) {
            return Err("Unsupported account, host name or enrollment format.".into());
        }
        let port: u16 = g("port")?
            .parse()
            .ok()
            .filter(|x| *x > 0)
            .ok_or("Invalid enrolled port.")?;
        let host = g("host")?.to_owned();
        let pins = g("known_hosts")?.to_owned();
        let identity = g("identity_file")?.to_owned();
        // Do not inspect, copy or log private identity data. OpenSSH performs authentication.
        local_file(&identity, false)?;
        let d = read_small(&pins, false, 8192)?;
        let expected = if port == 22 {
            host.clone()
        } else {
            format!("[{host}]:{port}")
        };
        let rows: Vec<_> = d
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        let fields = rows
            .first()
            .map(|x| x.split_ascii_whitespace().collect::<Vec<_>>())
            .unwrap_or_default();
        if rows.len() != 1 || fields.len() < 3 || fields[0] != expected || !fields[1].is_ascii() {
            return Err("Use a dedicated known_hosts file with one exact, already validated host-and-port pin; no wildcard or first-use trust.".into());
        }
        let guard=match g("os")? {
            "Linux" if !f.keys().any(|k|k.starts_with("guard_")) => None,
            "Darwin" => {
                let root=g("guard_root").map_err(|_|UNPROTECTED)?;
                let version=g("guard_version").map_err(|_|UNPROTECTED)?;
                let digest=g("guard_sha256").map_err(|_|UNPROTECTED)?;
                if !fixed_path(root) || !version.bytes().all(|b|b.is_ascii_alphanumeric() || b"._-".contains(&b)) || version.len()>64 ||
                    digest.len()!=64 || !digest.bytes().all(|b|b.is_ascii_hexdigit()) { return Err(UNPROTECTED.into());}
                Some(EnrolledGuard{root:root.into(),version:version.into(),digest:digest.to_ascii_lowercase()})
            }
            _=>return Err("Enroll an explicitly approved Linux or Darwin destination; the OS is never inferred as authority.".into()),
        };
        Ok(Self {
            host,
            port,
            user: g("user")?.into(),
            pins,
            identity,
            guard,
        })
    }
    fn ssh(&self, tty: bool) -> Command {
        let mut c = Command::new("/usr/bin/ssh");
        c.args([
            if tty { "-tt" } else { "-T" },
            "-F",
            "/dev/null",
            "-a",
            "-x",
            "-e",
            "none",
            "-o",
            "BatchMode=yes",
            "-o",
            "NumberOfPasswordPrompts=0",
            "-o",
            "PreferredAuthentications=publickey",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "AddKeysToAgent=no",
            "-o",
            "PasswordAuthentication=no",
            "-o",
            "KbdInteractiveAuthentication=no",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "UpdateHostKeys=no",
            "-o",
            "VerifyHostKeyDNS=no",
            "-o",
            "GlobalKnownHostsFile=/dev/null",
            "-o",
            "ControlPath=none",
            "-o",
            "ControlMaster=no",
            "-o",
            "ClearAllForwardings=yes",
            "-o",
            "PermitLocalCommand=no",
            "-o",
            "ConnectTimeout=5",
            "-o",
            "ConnectionAttempts=1",
        ]);
        c.arg("-o")
            .arg(format!("UserKnownHostsFile={}", self.pins))
            .arg("-i")
            .arg(&self.identity)
            .arg("-p")
            .arg(self.port.to_string())
            .arg("-l")
            .arg(&self.user)
            .arg("--")
            .arg(&self.host);
        c
    }
}
fn probe(p: &Profile, remote: &str) -> R<String> {
    let mut child = p
        .ssh(false)
        .arg(remote)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NO_CONNECT)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(NO_CONNECT.into());
                }
                let mut b = Vec::new();
                child
                    .stdout
                    .take()
                    .ok_or(NO_CONNECT)?
                    .take(3073)
                    .read_to_end(&mut b)
                    .map_err(|_| NO_CONNECT)?;
                if b.len() > 3072 {
                    return Err(NO_CONNECT.into());
                }
                return String::from_utf8(b).map_err(|_| NO_CONNECT.into());
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(NO_CONNECT.into());
            }
        }
    }
}
fn permissions(raw: &str) -> bool {
    let mut lines = raw.lines();
    let Some(uid) = lines.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    // Only one's own ordinary unprivileged remote install is supported here.
    if uid == 0 {
        return false;
    }
    let expected = [
        ("Directory", false, false),
        ("Regular File", false, true),
        ("Directory", true, false),
    ];
    for (ty, private, exe) in expected {
        let Some(l) = lines.next() else {
            return false;
        };
        let f: Vec<_> = l.split(':').collect();
        if f.len() != 3 || f[0] != ty || f[1].parse::<u32>().ok() != Some(uid) {
            return false;
        }
        let Some(mode) = u32::from_str_radix(f[2], 8).ok() else {
            return false;
        };
        if mode > 0o777
            || mode & 0o022 != 0
            || (private && mode & 0o077 != 0)
            || (exe && mode & 0o100 == 0)
        {
            return false;
        }
    }
    lines.next().is_none()
}
fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\"'\"'"))
}
fn verify<F>(p: &Profile, mut fixed: F) -> R<()>
where
    F: FnMut(&str) -> R<String>,
{
    let os = fixed("/usr/bin/uname -s")?;
    let expected = if p.guard.is_some() {
        "Darwin\n"
    } else {
        "Linux\n"
    };
    if os != expected {
        return Err(if os=="Darwin\n" { "Remote Mac is not protected by this profile: enrolled operating system mismatch. Nothing was dispatched." } else {"Unexpected or indeterminate remote OS; no requested command or unprotected fallback."}.into());
    }
    if let Some(g) = &p.guard {
        let b = format!("{}/bashmac", g.root);
        let sh = format!("{}/launch", g.root);
        let meta = format!(
            "/usr/bin/id -u && LC_ALL=C /usr/bin/stat -f '%HT:%u:%Lp' {} {b} {sh}",
            g.root
        );
        if !permissions(&fixed(&meta).map_err(|_| UNPROTECTED)?) {
            return Err(UNPROTECTED.into());
        }
        // No binary runs until its owner, file mode, path, and enrolled digest were checked.
        if fixed(&format!("/usr/bin/shasum -a 256 {b}")).map_err(|_| UNPROTECTED)?
            != format!("{}  {b}\n", g.digest)
        {
            return Err(UNPROTECTED.into());
        }
        if fixed(&format!("{b} --version")).map_err(|_| UNPROTECTED)?
            != format!("BashMac {}\n", g.version)
        {
            return Err(UNPROTECTED.into());
        }
        if fixed(&format!("{b} pilot supervise {sh} -- {b} pilot policy"))
            .map_err(|_| UNPROTECTED)?
            != "dataless-materialization=off\n"
        {
            return Err(UNPROTECTED.into());
        }
    }
    Ok(())
}
fn remote_command(g: Option<&EnrolledGuard>, req: Option<&str>) -> Option<String> {
    match g {
        None => req.map(str::to_owned),
        Some(g) => {
            let base = format!(
                "{}/bashmac pilot supervise {}/launch -- /bin/zsh -f",
                g.root, g.root
            );
            Some(match req {
                Some(c) => format!("{base} -c {}", quote(c)),
                None => base,
            })
        }
    }
}
pub fn entry(a: &[&str]) -> R<i32> {
    if a == ["--help"] {
        println!("{HELP}");
        return Ok(0);
    }
    let (path, rest) = a.split_first().ok_or(HELP)?;
    let op = operation(rest)?;
    if !crate::sys::materialize_off()
        || !crate::sys::process_io_policy().is_some_and(|p| p & 3 == 1)
    {
        return Err(
            "Local macOS no-hydration policy could not be established; no connection was made."
                .into(),
        );
    }
    let p = Profile::read(path)?;
    verify(&p, |s| probe(&p, s))?;
    let (request, tty) = match op {
        Operation::Probe => {
            println!(
                "{}",
                if p.guard.is_some() {
                    "Remote Darwin: enrolled guard identity, version and supervised child policy verified for this account."
                } else {
                    "Remote Linux: enrolled identity and OS matched; original remote commands are not translated."
                }
            );
            return Ok(0);
        }
        Operation::Shell(tty) => (None, tty || io::stdin().is_terminal()),
        Operation::Run(c, tty) => (Some(c), tty),
    };
    let mut c = p.ssh(tty);
    if let Some(s) = remote_command(p.guard.as_ref(), request) {
        c.arg(s);
    }
    // Recheck the same pinned identity on this final connection. stdin/out/err,
    // native SSH exit status and process signals belong directly to that client.
    Err(format!("Native SSH could not start: {}", c.exec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(mac: bool) -> Profile {
        Profile {
            host: "host.test".into(),
            port: 22,
            user: "tester".into(),
            pins: "/own/pins".into(),
            identity: "/own/identity.pub".into(),
            guard: mac.then(|| EnrolledGuard {
                root: "/own/Guard".into(),
                version: "0.5.0-alpha.1".into(),
                digest: "a".repeat(64),
            }),
        }
    }
    #[test]
    fn no_dynamic_options_in_profile() {
        assert!(parse_fields("format=1\nport=2\nport=4").is_err());
        assert!(parse_fields("format=1\nunknown=3").is_err());
        assert!(!fixed_path("/some/%root/file"));
        assert!(!fixed_path("/some/../etc/foo"));
        assert!(!simple_id("-oTest", true));
        assert!(!simple_id("user@elsewhere", false));
        assert!(operation(&["run", "--", "one", "two"]).is_err());
    }
    #[test]
    fn linux_only_probes_os_and_never_requotes_remote_text() {
        let p = p(false);
        let mut qs = vec![];
        verify(&p, |q| {
            qs.push(q.to_string());
            Ok("Linux\n".into())
        })
        .unwrap();
        assert_eq!(qs, ["/usr/bin/uname -s"]);
        let original = "printf '%s\\n' 'a  b' | native-tool --gnu-flag";
        assert_eq!(
            remote_command(None, Some(original)).as_deref(),
            Some(original)
        );
        assert!(remote_command(None, None).is_none());
        assert!(verify(&p, |_| Ok("Darwin\n".into()))
            .unwrap_err()
            .contains("not protected"));
        assert!(verify(&p, |_| Ok("Linux\nready\n".into())).is_err());
    }
    #[test]
    fn remote_mac_never_infers_enrollment_from_os_or_version() {
        let p = p(true);
        for (stage, bad) in [
            (0, "Linux\n"),
            (
                1,
                "501\nDirectory:501:777\nRegular File:501:700\nDirectory:501:700\n",
            ),
            (2, "unknown\n"),
            (3, "BashMac 0.4.0\n"),
            (4, "dataless-materialization=not-off\n"),
        ] {
            let expected = [
                "Darwin\n".into(),
                "501\nDirectory:501:700\nRegular File:501:700\nDirectory:501:700\n".into(),
                format!("{}  /own/Guard/bashmac\n", "a".repeat(64)),
                "BashMac 0.5.0-alpha.1\n".into(),
                "dataless-materialization=off\n".into(),
            ];
            let mut i = 0;
            let e = verify(&p, |_| {
                let j = i;
                i += 1;
                Ok(if j == stage {
                    bad.to_owned()
                } else {
                    expected[j].clone()
                })
            });
            assert!(e.is_err());
            assert_eq!(i, stage + 1);
        }
    }
    #[test]
    fn remote_guard_file_modes_are_not_a_trust_token_by_themselves() {
        assert!(!permissions(
            "0\nDirectory:0:700\nRegular File:0:700\nDirectory:0:700\n"
        ));
        assert!(!permissions(
            "501\nDirectory:501:700\nSymbolic Link:501:700\nDirectory:501:700\n"
        ));
        assert!(!permissions(
            "501\nDirectory:501:700\nRegular File:501:4700\nDirectory:501:700\n"
        ));
        assert!(!permissions(
            "501\nDirectory:501:700\nRegular File:501:700\nDirectory:503:700\n"
        ));
    }
}
