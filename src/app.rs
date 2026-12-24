//! BashMac as a Mac app: the background item and what it switches on and off.
//! The protection is on exactly while the background item runs, so the switch in
//! System Settings > Login Items is the only switch. The window is in window.rs.
use std::{
    env, fs, io,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

/// A lab copy is built with a label of its own.
pub const LABEL: &str = match option_env!("BASHMAC_LAB_LABEL") {
    Some(l) => l,
    None => "io.bashmac.app.background",
};
const TAIL: &str = "# BashMac: the app takes this line out when it is switched off";
const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
/// Lab only: print the changes to the login session instead of making them.
const LAB: &str = "BASHMAC_LAB";

/// Name of the variable that holds the path of the "on" file. Programs that
/// change HOME still find it.
pub const ON: &str = "BASHMAC_ON";
fn on_file(home: &Path) -> PathBuf {
    home.join("Library/Application Support/BashMac/on")
}
pub fn on_path() -> Option<PathBuf> {
    env::var_os(ON)
        .filter(|s| !s.is_empty())
        .or_else(|| env::var_os("HOME").map(|h| on_file(Path::new(&h)).into()))
        .map(PathBuf::from)
}
/// Switched on? Only a clear "no such file" counts as off.
pub fn is_on() -> bool {
    on_path().is_some_and(|p| {
        !matches!(fs::symlink_metadata(p), Err(e) if e.kind() == io::ErrorKind::NotFound)
    })
}
/// Does this program run from inside BashMac.app?
pub fn from_app() -> bool {
    resources().is_ok()
}

/// Contents/Resources of the app this program runs from.
fn resources() -> Result<PathBuf, String> {
    let exe = env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|_| "Cannot find the app.")?;
    let contents = exe.parent().and_then(Path::parent);
    let res = contents
        .map(|c| c.join("Resources"))
        .filter(|r| r.join("shell.zsh").is_file())
        .ok_or("This program does not run from BashMac.app.")?;
    let text = res.to_str().ok_or("The path of the app is not UTF-8.")?;
    if text.contains('\'') || text.contains(':') || text.contains("/AppTranslocation/") {
        return Err("Move BashMac to the Applications folder first.".into());
    }
    Ok(res)
}

fn hook_line(res: &Path) -> String {
    let f = res.join("shell.zsh");
    let f = f.display();
    format!("if [[ -r '{f}' ]]; then source '{f}' \"$0\" \"$@\"; fi {TAIL}")
}
fn without_hook(text: &[u8]) -> Vec<u8> {
    text.split_inclusive(|b| *b == b'\n')
        .filter(|l| !l.trim_ascii_end().ends_with(TAIL.as_bytes()))
        .collect::<Vec<_>>()
        .concat()
}
/// Put our line first in ~/.zshenv, or take it out. Everything else stays byte
/// for byte; a file that held only our line goes away.
fn set_hook(home: &Path, line: Option<&str>) -> io::Result<()> {
    let link = home.join(".zshenv");
    let file = link.canonicalize().unwrap_or(link);
    let (old, mode) = match fs::read(&file) {
        Ok(b) => (b, fs::metadata(&file)?.permissions().mode() & 0o777),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (vec![], 0o600),
        Err(e) => return Err(e),
    };
    let rest = without_hook(&old);
    let mut new = line
        .map(|l| format!("{l}\n").into_bytes())
        .unwrap_or_default();
    new.extend_from_slice(&rest);
    if new == old {
        return Ok(());
    }
    if new.is_empty() {
        return fs::remove_file(&file);
    }
    let tmp = file.with_file_name(format!(".zshenv.bashmac-{}", std::process::id()));
    let done = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)
        .and_then(|mut f| f.write_all(&new).and_then(|_| f.sync_all()))
        .and_then(|_| fs::rename(&tmp, &file));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

