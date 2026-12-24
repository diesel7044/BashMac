//! Santa (northpole.dev), the second layer: it refuses the commands that lock iCloud
//! for every program, also those that never open a guarded shell. Santa itself is the
//! original program. A small root helper, a copy of this program, puts our rules into
//! it while BashMac is on and takes them out when BashMac is off or deleted.
//!
//! A mistake in a rule cannot close the Mac: the rules may name only three commands
//! (checked here and by a test), Santa stays in Monitor mode, where everything without
//! a rule runs, and after adding the rules the helper starts the shells, ssh and sudo;
//! if one of them is stopped, it takes the rules out again at once.
use std::{
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const APP: &str = "/Applications/BashMac.app/Contents/MacOS/BashMac";
const HELPER: &str = "/Library/PrivilegedHelperTools/BashMac-Santa";
const PLIST: &str = "/Library/LaunchDaemons/io.bashmac.santa.plist";
const JOB: &str = "system/io.bashmac.santa";
const SANTA: &str = "/Applications/Santa.app";
const CTL: &str = "/Applications/Santa.app/Contents/MacOS/santactl";
const RULES: &str = include_str!("../assets/santa-icloud-rules.json");
/// The only programs a rule of ours may name.
const NAMES: [&str; 3] = [
    "platform:com.apple.brctl",
    "platform:com.apple.fileproviderctl",
    "platform:com.apple.sqlite3",
];

/// Where Santa stands, as the window shows it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Missing = 0,
    /// Waits for the switch under Endpoint Security Extensions.
    Extension = 1,
    /// Waits for Full Disk Access.
    DiskAccess = 2,
    /// Runs, the rules are not in it.
    NoRules = 3,
    On = 4,
}
impl State {
    pub fn from(n: usize) -> State {
        [State::Extension, State::DiskAccess, State::NoRules, State::On]
            .into_iter()
            .find(|s| *s as usize == n)
            .unwrap_or(State::Missing)
    }
}

/// Exit code (None: stopped by a signal or by the time limit) and all it printed.
fn run(limit: u64, program: &str, args: &[&str]) -> (Option<i32>, String) {
    let Ok(mut c) = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return (None, String::new());
    };
    let (mut o, mut e) = (c.stdout.take().unwrap(), c.stderr.take().unwrap());
    let read = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = o.read_to_end(&mut b);
        b
    });
    let errors = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = e.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let code = loop {
        match c.try_wait() {
            Ok(Some(s)) => break s.code(),
            Ok(None) if start.elapsed() < Duration::from_secs(limit) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                break None;
            }
        }
    };
    let mut all = read.join().unwrap_or_default();
    all.extend(errors.join().unwrap_or_default());
    (code, String::from_utf8_lossy(&all).into_owned())
}

/// The value of a key in the flat output of `santactl status --json`.
fn json<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text.split_once(&format!("\"{key}\""))?.1;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    if let Some(s) = rest.strip_prefix('"') {
        return s.split('"').next();
    }
    rest.split(|c: char| c == ',' || c == '}' || c.is_whitespace()).next()
}
/// Mode and number of rules by signing ID, when Santa answers.
fn answers() -> Option<(String, usize)> {
    let (code, text) = run(10, CTL, &["status", "--json"]);
    if code != Some(0) {
        return None;
    }
    let n = json(&text, "signingid_rules")?.parse().ok()?;
    Some((json(&text, "mode")?.to_owned(), n))
}
fn extension_is(state: &str) -> bool {
    run(10, "/usr/bin/systemextensionsctl", &["list"])
        .1
        .lines()
        .any(|l| l.contains("com.northpolesec.santa.daemon") && l.contains(state))
}
pub fn state() -> State {
    if !Path::new(CTL).exists() {
        return State::Missing;
    }
    match answers() {
        Some((_, n)) if n >= NAMES.len() => State::On,
        Some(_) => State::NoRules,
        None if extension_is("[activated enabled]") => State::DiskAccess,
        None => State::Extension,
    }
}

