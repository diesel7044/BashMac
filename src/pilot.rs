//! Isolated launch profile. Target specific compatibility and cloud-content operations;
//! do not require every ordinary native operation to fit the legacy static language.
use crate::{no_mapping, BLOCKED};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

const LINKS: &[&str] = &[
    "find",
    "grep",
    "rgrep",
    "egrep",
    "fgrep",
    "rg",
    "stat",
    "df",
    "uname",
    "wc",
    "head",
    "ls",
    "nproc",
    "rm",
    "trash",
    "cat",
    "tail",
    "brctl",
    "fileproviderctl",
    "sqlite3",
    "apt",
    "apt-get",
    "systemctl",
    "journalctl",
    "dnf",
    "yum",
];
const ICLOUD_LOCK_HELP: &str = "This command can lock iCloud sync; no process started. To check whether a file is local: ls -lO FILE (the word dataless means it is only in iCloud). To get it: brctl download FILE, then wait until ls -lO FILE no longer shows dataless.";
const SQLITE_CLOUD_HELP: &str = "This database is in an iCloud provider container; no process started. Clone the database with cp -c PATH tmp/NAME.db into the project tmp folder and query the clone instead.";
const FIND_DENY: &str = "This find would start programs, delete or write files inside a protected-scope folder; no process started. Listing works: run the same find without -exec, -ok, -delete, -fprint or -fls, then act on the printed paths. Check a file with ls -lO FILE (dataless means it is only in iCloud).";
const RM_DENY: &str = "Refusing to trash a protected path; nothing was moved to Trash.";
const ENTRIES: &[&str] = &[
    "bashmac-terminal",
    "bashmac-agent",
    "bashmac-ssh",
    "bashmac-posix",
];
/// In every shell under BashMac the program itself is there by name.
const CLI: &str = "bashmac";
/// The commands that lock iCloud, for programs that run without the guard.
const ICLOUD: &[&str] = &["brctl", "fileproviderctl", "sqlite3"];
const PF: &str = "BASHMAC_PILOT_EXTRA_PROVIDERS";
const SH: &str = "BASHMAC_PILOT_SHIMS";
pub const HELP: &str = "bashmac pilot bundle RESOURCES (the link folders inside BashMac.app, for the build)\nbashmac pilot prepare NEW_EMPTY_PATH (emits bashmac-terminal, bashmac-agent, bashmac-ssh entries)\nbashmac pilot supervise SHIM_DIR [--provider DIR]... -- PROGRAM [ARG...]\nbashmac pilot search --in DIR --name GLOB | --text LITERAL\nbashmac pilot ssh-entry SHIM_DIR [--provider DIR]... (unauthenticated adapter contract only; not an SSH service)\nbashmac pilot remote --help (explicit, enrolled outbound SSH)\nbashmac pilot policy\nbashmac pilot admin-direct --help\nNo live shell, SSH, apps, or system settings are changed.";
type R<T> = Result<T, String>;
fn err(s: &str) -> i32 {
    eprintln!("BashMac: {s}");
    126
}
fn canon(p: &Path) -> R<PathBuf> {
    p.canonicalize().map_err(|_| {
        "A search scope must be an existing, accessible path. Nothing was scanned.".into()
    })
}
fn directory(p: &Path) -> R<PathBuf> {
    let p = canon(p)?;
    if p.is_dir() {
        Ok(p)
    } else {
        Err("Scope is not a directory.".into())
    }
}
fn trash(p: &Path) -> bool {
    p.components()
        .any(|c| matches!(c,Component::Normal(s) if s==".Trash" || s==".Trashes"))
}
fn unindexed(p: &Path) -> bool {
    trash(p)||p.components().any(|c| matches!(c,Component::Normal(s) if s.to_str().is_some_and(|s|s.ends_with(".noindex")||s==".metadata_never_index")))
}
fn roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(h) = env::var_os("HOME") {
        let h = PathBuf::from(h);
        for d in ["Library/Mobile Documents", "Library/CloudStorage", ".Trash"] {
            let x = h.join(d);
            v.push(x.canonicalize().unwrap_or(x));
        }
    }
    // A nonexisting provider root must not pull file bodies; canonicalization is metadata-only.
    v.extend(extra.iter().cloned());
    v
}
fn protected(candidate: &Path, roots: &[PathBuf]) -> bool {
    let data = candidate
        .strip_prefix("/System/Volumes/Data")
        .map(|p| Path::new("/").join(p));
    let physical = data.as_deref().unwrap_or(candidate);
    // Known provider layout for other local accounts as well; never enumerate their homes.
    let user_path = physical.strip_prefix("/Users").ok().is_some_and(|p| {
        let c: Vec<_> = p
            .components()
            .filter_map(|x| match x {
                Component::Normal(v) => Some(v),
                _ => None,
            })
            .collect();
        match c.as_slice() {
            [] | [_] => true,
            [_, lib] => *lib == "Library",
            [_, lib, provider, ..] => {
                *lib == "Library"
                    && (*provider == "CloudStorage" || *provider == "Mobile Documents")
            }
        }
    });
    unindexed(candidate)
        || user_path
        || physical == Path::new("/")
        || roots
            .iter()
            .any(|r| candidate.starts_with(r) || r.starts_with(candidate))
}
pub(crate) fn provider_root_or_child(p: &Path) -> bool {
    if unindexed(p) {
        return true;
    }
    if roots(&extras()).iter().any(|root| p.starts_with(root)) {
        return true;
    }
    p.components().collect::<Vec<_>>().windows(2).any(|w|matches!(w,[Component::Normal(a),Component::Normal(b)] if *a=="Library" && (*b=="Mobile Documents" || *b=="CloudStorage")))
}
fn extras() -> Vec<PathBuf> {
    env::var_os(PF)
        .map(|p| {
            env::split_paths(&p)
                .filter(|s| !s.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}
pub fn listed_entry(n: &str) -> bool {
    ENTRIES.contains(&n)
}
/// The executable chosen once by the terminal or runner. Do not infer a staging
/// directory from a mutable environment setting when argv[0] cannot identify it.
pub fn named_entry(argv0: &Path, name: &str, raw: &[String]) -> i32 {
    if switched_off() {
        let (program, args) = match (name, raw) {
            ("bashmac-agent", [program, args @ ..]) => (program.as_str(), args),
            ("bashmac-posix", args) => ("/bin/sh", args),
            _ => ("/bin/zsh", raw),
        };
        return plain(program, args);
    }
    let dir = match argv0
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .and_then(|p| directory(p).ok())
    {
        Some(p) => p,
        None => return err("Configure this profile entry using its full staging path."),
    };
    if let Err(e) = verify(&dir) {
        return err(&e);
    }
    let Some(dir) = dir.to_str() else {
        return err("Profile directory must be UTF-8.");
    };
    let mut a: Vec<String> = vec![
        if name == "bashmac-ssh" {
            "ssh-entry".into()
        } else {
            "supervise".into()
        },
        dir.into(),
    ];
    if name == "bashmac-ssh" {
        if !raw.is_empty() {
            return err("SSH adapter does not accept external command-line arguments.");
        }
    } else if name == "bashmac-terminal" {
        if !raw.is_empty() {
            return err("Terminal entry expects no injected arguments.");
        }
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() {
            eprintln!("BashMac Protected: scoped Spotlight searches; cloud-only downloads disabled in this session. Type ordinary zsh commands. 'exit' closes only this session.");
        }
        a.extend(["--".into(), "/bin/zsh".into(), "-f".into()]);
    } else if name == "bashmac-posix" {
        a.extend(["--".into(), "/bin/sh".into()]);
        a.extend_from_slice(raw);
    } else if name == "bashmac-agent" {
        if raw.is_empty() {
            return err("Agent launcher expects PROGRAM and its argument array.");
        }
        a.push("--".into());
        a.extend_from_slice(raw);
    } else {
        return err("Unexpected configured launcher.");
    }
    entry(&a)
}
pub fn is_shim(s: &str) -> bool {
    LINKS.contains(&s)
}
fn link_all(dir: &Path, names: &[&[&str]], target: &Path, mode: u32) -> R<()> {
    fs::DirBuilder::new()
        .mode(mode)
        .create(dir)
        .map_err(|_| "Use a new, previously nonexistent path. Nothing was overwritten.")?;
    for n in names.iter().flat_map(|l| l.iter()) {
        std::os::unix::fs::symlink(target, dir.join(n)).map_err(|_| "Cannot create the links.")?;
    }
    Ok(())
}
fn prepare(p: &Path) -> R<i32> {
    let exe = env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|_| "Cannot identify the pilot binary.")?;
    link_all(p, &[LINKS, ENTRIES, &[CLI]], &exe, 0o700)?;
    verify(p)?;
    Ok(0)
}
/// The two link folders inside BashMac.app; relative, so the app can move.
fn bundle(resources: &Path) -> R<i32> {
    let exe = Path::new("../../MacOS/BashMac");
    link_all(&resources.join("bin"), &[LINKS, ENTRIES, &[CLI]], exe, 0o755)?;
    link_all(&resources.join("icloud"), &[ICLOUD], exe, 0o755)?;
    verify(&resources.join("bin"))?;
    Ok(0)
}
fn verify(p: &Path) -> R<()> {
    let selfpath = env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|_| "Cannot locate pilot.")?;
    let dir = fs::symlink_metadata(p).map_err(|_| "Wrong staging directory.")?;
    #[cfg(target_os = "macos")]
    extern "C" {
        fn geteuid() -> u32;
    }
    #[cfg(target_os = "macos")]
    let uid = unsafe { geteuid() };
    #[cfg(not(target_os = "macos"))]
    let uid = dir.uid();
    if !dir.is_dir() || (dir.mode() & 0o022) != 0 || (dir.uid() != uid && dir.uid() != 0) {
        return Err("The command folder must belong to the current account or root, and nobody else may write to it.".into());
    }
    for e in fs::read_dir(p).map_err(|_| "Cannot inspect private profile directory.")? {
        let n = e
            .map_err(|_| "Cannot inspect a profile entry.")?
            .file_name();
        let ok = n
            .to_str()
            .is_some_and(|k| LINKS.contains(&k) || ENTRIES.contains(&k) || k == CLI);
        if !ok {
            return Err("Unexpected entry in private launch directory. No process started; create a clean profile.".into());
        }
    }
    for n in LINKS.iter().chain(ENTRIES.iter()).chain([CLI].iter()) {
        let f = p.join(n);
        if !fs::symlink_metadata(&f).is_ok_and(|m| m.is_symlink())
            || f.canonicalize().ok().as_ref() != Some(&selfpath)
        {
            return Err(
                "Staging links do not match this binary; recreate a new staging directory.".into(),
            );
        }
    }
    Ok(())
}
fn execute(mut cmd: Command) -> R<i32> {
    use std::os::unix::process::CommandExt;
    let e = cmd.exec();
    Err(format!("Native process could not start: {e}."))
}
/// macOS moves a folder with cloud-only items to iCloud's own Trash without a
/// download, but only for a process that may materialize them; otherwise it fails
/// with -8013. The permission is for this one call.
fn execute_trash(cmd: Command) -> R<i32> {
    if !crate::sys::materialize_on() {
        return Err("macOS did not accept the setting that the Trash needs; nothing was moved.".into());
    }
    execute(cmd)
}
fn protected_process() -> R<()> {
    if !crate::sys::materialize_off()
        || !crate::sys::process_io_policy().is_some_and(|p| p & 3 == 1)
    {
        Err("macOS did not accept no-hydration policy; no child started.".into())
    } else {
        Ok(())
    }
}
fn profile(a: &[String]) -> R<i32> {
    let [s, rest @ ..] = a else {
        return Err(HELP.into());
    };
    let sh = directory(Path::new(s))?;
    verify(&sh)?;
    let mut i = 0;
    let mut extra = vec![];
    while rest.get(i).map(String::as_str) == Some("--provider") {
        let next = rest.get(i + 1).ok_or(HELP)?;
        extra.push(directory(Path::new(next))?);
        i += 2
    }
    if rest.get(i).map(String::as_str) != Some("--") {
        return Err(HELP.into());
    }
    let child = rest.get(i + 1).ok_or(HELP)?;
    let arg = &rest[i + 2..];
    let path = env::var_os("PATH").ok_or("No native search path.")?;
    let mut paths = vec![sh.clone()];
    paths.extend(env::split_paths(&path).filter(|p| !p.as_os_str().is_empty() && p != &sh));
    let raw = Path::new(child);
    // Explicit canonical system-tool argv from a managed runner is also ours to translate.
    // Absolute system paths launched *inside* a native program are not rewritten by PATH.
    let selected = raw
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| is_shim(n))
        .filter(|_| {
            raw.parent()
                .is_some_and(|p| p == Path::new("/usr/bin") || p == Path::new("/bin"))
        })
        .map(|n| sh.join(n))
        .unwrap_or_else(|| raw.to_owned());
    let mut c = Command::new(selected);
    c.args(arg)
        .env(
            "PATH",
            env::join_paths(paths).map_err(|_| "Invalid search path.")?,
        )
        .env(SH, &sh)
        .env(
            PF,
            env::join_paths(extra).map_err(|_| "Invalid provider directory.")?,
        );
    // Someone's own BASH_ENV stays; one that points nowhere is replaced.
    if !env::var_os("BASH_ENV").is_some_and(|f| Path::new(&f).exists()) {
        if let Some(f) = sh.parent().map(|p| p.join("shell.bash")).filter(|f| f.is_file()) {
            c.env("BASH_ENV", f);
        }
    }
    if let Some(on) = crate::app::on_path() {
        c.env(crate::app::ON, on);
    }
    protected_process()?;
    execute(c)
}
#[derive(Debug, PartialEq)]
enum Request {
    Name(String, bool),
    Text(String),
}
#[derive(Debug, PartialEq)]
enum Action {
    Native,
    Legacy,
    Index(PathBuf, Request),
    /// Apple's own trash command, with its arguments unchanged.
    NativeTrash,
    Trash {
        verbose: bool,
        operands: Vec<PathBuf>,
    },
    Deny(&'static str),
    Fail(String, i32),
}
const INCOMPLETE: &str="The Spotlight index may be incomplete. No file bodies were read and no recursive fallback was started.";
const UNSUP: &str="This protected-scope search cannot be translated without changing the requested results. Try 'bashmac pilot search --in DIR --text WORD' for indexed candidate paths, not matching lines. The index may be incomplete; no recursive body scan was started.";
const UNINDEXED:&str="This scope is normally not indexed (Trash or an excluded directory). No recursive fallback. Direct search is a separate gated admin operation, disabled in the ordinary preview.";
fn canonical_or_orig(s: &str) -> PathBuf {
    let p = PathBuf::from(s);
    p.canonicalize().unwrap_or_else(|_| {
        if p.is_absolute() {
            p
        } else {
            env::current_dir().unwrap_or_default().join(p)
        }
    })
}
fn safe_pattern(s: &str, name: bool) -> bool {
    !s.is_empty()
        && s.chars().count() <= 240
        && s.chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c) || (name && c == '*'))
}
fn expr(r: &Request) -> R<String> {
    match r {
        Request::Name(s, i) if safe_pattern(s, true) => Ok(format!(
            // mdfind CLI uses the suffix modifier (verified against a live indexed OS app).
            "kMDItemFSName == \"{s}\"{}",
            if *i { "c" } else { "" }
        )),
        Request::Text(s) if safe_pattern(s, false) => {
            Ok(format!("kMDItemTextContent == \"*{s}*\""))
        }
        _ => Err(
            "No verified Spotlight translation for this literal/pattern. No recursive fallback."
                .into(),
        ),
    }
}
fn index(p: &Path, r: &Request) -> R<i32> {
    protected_process()?;
    let p = directory(p)?;
    if unindexed(&p) {
        return Err(UNINDEXED.into());
    }
    let q = expr(r)?;
    eprintln!("Using the existing Spotlight index in the named scope (indexed candidate paths only, not matching lines). {INCOMPLETE}");
    let mut c = Command::new("/usr/bin/mdfind")
        .arg("-0")
        .arg("-onlyin")
        .arg(&p)
        .arg(q)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Spotlight unavailable: {e}. {INCOMPLETE}"))?;
    let out = c.stdout.take().ok_or("Spotlight output unavailable.")?;
    let mut n = 0usize;
    let mut outw = io::stdout().lock();
    for entry in io::BufReader::new(out).split(0) {
        let entry = entry.map_err(|_| "Cannot read Spotlight result.")?;
        if entry.is_empty() {
            continue;
        };
        outw.write_all(&entry)
            .and_then(|_| outw.write_all(b"\n"))
            .map_err(|_| "Cannot write Spotlight result.")?;
        n += 1;
    }
    let st = c.wait().map_err(|_| "Spotlight status unknown.")?;
    if !st.success() {
        return Err(format!("Spotlight query failed. {INCOMPLETE}"));
    }
    if n == 0 {
        eprintln!("No indexed matches; this is not proof that no file matches. {INCOMPLETE}");
        Ok(1)
    } else {
        Ok(0)
    }
}
/// Primaries that start programs, delete, or write files.
fn find_hazard(v: &[&str]) -> bool {
    v.iter().any(|s| {
        matches!(
            *s,
            "-exec" | "-execdir" | "-ok" | "-okdir" | "-delete" | "-fls"
        ) || s.starts_with("-fprint")
    })
}
fn cloud_only_msg(file: &str) -> String {
    format!("The file is only in iCloud, it was not opened; run brctl download {file}, wait until ls -lO {file} no longer shows dataless, then read it.")
}
fn sys_dataless(s: &str) -> bool {
    crate::sys::is_dataless(s)
        || canonical_or_orig(s)
            .to_str()
            .is_some_and(crate::sys::is_dataless)
}
fn reader_operands<'a>(name: &str, a: &'a [String]) -> Vec<&'a str> {
    let mut after = false;
    let mut out = vec![];
    let mut i = 0;
    while i < a.len() {
        let s = a[i].as_str();
        i += 1;
        if !after && s == "--" {
            after = true;
            continue;
        }
        if !after && s.starts_with('-') && s != "-" {
            if matches!(name, "head" | "tail")
                && matches!(s, "-n" | "-c" | "--lines" | "--bytes")
                && i < a.len()
            {
                i += 1;
            }
            continue;
        }
        out.push(s);
    }
    out
}
fn decode_path_text(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            // Bytes, not a string slice: a slice here could split a multibyte character.
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8 as char);
                i += 3;
                continue;
            }
        }
        if b[i] == b'\\' && i + 1 < b.len() && b[i + 1] == b' ' {
            out.push(' ');
            i += 2;
            continue;
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}
fn sqlite_cloud_db(a: &[String]) -> bool {
    let live = |t: &str| {
        let t = t.to_ascii_lowercase();
        t.contains("library/application support/clouddocs")
            || t.contains("library/application support/fileprovider")
    };
    // Relative names, the current folder and links are resolved from metadata only.
    env::current_dir().is_ok_and(|d| live(&d.to_string_lossy()))
        || a.iter().any(|s| {
            live(&decode_path_text(s))
                || (!s.starts_with('-')
                    && fs::canonicalize(s).is_ok_and(|p| live(&p.to_string_lossy())))
        })
}
fn rm_protected(p: &Path, home: Option<&Path>) -> bool {
    if p == Path::new("/") || trash(p) {
        return true;
    }
    if let Some(h) = home {
        // Home itself, its direct children, and whole project folders in Documents.
        if p == h
            || p.parent() == Some(h)
            || (p.parent() == Some(h.join("Documents").as_path()) && p.is_dir())
        {
            return true;
        }
        let lib = h.join("Library");
        let caches = lib.join("Caches");
        if (p == lib || p.starts_with(&lib)) && !p.starts_with(&caches) {
            return true;
        }
        let mobile = lib.join("Mobile Documents");
        if p == mobile || p.starts_with(&mobile) {
            return true;
        }
    }
    if ["/System", "/usr", "/bin"]
        .iter()
        .any(|s| p.starts_with(Path::new(s)))
        || p == Path::new("/Applications")
    {
        return true;
    }
    protected(p, &roots(&extras()))
}
fn classify_rm(a: &[String]) -> Action {
    let mut recursive = false;
    let mut force = false;
    let mut verbose = false;
    let mut dirmode = false;
    let mut after = false;
    let mut operands = vec![];
    for s in a {
        if after || !s.starts_with('-') || s == "-" {
            operands.push(s.as_str());
            continue;
        }
        if s == "--" {
            after = true;
            continue;
        }
        if s.len() > 1 && s.bytes().skip(1).all(|b| b"rRfvd".contains(&b)) {
            for b in s.bytes().skip(1) {
                match b {
                    b'r' | b'R' => recursive = true,
                    b'f' => force = true,
                    b'v' => verbose = true,
                    b'd' => dirmode = true,
                    _ => (),
                }
            }
        } else {
            return Action::Deny("Unsupported rm option; only -r, -R, -f, -v and -d are translated to /usr/bin/trash. Nothing was moved to Trash.");
        }
    }
    if operands.is_empty() {
        return Action::Deny("Expected at least one operand under the verified rm flags; nothing was moved to Trash.");
    }
    let home = env::var_os("HOME").and_then(|h| PathBuf::from(h).canonicalize().ok());
    let cwd = env::current_dir().unwrap_or_default();
    let mut targets = vec![];
    for op in operands {
        let p = if Path::new(op).is_absolute() {
            PathBuf::from(op)
        } else {
            cwd.join(op)
        };
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => {
                if force {
                    continue;
                }
                return Action::Fail(
                    format!("rm: cannot remove '{op}': No such file or directory"),
                    1,
                );
            }
        };
        if p.file_name().is_none() || matches!(op, "." | "..") {
            return Action::Deny(RM_DENY);
        }
        // The entry itself is removed, so a symlink is judged by where it lives.
        let actual = match (p.parent().map(fs::canonicalize), p.file_name()) {
            (Some(Ok(dir)), Some(n)) if !op.ends_with("/.") => dir.join(n),
            _ => return Action::Deny("Ambiguous rm target; nothing was moved to Trash."),
        };
        if rm_protected(&p, home.as_deref()) || rm_protected(&actual, home.as_deref()) {
            return Action::Deny(RM_DENY);
        }
        if meta.is_dir() && !recursive {
            if dirmode {
                if !fs::read_dir(&p).is_ok_and(|mut it| it.next().is_none()) {
                    return Action::Fail(format!("rm: cannot remove '{op}': Directory not empty"), 1);
                }
            } else {
                return Action::Fail(format!("rm: cannot remove '{op}': Is a directory"), 1);
            }
        }
        targets.push(p);
    }
    Action::Trash {
        verbose,
        operands: targets,
    }
}
fn classify(name: &str, a: &[String], rs: &[PathBuf]) -> Action {
    classify_with(name, a, rs, sys_dataless)
}
fn classify_with<F: Fn(&str) -> bool>(name: &str, a: &[String], rs: &[PathBuf], dataless: F) -> Action {
    let v: Vec<&str> = a.iter().map(String::as_str).collect();
    if name == "brctl" && v.first().is_some_and(|s| matches!(*s, "status" | "dump" | "diagnose" | "monitor")) {
        return Action::Deny(ICLOUD_LOCK_HELP);
    }
    if name == "fileproviderctl"
        && v.first()
            .is_some_and(|s| matches!(*s, "dump" | "diagnose" | "check" | "repair"))
    {
        return Action::Deny(ICLOUD_LOCK_HELP);
    }
    if name == "sqlite3" && sqlite_cloud_db(a) {
        return Action::Deny(SQLITE_CLOUD_HELP);
    }
    if matches!(
        name,
        "apt" | "apt-get" | "systemctl" | "journalctl" | "dnf" | "yum"
    ) {
        return Action::Deny("Linux-only command without a verified mapping.");
    }
    if name == "rm" {
        return classify_rm(a);
    }
    if name == "trash" {
        return Action::NativeTrash;
    }
    if matches!(name, "cat" | "head" | "tail" | "wc") {
        if let Some(f) = reader_operands(name, a).into_iter().find(|s| dataless(s)) {
            return Action::Fail(cloud_only_msg(f), 126);
        }
    }
    if matches!(name, "brctl" | "fileproviderctl" | "sqlite3" | "cat" | "tail") {
        return Action::Native;
    }
    if name == "find" {
        // Darwin find(1): prefix flags and -f path before positional roots.
        let mut t = 0;
        let mut scopes = vec![];
        while let Some(w) = v.get(t) {
            if *w == "-f" {
                if let Some(p) = v.get(t + 1) {
                    scopes.push(canonical_or_orig(p));
                    t += 2;
                    continue;
                }
                return Action::Deny("find -f needs an explicit path.");
            }
            if w.starts_with("-f")
                && w.len() > 2
                && !matches!(*w, "-follow" | "-flags" | "-fstype" | "-false")
            {
                scopes.push(canonical_or_orig(&w[2..]));
                t += 1;
                continue;
            }
            if w.len() > 1 && w.starts_with('-') && w[1..].chars().all(|c| "HLPEXdsx".contains(c)) {
                t += 1;
                continue;
            }
            if *w == "--" {
                t += 1;
            }
            break;
        }
        for w in &v[t..] {
            if w.starts_with('-') || matches!(*w, "!" | "(" | ")") {
                break;
            }
            scopes.push(canonical_or_orig(w));
        }
        if scopes.is_empty() {
            scopes.push(canonical_or_orig("."))
        }
        if scopes.iter().any(|p| protected(p, rs)) {
            if find_hazard(&v) {
                return Action::Deny(FIND_DENY);
            }
            match v.as_slice() {
                [_, fl, q] | [_, fl, q, "-print"]
                    if matches!(*fl, "-name" | "-iname")
                        && safe_pattern(q, true)
                        && !scopes.iter().any(|p| unindexed(p)) =>
                {
                    return Action::Index(
                        scopes[0].clone(),
                        Request::Name(q.to_string(), *fl == "-iname"),
                    )
                }
                _ => {}
            }
            // A find that only lists names and attributes opens no file body, and the
            // process policy keeps cloud-only folders from being fetched: run it natively.
        }
        if v.iter()
            .any(|s| matches!(*s, "-printf" | "-regextype" | "-D" | "-O") || s.starts_with("--"))
        {
            return Action::Legacy;
        }
        return Action::Native;
    }
    if matches!(name, "grep" | "rg" | "rgrep" | "egrep" | "fgrep") {
        let mut recursive = matches!(name, "rg" | "rgrep");
        let mut fixed = name == "fgrep";
        let mut filenames = false;
        let mut ok = true;
        let mut operands = vec![];
        let mut after = false;
        let mut looking_for_pattern = true;
        let mut i = 0;
        while i < v.len() {
            let s = v[i];
            i += 1;
            if !after && s == "--" {
                after = true;
                continue;
            }
            if !after && s.starts_with('-') && s != "-" {
                match s {
                    "--recursive" | "--dereference-recursive" => recursive = true,
                    "--files-with-matches" => filenames = true,
                    "--fixed-strings" => fixed = true,
                    "-d" | "--directories" => {
                        if i < v.len() {
                            let mode = v[i];
                            i += 1;
                            if mode == "recurse" {
                                recursive = true
                            } else {
                                ok = false
                            }
                        } else {
                            ok = false
                        }
                    }
                    "-drecurse" | "--directories=recurse" => recursive = true,
                    "-e" | "--regexp" => {
                        ok = false;
                        if i < v.len() {
                            i += 1;
                            looking_for_pattern = false
                        }
                    }
                    "-f" | "--file" => {
                        ok = false;
                        if i < v.len() {
                            i += 1;
                            looking_for_pattern = false
                        }
                    }
                    _ if !s.starts_with("--") => {
                        for k in s[1..].chars() {
                            match k {
                                'r' | 'R' => recursive = true,
                                'F' => fixed = true,
                                'l' => filenames = true,
                                _ => ok = false,
                            }
                        }
                    }
                    _ => ok = false,
                }
            } else {
                if looking_for_pattern {
                    looking_for_pattern = false;
                }
                operands.push(s)
            }
        }
        // Unknown option shapes must not hide an explicit provider path or a pattern-file.
        // Use every path-shaped existing operand for conservative scope discovery only;
        // no payload is opened. Inexact requests never silently adopt Spotlight semantics.
        let named: Vec<PathBuf> = operands
            .iter()
            .skip(1)
            .map(|p| canonical_or_orig(p))
            .collect();
        if let Some(f) = operands.iter().find(|s| dataless(s)) {
            return Action::Fail(cloud_only_msg(f), 126);
        }
        let mut scopes = named;
        if scopes.is_empty() {
            scopes.push(canonical_or_orig("."))
        }
        let uncertain = !ok
            && v.iter().filter(|s| !s.starts_with('-')).any(|s| {
                let p = Path::new(s);
                p.exists() && protected(&canonical_or_orig(s), rs)
            });
        if recursive && (uncertain || scopes.iter().any(|p| p.is_dir() && protected(p, rs))) {
            if scopes.iter().any(|p| unindexed(p)) {
                return Action::Deny(UNINDEXED);
            }
            if ok
                && fixed
                && filenames
                && operands.len() == 2
                && scopes.len() == 1
                && safe_pattern(operands[0], false)
            {
                return Action::Index(scopes[0].clone(), Request::Text(operands[0].into()));
            }
            return Action::Deny(UNSUP);
        }
        if name == "grep"
            && v.iter().any(|s| {
                s.starts_with("--")
                    && ![
                        "--color=",
                        "--colour=",
                        "--include=",
                        "--exclude=",
                        "--binary-files=",
                        "--context=",
                        "--directories=",
                        "--label=",
                    ]
                    .iter()
                    .any(|p| s.starts_with(p))
                    && !matches!(
                        *s,
                        "--recursive"
                            | "--line-buffered"
                            | "--null"
                            | "--color"
                            | "--colour"
                            | "--text"
                            | "--with-filename"
                            | "--no-filename"
                            | "--number"
                            | "--quiet"
                            | "--silent"
                            | "--help"
                            | "--version"
                            | "--dereference-recursive"
                            | "--files-with-matches"
                            | "--fixed-strings"
                            | "--"
                    )
            })
        {
            return Action::Legacy;
        }
        return Action::Native;
    }
    if matches!(name, "df" | "nproc")
        || (name == "stat" && v.contains(&"-c"))
        || v.iter().any(|s| s.starts_with("--") && *s != "--")
    {
        return Action::Legacy;
    }
    Action::Native
}
fn native(name: &str) -> R<PathBuf> {
    if name == "rg" {
        let sh = env::var_os(SH).and_then(|s| PathBuf::from(s).canonicalize().ok());
        let selfexe = env::current_exe().ok().and_then(|s| s.canonicalize().ok());
        for p in env::split_paths(&env::var_os("PATH").ok_or("No native search path.")?) {
            if !p.is_absolute() || p.canonicalize().ok() == sh {
                continue;
            }
            let x = p.join(name);
            if x.is_file() && x.canonicalize().ok() != selfexe {
                return Ok(x);
            }
        }
        return Err("No existing local rg executable; no substitute body scan.".into());
    }
    let prefix = if matches!(name, "ls" | "cat" | "rm" | "df") {
        "/bin"
    } else {
        "/usr/bin"
    };
    let path = Path::new(prefix).join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err("No verified native binary.".into())
    }
}
/// In BashMac.app with the switch off. A link folder made elsewhere has no switch.
fn switched_off() -> bool {
    crate::app::from_app() && !crate::app::is_on()
}
/// Switched off: the command itself, with nothing checked or changed.
fn plain(program: &str, a: &[String]) -> i32 {
    let mut c = Command::new(program);
    c.args(a);
    execute(c).unwrap_or_else(|e| {
        eprintln!("{program}: {e}");
        127
    })
}
pub fn shim(name: &str, a: &[String]) -> i32 {
    if switched_off() {
        crate::sys::materialize_on();
        return match native(name) {
            Ok(p) => plain(&p.to_string_lossy(), a),
            Err(_) => {
                eprintln!("{name}: command not found");
                127
            }
        };
    }
    let r = (|| -> R<i32> {
        protected_process()?;
        match classify(name, a, &roots(&extras())) {
            Action::Deny(s) => {
                if matches!(
                    name,
                    "apt" | "apt-get" | "systemctl" | "journalctl" | "dnf" | "yum"
                ) {
                    return Err(no_mapping(name, "linux"));
                }
                Err(s.into())
            }
            Action::Index(p, q) => index(&p, &q),
            Action::NativeTrash => {
                let mut c = Command::new("/usr/bin/trash");
                c.args(a);
                execute_trash(c)
            }
            Action::Trash { operands, .. } if operands.is_empty() => Ok(0),
            Action::Trash { verbose, operands } => {
                let mut c = Command::new("/usr/bin/trash");
                if verbose {
                    c.arg("-v");
                }
                c.args(operands);
                execute_trash(c)
            }
            Action::Fail(s, code) => {
                eprintln!("BashMac: {s}");
                Ok(code)
            }
            Action::Legacy => {
                let argv: Vec<String> = ["--".into(), name.into()]
                    .into_iter()
                    .chain(a.iter().cloned())
                    .collect();
                Ok(crate::cli(&argv, true))
            }
            Action::Native => {
                let mut c = Command::new(native(name)?);
                c.args(a);
                execute(c)
            }
        }
    })();
    r.unwrap_or_else(|e| err(&e))
}
pub fn entry(a: &[String]) -> i32 {
    let v: Vec<&str> = a.iter().map(String::as_str).collect();
    let r = match v.as_slice() {
        ["policy"] => match crate::sys::process_io_policy() {
            Some(k) => {
                println!(
                    "dataless-materialization={}",
                    if k & 3 == 1 { "off" } else { "not-off" }
                );
                Ok(0)
            }
            None => Err("macOS policy unknown.".into()),
        },
        // NUL-separated arguments of one own process, for agent-env.sh.
        ["argv", pid] => match pid.parse().ok().and_then(crate::sys::process_args) {
            Some(list) => {
                use std::io::Write;
                let mut data = list.join(&0u8);
                data.push(0);
                std::io::stdout()
                    .write_all(&data)
                    .map(|_| 0)
                    .map_err(|_| "Cannot write the argument list.".into())
            }
            None => Err("Cannot read the argument list of this process.".into()),
        },
        ["bundle", p] => bundle(Path::new(p)),
        ["prepare", p] => prepare(Path::new(p)),
        ["supervise", ..] => profile(&a[1..]),
        ["search", "--in", p, what, q] => match *what {
            "--name" => index(Path::new(p), &Request::Name((*q).into(), false)),
            "--text" => index(Path::new(p), &Request::Text((*q).into())),
            _ => Err(HELP.into()),
        },
        ["remote", rest @ ..] => crate::remote::entry(rest),
        ["ssh-entry", ..] => {
            // Reuse only as an adapter for an *already unrestricted, authorized* shell on a lab.
            // Never install into a restricted command, SFTP-only account or host configuration.
            // The prototype deliberately accepts no substituted user shell or executable.
            let mut argv = a[1..].to_vec();
            argv.extend(["--".into(), "/bin/zsh".into(), "-f".into()]);
            if let Some(original) = env::var_os("SSH_ORIGINAL_COMMAND") {
                let Some(cmd) = original.to_str() else {
                    return err("Non-UTF-8 remote command not forwarded.");
                };
                if !cmd.is_empty() {
                    argv.extend(["-c".into(), cmd.into()]);
                }
            }
            profile(&argv)
        }
        ["admin-direct", ..] => return crate::admin::run(&a[1..]),
        ["--help"] | [] => {
            println!("{HELP}");
            Ok(0)
        }
        _ => Err(HELP.into()),
    };
    r.unwrap_or_else(|e| {
        eprintln!("BashMac: {e}");
        BLOCKED
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).into()).collect()
    }
    fn decide(name: &str, v: &[&str]) -> Action {
        classify_with(name, &args(v), &[], |s| s.contains("CLOUD-ONLY"))
    }
    #[test]
    fn locking_subcommands_refuse_with_shared_guidance_and_others_are_native() {
        for (name, bad) in [
            ("brctl", "status"),
            ("brctl", "dump"),
            ("brctl", "diagnose"),
            ("brctl", "monitor"),
            ("fileproviderctl", "dump"),
            ("fileproviderctl", "diagnose"),
            ("fileproviderctl", "check"),
            ("fileproviderctl", "repair"),
        ] {
            assert_eq!(decide(name, &[bad]), Action::Deny(ICLOUD_LOCK_HELP));
        }
        assert_eq!(decide("brctl", &[]), Action::Native);
        assert_eq!(decide("brctl", &["list"]), Action::Native);
        assert_eq!(decide("brctl", &["download", "a"]), Action::Native);
        assert_eq!(decide("fileproviderctl", &[]), Action::Native);
        assert_eq!(decide("fileproviderctl", &["list"]), Action::Native);
        assert!(ICLOUD_LOCK_HELP.contains("ls -lO FILE"));
        assert!(ICLOUD_LOCK_HELP.contains("dataless"));
        assert!(ICLOUD_LOCK_HELP.contains("brctl download FILE"));
        assert!(ICLOUD_LOCK_HELP.contains("brctl download FILE"));
    }
    #[test]
    fn sqlite3_refuses_provider_paths_including_encoded_file_uris() {
        for p in [
            "/Users/me/Library/Application Support/CloudDocs/store.db",
            "~/Library/Application Support/FileProvider/abc/store.db",
            "file:///Users/me/Library/Application%20Support/CloudDocs/store.db?mode=ro",
            "file:///Users/me/Library/Application Support/FileProvider/abc/store.db",
            "file:Library/Application\\ Support/CloudDocs/store.db",
        ] {
            assert_eq!(
                decide("sqlite3", &[p, "select 1;"]),
                Action::Deny(SQLITE_CLOUD_HELP),
                "{p}"
            );
        }
        assert_eq!(
            decide("sqlite3", &[":memory:", "select 1;"]),
            Action::Native
        );
        assert!(SQLITE_CLOUD_HELP.contains("cp -c"));
        assert!(SQLITE_CLOUD_HELP.contains("tmp"));
    }
    #[test]
    fn dataless_reader_and_grep_refusals_name_first_cloud_only_operand() {
        for (name, v, expected) in [
            ("cat", &["local.txt", "CLOUD-ONLY/a", "CLOUD-ONLY/b"][..], "CLOUD-ONLY/a"),
            ("head", &["-n", "2", "CLOUD-ONLY/a"][..], "CLOUD-ONLY/a"),
            ("tail", &["--", "local.txt", "CLOUD-ONLY/b"][..], "CLOUD-ONLY/b"),
            ("wc", &["-l", "CLOUD-ONLY/a"][..], "CLOUD-ONLY/a"),
            ("grep", &["-n", "needle", "local.txt", "CLOUD-ONLY/a"][..], "CLOUD-ONLY/a"),
            ("grep", &["-e", "needle", "CLOUD-ONLY/a"][..], "CLOUD-ONLY/a"),
        ] {
            match decide(name, v) {
                Action::Fail(m, 126) => {
                    assert!(m.contains("only in iCloud"), "{m}");
                    assert!(m.contains(&format!("brctl download {expected}")), "{m}");
                    assert!(
                        m.contains(&format!("wait until ls -lO {expected} no longer shows dataless")),
                        "{m}"
                    );
                }
                other => panic!("{name} {v:?} -> {other:?}"),
            }
        }
        assert_eq!(decide("cat", &["local.txt"]), Action::Native);
        assert_eq!(decide("tail", &["-n", "2", "local.txt"]), Action::Native);
        assert_eq!(decide("wc", &["--lines", "local.txt"]), Action::Legacy);
        assert_eq!(decide("head", &["--lines=2", "local.txt"]), Action::Legacy);
        assert_eq!(decide("cat", &["-"]), Action::Native);
    }
    #[test]
    fn rm_protection_rules_cover_system_home_library_and_trash() {
        let h = Path::new("/Users/testowner");
        for p in [
            Path::new("/"),
            h,
            Path::new(&h.join("Desktop")),
            Path::new(&h.join("Library")),
            Path::new(&h.join("Library/Preferences")),
            Path::new(&h.join("Library/Mobile Documents")),
            Path::new(&h.join("Library/Mobile Documents/com~apple~CloudDocs")),
            Path::new(&h.join(".Trash/old")),
            Path::new("/System"),
            Path::new("/usr"),
            Path::new("/usr/bin/rm"),
            Path::new("/bin/sh"),
            Path::new("/Applications"),
            Path::new("/Volumes/.Trashes/501/x"),
        ] {
            assert!(rm_protected(p, Some(h)), "should refuse {}", p.display());
        }
        for p in [
            h.join("Library/Caches"),
            h.join("Library/Caches/com.example.tmp/item"),
            h.join("Build/project/tmp/one"),
            PathBuf::from("/Applications/My.app"),
        ] {
            assert!(!rm_protected(&p, Some(h)), "should allow {}", p.display());
        }
    }
    #[test]
    fn sqlite_uri_decoding_handles_percent_escapes_and_escaped_spaces() {
        assert!(decode_path_text("file:///a/Application%20Support/CloudDocs/x")
            .contains("Application Support/CloudDocs"));
        assert!(decode_path_text("Application\\ Support/FileProvider/x")
            .contains("Application Support/FileProvider"));
        // A percent sign next to multibyte text must not panic.
        assert!(!sqlite_cloud_db(&args(&["a.db", "select x like '%a\u{431}%' or '%\u{431}'"])));
    }
}