fn launchctl(args: &[&str]) -> Option<String> {
    // The lab never changes the login session; its own background item is real.
    if env::var_os(LAB).is_some() && args[0].ends_with("env") {
        eprintln!("launchctl {}", args.join(" "));
        return None;
    }
    let o = Command::new("/bin/launchctl").args(args).output().ok()?;
    let s = String::from_utf8(o.stdout).ok()?;
    Some(s.trim_end().to_owned()).filter(|s| o.status.success() && !s.is_empty())
}
fn path_without(path: &str, ours: &str) -> String {
    path.split(':')
        .filter(|p| !p.is_empty() && *p != ours)
        .collect::<Vec<_>>()
        .join(":")
}
/// Variables for apps opened from now on.
fn session(res: &Path, home: &Path, on: bool) {
    let (icloud, bash) = (res.join("icloud"), res.join("shell.bash"));
    let (icloud, bash) = (icloud.to_string_lossy(), bash.to_string_lossy());
    let now = launchctl(&["getenv", "PATH"]).unwrap_or_else(|| SYSTEM_PATH.into());
    let clean = path_without(&now, &icloud);
    if on {
        launchctl(&["setenv", "PATH", &format!("{icloud}:{clean}")]);
        launchctl(&["setenv", "BASH_ENV", &bash]);
        launchctl(&["setenv", ON, &on_file(home).to_string_lossy()]);
    } else {
        if clean == SYSTEM_PATH || clean.is_empty() {
            launchctl(&["unsetenv", "PATH"]);
        } else {
            launchctl(&["setenv", "PATH", &clean]);
        }
        if launchctl(&["getenv", "BASH_ENV"]).is_none_or(|v| v == bash) {
            launchctl(&["unsetenv", "BASH_ENV"]);
        }
        launchctl(&["unsetenv", ON]);
    }
}
/// A new shell has to answer under the guard within 10 seconds.
fn shell_opens(res: &Path, home: &Path) -> bool {
    let Ok(mut c) = Command::new("/bin/zsh")
        .args(["-c", "print -r -- \"OPEN:$BASHMAC_PILOT_SHIMS\""])
        .env_clear()
        .env("HOME", home)
        .env("PATH", SYSTEM_PATH)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Ok(Some(_)) = c.try_wait() {
            let out = c.wait_with_output().map(|o| o.stdout).unwrap_or_default();
            return out == format!("OPEN:{}/bin\n", res.display()).into_bytes();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = c.kill();
    let _ = c.wait();
    false
}
fn switch_on(res: &Path, home: &Path) -> Result<(), String> {
    let on = on_file(home);
    let say = |e: io::Error| format!("Cannot switch on: {e}.");
    fs::create_dir_all(on.parent().unwrap()).map_err(say)?;
    fs::write(
        &on,
        b"BashMac is on. The app takes this file out when it is switched off.\n",
    )
    .map_err(say)?;
    set_hook(home, Some(&hook_line(res))).map_err(say)?;
    if !shell_opens(res, home) {
        return Err("A new shell did not open under BashMac.".into());
    }
    session(res, home, true);
    Ok(())
}
fn switch_off(res: &Path, home: &Path) {
    let on = on_file(home);
    let _ = fs::remove_file(&on);
    let _ = fs::remove_dir(on.parent().unwrap());
    if let Err(e) = set_hook(home, None) {
        eprintln!("BashMac: cannot change ~/.zshenv: {e}. Its line does nothing while BashMac is off.");
    }
    session(res, home, false);
}

/// The background item. macOS starts it at login and when the switch in Login
/// Items goes on, and stops it with SIGTERM when the switch goes off.
#[cfg(target_os = "macos")]
fn agent() -> Result<i32, String> {
    extern "C" {
        fn pthread_sigmask(how: i32, set: *const u32, old: *mut u32) -> i32;
        fn sigwait(set: *const u32, sig: *mut i32) -> i32;
    }
    const SIG_BLOCK: i32 = 1;
    const SIG_SETMASK: i32 = 3;
    let res = resources()?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("No home folder.")?);
    if let Err(e) = switch_on(&res, &home) {
        switch_off(&res, &home);
        // Exit code 0: macOS does not start it again in a loop.
        eprintln!("BashMac: {e} It is switched off again.");
        return Ok(0);
    }
    // Blocked only now: the programs started above must not inherit the mask.
    // SIGHUP 1, SIGINT 2, SIGTERM 15.
    let set: u32 = 1 | (1 << 1) | (1 << 14);
    if unsafe { pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut()) } != 0 {
        switch_off(&res, &home);
        return Err("Cannot prepare for the stop signal.".into());
    }
    let (r, h) = (res.clone(), home.clone());
    std::thread::spawn(move || {
        let mut missing = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            missing = if r.exists() { 0 } else { missing + 1 };
            if missing == 3 {
                // The app was deleted: leave nothing behind.
                let none = 0u32;
                unsafe { pthread_sigmask(SIG_SETMASK, &none, std::ptr::null_mut()) };
                switch_off(&r, &h);
                std::process::exit(0);
            }
        }
    });
    let mut sig = 0;
    unsafe { sigwait(&set, &mut sig) };
    switch_off(&res, &home);
    // Not 0: if someone only killed the process, macOS starts it again.
    Ok(1)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    New,
    On,
    SwitchedOff,
}
/// Did the background item switch BashMac on after this moment?
#[cfg(target_os = "macos")]
fn switched_on_since(begun: SystemTime, home: &Path, seconds: u64, refused: &dyn Fn() -> bool) -> bool {
    let wait = Instant::now();
    while wait.elapsed() < Duration::from_secs(seconds) {
        let at = fs::metadata(on_file(home)).and_then(|m| m.modified());
        if at.is_ok_and(|t| t >= begun) {
            return true;
        }
        if refused() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}
/// Add BashMac to Login Items. A switch the owner turned off stays off.
#[cfg(target_os = "macos")]
pub fn start() -> Result<Item, String> {
    use crate::window::login_item;
    extern "C" {
        fn getuid() -> u32;
    }
    let res = resources()?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("No home folder.")?);
    let target = format!("gui/{}/{LABEL}", unsafe { getuid() });
    let begun = SystemTime::now();
    let job = |what: &str| launchctl(&["print", &target]).is_some_and(|s| s.contains(what));
    let add = || {
        let mut added = login_item::add();
        for _ in 0..5 {
            if added.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
            added = login_item::add();
        }
        added
    };
    let result;
    match login_item::state() {
        Item::SwitchedOff => return Ok(Item::SwitchedOff),
        Item::On => {
            // An update: the running background item is still the old program.
            launchctl(&["kickstart", "-k", &target]);
            if switched_on_since(begun, &home, 10, &|| job("spawn failed")) {
                result = Ok(());
            } else {
                // The item is not loaded: add it anew.
                let _ = login_item::remove();
                result = add();
            }
        }
        Item::New => result = add(),
    }
    let on = result.is_ok() && switched_on_since(begun, &home, 15, &|| false);
    if !on && !job("\tstate = running") {
        // Never leave the checks on without the background item that takes them out.
        switch_off(&res, &home);
    }
    result?;
    Ok(login_item::state())
}