fn rule_is_there(name: &str) -> bool {
    let a = ["rule", "--check", "--signingid", "--identifier", name];
    let (code, text) = run(10, CTL, &a);
    code == Some(0) && !text.contains("No matching rule") && !text.trim().is_empty()
}
fn take_rules_out() -> bool {
    NAMES.iter().all(|name| {
        !rule_is_there(name)
            || run(20, CTL, &["rule", "--remove", "--signingid", "--identifier", name]).0 == Some(0)
    })
}
/// After adding the rules: the locking commands are refused, everything a person
/// needs to get into the Mac starts. The checks never run a real locking command:
/// without the rule brctl prints its usage and sqlite3 fails to open a missing file.
fn rules_are_right() -> Result<(), String> {
    for (p, a) in [
        ("/bin/zsh", vec!["-fc", "exit 0"]),
        ("/bin/bash", vec!["-c", "exit 0"]),
        ("/bin/sh", vec!["-c", "exit 0"]),
        ("/usr/bin/ssh", vec!["-V"]),
        ("/usr/sbin/sshd", vec!["-V"]),
        ("/usr/bin/sudo", vec!["-V"]),
        ("/usr/bin/open", vec!["-h"]),
    ] {
        if run(20, p, &a).0.is_none() {
            return Err(format!("{p} did not start"));
        }
    }
    let usage = |a: &[&str]| run(20, "/usr/bin/brctl", a).1.contains("Usage");
    let db = "/none/Application Support/CloudDocs/x.db";
    let sqlite = |a: &[&str]| run(20, "/usr/bin/sqlite3", a);
    if !usage(&[]) {
        return Err("ordinary brctl is stopped".into());
    }
    if sqlite(&[":memory:", "select 7"]).1.trim() != "7" {
        return Err("ordinary sqlite3 is stopped".into());
    }
    if usage(&["no-such-command", "status"]) {
        return Err("brctl status is not refused".into());
    }
    if sqlite(&[db, "select 1"]).1.contains("unable to open") {
        return Err("sqlite3 on the iCloud database is not refused".into());
    }
    Ok(())
}
fn put_rules_in() -> Result<(), String> {
    let (mode, _) = answers().ok_or("Santa does not answer")?;
    if mode != "Monitor" {
        return Err(format!("Santa is in {mode} mode, not Monitor"));
    }
    let file = format!("/private/var/run/io.bashmac.santa.{}.json", std::process::id());
    fs::write(&file, RULES).map_err(|e| e.to_string())?;
    let (code, text) = run(30, CTL, &["rule", "--import", &file]);
    let _ = fs::remove_file(&file);
    let done = if code == Some(0) {
        std::thread::sleep(Duration::from_secs(1));
        rules_are_right()
    } else {
        Err(format!("Santa did not take the rules: {}", text.trim()))
    };
    if done.is_err() {
        take_rules_out();
    }
    done
}

/// Someone who uses this Mac has BashMac switched on.
fn switched_on() -> bool {
    fs::read_dir("/Users").is_ok_and(|d| {
        d.flatten().any(|u| {
            u.path()
                .join("Library/Application Support/BashMac/on")
                .symlink_metadata()
                .is_ok()
        })
    })
}
/// The app is gone: nothing of BashMac stays, and Santa goes too if BashMac brought it.
fn remove_all(santa_too: bool) {
    if santa_too && Path::new(SANTA).exists() {
        remove_santa();
    }
    let _ = fs::remove_file(PLIST);
    let _ = fs::remove_file(HELPER);
    for r in ["io.bashmac.app.pkg", "io.bashmac.santa.pkg"] {
        run(20, "/usr/sbin/pkgutil", &["--forget", r]);
    }
    // Stops this process as well.
    run(20, "/bin/launchctl", &["bootout", JOB]);
}
/// The steps of Santa's own uninstall script. macOS asks the person for the password
/// before the extension goes; without it Santa stays, without rules, and stops nothing.
fn remove_santa() {
    let (_, uid) = run(5, "/usr/bin/stat", &["-f", "%u", "/dev/console"]);
    let (_, user) = run(5, "/usr/bin/stat", &["-f", "%Su", "/dev/console"]);
    let (uid, user) = (uid.trim(), user.trim());
    if extension_is("[activated") {
        let gui = format!("{SANTA}/Contents/MacOS/Santa");
        let a = ["asuser", uid, "/usr/bin/sudo", "-u", user, &gui, "--unload-system-extension"];
        run(120, "/bin/launchctl", &a);
        // One that was never allowed goes together with Santa.app.
        if extension_is("[activated enabled]") {
            eprintln!("BashMac: Santa stays, its removal was not confirmed.");
            return;
        }
    }
    for s in ["bundleservice", "metricservice", "syncservice"] {
        run(10, "/bin/launchctl", &["remove", &format!("com.northpolesec.santa.{s}")]);
        let _ = fs::remove_file(format!("/Library/LaunchDaemons/com.northpolesec.santa.{s}.plist"));
    }
    run(10, "/bin/launchctl", &["asuser", uid, "/bin/launchctl", "remove", "com.northpolesec.santa"]);
    for f in [
        "/Library/LaunchAgents/com.northpolesec.santa.plist",
        "/private/etc/newsyslog.d/com.northpolesec.santa.newsyslog.conf",
        "/usr/local/bin/santactl",
        "/usr/local/share/zsh/site-functions/_santactl",
    ] {
        let _ = fs::remove_file(f);
    }
    for d in [SANTA, "/private/var/db/santa"] {
        if let Err(e) = fs::remove_dir_all(d) {
            eprintln!("BashMac: {d}: {e}");
        }
    }
    run(20, "/usr/sbin/pkgutil", &["--forget", "com.northpolesec.santa"]);
}

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