#[cfg(target_os = "macos")]
pub fn opened_from_finder() -> bool {
    extern "C" {
        fn getppid() -> i32;
    }
    resources().is_ok() && unsafe { getppid() } == 1
}
#[cfg(not(target_os = "macos"))]
pub fn opened_from_finder() -> bool {
    false
}
#[cfg(target_os = "macos")]
pub fn entry(what: &str) -> i32 {
    let say = |on: bool| println!("BashMac is {}.", if on { "on" } else { "off" });
    let r = match what {
        "agent" => agent(),
        "window" => return crate::window::show(),
        "start" => start().map(|s| {
            say(s == Item::On && is_on());
            i32::from(s == Item::New)
        }),
        _ => {
            say(is_on());
            Ok(0)
        }
    };
    r.unwrap_or_else(|e| {
        eprintln!("BashMac: {e}");
        1
    })
}
#[cfg(not(target_os = "macos"))]
pub fn entry(_: &str) -> i32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_line_in_zshenv_comes_and_goes_without_touching_the_rest() {
        let home = env::temp_dir().join(format!("bashmac-hook-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let f = home.join(".zshenv");
        let line = hook_line(Path::new("/Applications/BashMac.app/Contents/Resources"));
        set_hook(&home, Some(&line)).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), format!("{line}\n"));
        set_hook(&home, None).unwrap();
        assert!(!f.exists());
        let own = b"export A=1\n# no newline \xff at the end";
        fs::write(&f, own).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        for _ in 0..2 {
            set_hook(&home, Some(&line)).unwrap();
        }
        let both = fs::read(&f).unwrap();
        assert!(both.starts_with(line.as_bytes()) && both.ends_with(own));
        assert_eq!(both.len(), line.len() + 1 + own.len());
        set_hook(&home, None).unwrap();
        assert_eq!(fs::read(&f).unwrap(), own);
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o644);
        fs::remove_dir_all(&home).unwrap();
    }
    #[test]
    fn our_folder_leaves_the_search_path_and_the_rest_stays() {
        assert_eq!(
            path_without("/a b/icloud:/usr/bin::/bin", "/a b/icloud"),
            "/usr/bin:/bin"
        );
    }
}