/// The root helper, started by launchd. `santa_too`: BashMac brought Santa to this Mac.
pub fn guard(santa_too: bool) -> i32 {
    if !std::env::current_exe().is_ok_and(|p| p == Path::new(HELPER)) {
        eprintln!("BashMac: only the installed helper does this.");
        return 1;
    }
    extern "C" {
        fn signal(sig: i32, f: extern "C" fn(i32)) -> usize;
    }
    // SIGTERM: its switch in Login Items went off, or the Mac shuts down.
    unsafe { signal(15, stop) };
    // None: not known yet, Santa did not answer.
    let mut rules: Option<bool> = None;
    let mut failed = false;
    let mut missing = 0;
    let mut wait = 0;
    loop {
        if STOP.load(Ordering::Relaxed) {
            if answers().is_some() {
                take_rules_out();
            }
            return 0;
        }
        missing = if Path::new(APP).exists() { 0 } else { missing + 1 };
        let want = missing < 3 && switched_on();
        if !want {
            failed = false;
        }
        if wait > 0 {
            wait -= 1;
        } else if rules != Some(want) && !(want && failed) {
            if answers().is_none() {
                // Not allowed yet: look again in 6 seconds.
                wait = 2;
            } else if want {
                match put_rules_in() {
                    Ok(()) => rules = Some(true),
                    Err(e) => {
                        eprintln!("BashMac: no Santa rules: {e}.");
                        (failed, rules) = (true, Some(false));
                    }
                }
            } else if take_rules_out() {
                rules = Some(false);
            }
        }
        if missing >= 10 {
            remove_all(santa_too);
            return 0;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_rules_name_only_the_three_commands_and_never_block_them_whole() {
        let mut ids: Vec<&str> = RULES
            .split("\"identifier\"")
            .skip(1)
            .map(|s| s.split('"').nth(1).unwrap())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, NAMES);
        for (key, value) in [("rule_type", "SIGNINGID"), ("policy", "CEL")] {
            let all: Vec<&str> = RULES
                .split(&format!("\"{key}\""))
                .skip(1)
                .map(|s| s.split('"').nth(1).unwrap())
                .collect();
            assert_eq!(all, [value; 3]);
        }
        assert_eq!(RULES.matches("? SILENT_GUI_BLOCKLIST : ALLOWLIST\"").count(), 3);
        assert_eq!(RULES.matches("BLOCKLIST").count(), 3);
    }
    #[test]
    fn santa_status_is_read() {
        let t = "{\n \"daemon\" : {\n \"mode\" : \"Monitor\",\n \"x\" : 1 },\n \"rule_types\" : { \"signingid_rules\" : 3,\n \"cdhash_rules\" : 0 } }";
        assert_eq!(json(t, "mode"), Some("Monitor"));
        assert_eq!(json(t, "signingid_rules"), Some("3"));
        assert_eq!(json(t, "cdhash_rules"), Some("0"));
        assert_eq!(json(t, "none"), None);
    }
    #[test]
    fn a_program_that_hangs_or_dies_has_no_exit_code() {
        assert_eq!(run(5, "/bin/sh", &["-c", "echo a; exit 3"]), (Some(3), "a\n".into()));
        assert_eq!(run(5, "/bin/sh", &["-c", "kill -9 $$"]).0, None);
        assert_eq!(run(1, "/bin/sleep", &["9"]).0, None);
    }
}
