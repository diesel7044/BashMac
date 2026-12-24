//! Explicit agent launcher for macOS. Parse/plan ALL statements, then spawn only
//! pinned macOS tools with argv (never the source text or the user's PATH).
//! This is a bounded compatibility language, not a sandbox for native programs.
mod admin;
mod app;
mod santa;
mod pilot;
mod platform;
mod remote;
#[cfg(target_os = "macos")]
mod window;
pub use pilot::{
    is_shim as pilot_shim_name, listed_entry as pilot_entry_name, named_entry as pilot_named_entry,
    shim as pilot_shim,
};
pub use app::{entry as app_entry, opened_from_finder};
use platform as sys;
const BLOCKED: i32 = 126;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};

const HEADER: &str = "Blocked before execution: this command is running on macOS. Use a macOS command, not a Linux command.";
const MAX_BYTES: usize = 256 * 1024;
const MAX_STAGES: usize = 256;
const MAX_PIPE: usize = 32;
const MAX_DEPTH: usize = 4;
type Stage = Vec<String>;
type Pipe = Vec<Step>;
type Plan = Vec<Pipe>;
type Res<T> = Result<T, String>;

#[derive(Debug, Clone)]
struct Site {
    file: String,
    line: usize,
}
impl Site {
    fn direct() -> Self {
        Self {
            file: "command".into(),
            line: 1,
        }
    }
    fn bad(&self, msg: &str) -> String {
        format!("{HEADER}\n{}:{}: {msg}", self.file, self.line)
    }
}
fn label(s: &str) -> String {
    s.chars()
        .take(200)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}
pub fn no_mapping(name: &str, kind: &str) -> String {
    refusal(
        &Site::direct(),
        name,
        if kind == "linux" {
            "Linux-only command without a verified mapping"
        } else {
            "unverified GNU/Linux option"
        },
    ) + "\n"
}
pub fn safe_name(s: &str) -> String {
    command_name(s)
}
fn command_name(s: &str) -> String {
    let b = s.rsplit('/').next().unwrap_or("");
    if !b.is_empty()
        && b.len() <= 64
        && b.bytes()
            .all(|n| n.is_ascii_alphanumeric() || b"_.-:".contains(&n))
    {
        b.into()
    } else {
        "<unverified command>".into()
    }
}
fn hint(name: &str) -> &'static str {
    match name {
        "systemctl" | "service" => "For read-only service diagnostics use /bin/launchctl list. Service changes have no automatic equivalent here.",
        "find" => "Use BSD find PATH -name PATTERN for a filesystem walk; for an indexed name search use mdfind -onlyin DIRECTORY -name NAME.",
        "locate" | "fd" | "fdfind" | "mdfind" => "For indexed name search use mdfind -onlyin DIRECTORY -name NAME; use BSD find if the index is not sufficient.",
        "df" => "For available disk capacity including purgeable space use bashmac space, or df -h PATH through bashmac run.",
        "rm" | "trash" => "Only a single existing regular file under an explicit --trash-root can go to native Trash. Recursive and force forms are not translated.",
        "stat" => "For file size use /usr/bin/stat -f %z FILE.",
        _ => "No verified native equivalent for this invocation."
    }
}
fn refusal(at: &Site, name: &str, why: &str) -> String {
    let n = command_name(name);
    at.bad(&format!("{n}: {why}. {}", hint(&n)))
}

// Static POSIX shell subset: quoted literal words, comments, command lists
// and pipelines. Anything with dynamic evaluation is deliberately unrepresentable.
fn parse_line(input: &str, at: &Site) -> Res<Vec<Vec<Stage>>> {
    let mut lines = Vec::new();
    let mut pipe = Vec::new();
    let mut argv = Vec::new();
    let mut word = String::new();
    let mut tok = false;
    let mut quote = None;
    let mut chars = input.chars().peekable();
    let flush = |argv: &mut Stage, w: &mut String, on: &mut bool| {
        if *on {
            argv.push(std::mem::take(w));
            *on = false;
        }
    };
    while let Some(c) = chars.next() {
        if c.is_control() && c != '\t' {
            return Err(at.bad("Control characters in shell source are not supported."));
        }
        match quote {
            Some('\'') => { if c == '\'' { quote = None; } else { word.push(c); } }
            Some('"') => match c {
                '"' => quote = None,
                '$' | '`' => return Err(at.bad("Dynamic shell expansion is not supported; use literal macOS argv.")),
                '\\' => {
                    let n = chars.next().ok_or_else(|| at.bad("Incomplete quoted escape."))?;
                    if !matches!(n, '$' | '`' | '\\' | '"') { word.push('\\'); }
                    word.push(n);
                }
                _ => word.push(c),
            },
            None => match c {
                ' ' | '\t' => flush(&mut argv, &mut word, &mut tok),
                '#' if !tok => break,
                '\'' | '"' => { tok = true; quote = Some(c); },
                '\\' => { tok = true; word.push(chars.next().ok_or_else(|| at.bad("Continued lines are not supported."))?); },
                ';' | '|' => {
                    flush(&mut argv, &mut word, &mut tok);
                    if argv.is_empty() { return Err(at.bad("Empty stage or unsupported shell operator.")); }
                    pipe.push(std::mem::take(&mut argv));
                    if c == ';' { lines.push(std::mem::take(&mut pipe)); }
                }
                '$' | '`' | '<' | '>' | '&' | '(' | ')' | '{' | '}' | '*' | '?' | '[' | ']' | '~' =>
                    return Err(at.bad("Dynamic shell syntax or redirection is not supported. Quote literal patterns; use a reviewed static script.")),
                _ => { tok = true; word.push(c); }
            },
            _ => unreachable!(),
        }
    }
    if quote.is_some() {
        return Err(at.bad("Unclosed or multiline shell quote."));
    }
    flush(&mut argv, &mut word, &mut tok);
    if !argv.is_empty() {
        pipe.push(argv);
        lines.push(pipe);
    } else if !pipe.is_empty() {
        return Err(at.bad("Incomplete pipeline."));
    }
    Ok(lines)
}

#[derive(Debug)]
enum Step {
    Tool(&'static str, Vec<String>),
    Capacity(Vec<String>),
    Trash {
        root: PathBuf,
        request: PathBuf,
        canonical: PathBuf,
        identity: (u64, u64),
    },
}
impl Step {
    fn display(&self) -> &str {
        match self {
            Self::Tool(p, _) => p,
            Self::Capacity(_) => "macOS capacity including purgeable",
            Self::Trash { .. } => "/usr/bin/trash",
        }
    }
}
struct Builder {
    trash_root: Option<PathBuf>,
    count: usize,
    bytes: usize,
}
impl Builder {
    fn new(trash_root: Option<PathBuf>) -> Self {
        // Neither the translation planner nor a subprocess may resolve programs
        // via a caller-provided PATH or a shim.
        Self {
            trash_root,
            count: 0,
            bytes: 0,
        }
    }
    fn text(&mut self, text: &str, file: &str, depth: usize) -> Res<Plan> {
        self.bytes = self.bytes.saturating_add(text.len());
        if self.bytes > MAX_BYTES {
            return Err(Site {
                file: file.into(),
                line: 1,
            }
            .bad("Script size exceeds the review limit."));
        }
        let mut all = vec![];
        for (i, line) in text.split('\n').enumerate() {
            let at = Site {
                file: file.into(),
                line: i + 1,
            };
            for stages in parse_line(line, &at)? {
                let mut parts = Vec::new();
                let single = stages.len() == 1;
                for argv in stages {
                    let mut inner = self.argv(&argv, &at, depth)?;
                    if single {
                        all.append(&mut inner);
                    } else if inner.len() == 1 {
                        parts.append(&mut inner[0]);
                    } else {
                        return Err(at.bad("A multi-statement or empty nested script is not supported within a pipeline."));
                    }
                }
                if parts.len() > MAX_PIPE {
                    return Err(at.bad("Pipeline exceeds the review limit."));
                }
                if !parts.is_empty() {
                    if parts.iter().any(|s| matches!(s, Step::Trash { .. })) {
                        return Err(at.bad("Trash is not allowed within a pipeline."));
                    }
                    all.push(parts);
                }
            }
        }
        if all.is_empty() {
            all.push(vec![Step::Tool("/usr/bin/true", vec![])]);
        }
        Ok(all)
    }
    fn file(&mut self, raw: &str, at: &Site, depth: usize, need_shebang: bool) -> Res<Plan> {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::MetadataExt;
        use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
        // Darwin O_NOFOLLOW and O_NONBLOCK, verified against sys/fcntl.h;
        // do not follow a substituted symlink and never block on a FIFO.
        let file = File::options()
            .read(true)
            .custom_flags(0x0100 | 0x0004)
            .open(raw)
            .map_err(|_| at.bad("Cannot open the named script as a local regular file."))?;
        let meta = file
            .metadata()
            .map_err(|_| at.bad("Cannot inspect script."))?;
        if !meta.is_file() || meta.file_type().is_fifo() || meta.len() > MAX_BYTES as u64 {
            return Err(at.bad("Only small regular shell scripts are accepted."));
        }
        #[cfg(target_os = "macos")]
        if meta.st_flags() & sys::SF_DATALESS != 0 {
            return Err(at.bad("A cloud-only script is not downloaded or executed."));
        }
        let mut text = String::new();
        file.take((MAX_BYTES + 1) as u64)
            .read_to_string(&mut text)
            .map_err(|_| at.bad("Cannot review script as UTF-8 text."))?;
        if text.contains('\0') {
            return Err(at.bad("Binary files are not shell scripts."));
        }
        let shebang = text.lines().next().unwrap_or("");
        if (need_shebang || shebang.starts_with("#!"))
            && !matches!(shebang, "#!/bin/sh" | "#!/bin/bash" | "#!/bin/zsh")
        {
            return Err(
                at.bad("Only a literal macOS /bin/sh, /bin/bash or /bin/zsh shebang is verified.")
            );
        }
        self.text(&text, &label(raw), depth + 1)
    }
    fn argv(&mut self, argv: &[String], at: &Site, depth: usize) -> Res<Plan> {
        if depth > MAX_DEPTH {
            return Err(at.bad("Nested script exceeds the review limit."));
        }
        let (cmd, args) = argv
            .split_first()
            .ok_or_else(|| at.bad("Expected a command."))?;
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        if matches!(
            cmd.as_str(),
            "sh" | "/bin/sh" | "bash" | "/bin/bash" | "zsh" | "/bin/zsh"
        ) {
            return match a.as_slice() {
                ["-c", text] => {
                    self.text(text, &format!("{}:{} (-c)", at.file, at.line), depth + 1)
                }
                [path] if !path.starts_with('-') => self.file(path, at, depth, false),
                _ => Err(refusal(
                    at,
                    cmd,
                    "only a static -c string or one local script can be reviewed",
                )),
            };
        }
        if cmd.contains('/')
            && !cmd.starts_with("/usr/bin/")
            && !cmd.starts_with("/usr/sbin/")
            && !cmd.starts_with("/bin/")
        {
            return if args.is_empty() {
                self.file(cmd, at, depth, true)
            } else {
                Err(refusal(at, cmd, "unknown executable or script arguments"))
            };
        }
        self.count += 1;
        if self.count > MAX_STAGES {
            return Err(at.bad("Command count exceeds the review limit."));
        }
        let name = cmd.rsplit('/').next().unwrap();
        let canonical = match name {
            "pwd" => "/bin/pwd",
            "ls" => "/bin/ls",
            "echo" => "/bin/echo",
            "cat" => "/bin/cat",
            "rm" => "/bin/rm",
            "printf" => "/usr/bin/printf",
            "true" => "/usr/bin/true",
            "false" => "/usr/bin/false",
            "uname" => "/usr/bin/uname",
            "sw_vers" => "/usr/bin/sw_vers",
            "wc" => "/usr/bin/wc",
            "head" => "/usr/bin/head",
            "grep" => "/usr/bin/grep",
            "stat" => "/usr/bin/stat",
            "find" => "/usr/bin/find",
            "mdfind" => "/usr/bin/mdfind",
            "trash" => "/usr/bin/trash",
            "df" => "/bin/df",
            "sysctl" => "/usr/sbin/sysctl",
            "launchctl" => "/bin/launchctl",
            "nproc" => "",
            _ => return Err(refusal(at, name, "not in the reviewed native command set")),
        };
        if cmd.contains('/') && cmd != canonical {
            return Err(refusal(at, name, "not the pinned macOS binary"));
        }
        let err = || refusal(at, name, "arguments have no verified native translation");
        let step = match name {
            "trash" | "rm" => {
                let file = match a.as_slice() {
                    [f] if !f.starts_with('-') => *f,
                    ["--", f] => *f,
                    _ => return Err(err()),
                };
                let root = self.trash_root.as_ref().ok_or_else(err)?;
                let (request, canonical, identity) =
                    trash_target(root, Path::new(file)).map_err(|s| at.bad(s))?;
                Step::Trash {
                    root: root.clone(),
                    request,
                    canonical,
                    identity,
                }
            }
            "df" => {
                // Reviewed forms only; diverse GNU df output/filter options are not identical to BSD df.
                let mut seen = false;
                if !a.iter().all(|s| {
                    if !s.starts_with('-') && !s.is_empty() {
                        seen = true;
                        true
                    } else {
                        !seen && matches!(*s, "-h" | "-H" | "-k" | "-m" | "-g" | "--human-readable")
                    }
                }) {
                    return Err(err());
                }
                Step::Capacity(args.to_vec())
            }
            "find" => {
                if a.first().is_none_or(|s| s.starts_with('-') || s.is_empty()) {
                    return Err(err());
                }
                let mut v = vec![a[0].to_owned()];
                let mut i = 1;
                let mut printed = false;
                while i < a.len() {
                    if printed {
                        return Err(err());
                    }
                    match a[i] {
                        "-name" | "-iname" if i + 1 < a.len() => {
                            v.push(a[i].into());
                            v.push(a[i + 1].into());
                            i += 2;
                        }
                        "-type" if a.get(i + 1).is_some_and(|s| matches!(*s, "f" | "d" | "l")) => {
                            v.push(a[i].into());
                            v.push(a[i + 1].into());
                            i += 2;
                        }
                        "-print" | "-print0" => {
                            v.push(a[i].into());
                            i += 1;
                            printed = true;
                        }
                        "-printf"
                            if a.get(i + 1) == Some(&"%p\\n") || a.get(i + 1) == Some(&"%p\\0") =>
                        {
                            v.push(
                                if a[i + 1] == "%p\\n" {
                                    "-print"
                                } else {
                                    "-print0"
                                }
                                .into(),
                            );
                            i += 2;
                            printed = true;
                        }
                        _ => return Err(err()),
                    }
                }
                Step::Tool(canonical, v)
            }
            "nproc"
                if a.is_empty()
                    && ["OMP_NUM_THREADS", "OMP_THREAD_LIMIT"]
                        .iter()
                        .all(|k| std::env::var_os(k).is_none()) =>
            {
                Step::Tool("/usr/sbin/sysctl", vec!["-n".into(), "hw.activecpu".into()])
            }
            "nproc" if a == ["--all"] => {
                Step::Tool("/usr/sbin/sysctl", vec!["-n".into(), "hw.ncpu".into()])
            }
            "mdfind" if matches!(a.as_slice(), ["-onlyin",dir,"-name",n] if !dir.starts_with('-') && Path::new(dir).is_dir() && !n.is_empty() && !n.starts_with('-')) => {
                Step::Tool(canonical, args.to_vec())
            }
            "stat" => {
                let v = if matches!(a.first(), Some(&"-c") | Some(&"--format")) {
                    if a.len() < 3
                        || !matches!(a[1], "%s" | "%n" | "%s %n" | "%n %s")
                        || a[2..].iter().any(|x| x.starts_with('-'))
                    {
                        return Err(err());
                    }
                    let mut v = vec!["-f".into(), a[1].replace("%s", "%z").replace("%n", "%N")];
                    v.extend_from_slice(&args[2..]);
                    v
                } else if (a.len() >= 3
                    && a[0] == "-f"
                    && a[2..].iter().all(|x| !x.starts_with('-')))
                    || (!a.is_empty() && a.iter().all(|x| !x.starts_with('-')))
                {
                    args.to_vec()
                } else {
                    return Err(err());
                };
                Step::Tool(canonical, v)
            }
            "uname"
                if matches!(
                    a.as_slice(),
                    ["--kernel-name"
                        | "--machine"
                        | "--kernel-release"
                        | "--kernel-version"
                        | "--nodename"]
                ) =>
            {
                let f = match a[0] {
                    "--kernel-name" => "-s",
                    "--machine" => "-m",
                    "--kernel-release" => "-r",
                    "--kernel-version" => "-v",
                    _ => "-n",
                };
                Step::Tool(canonical, vec![f.into()])
            }
            "ls" if a.first().is_some_and(|s| {
                matches!(*s, "--all" | "--almost-all" | "--directory" | "--reverse")
            }) && a[1..].iter().all(|s| !s.starts_with('-')) =>
            {
                let f = match a[0] {
                    "--all" => "-a",
                    "--almost-all" => "-A",
                    "--directory" => "-d",
                    _ => "-r",
                };
                let mut v = vec![f.into()];
                v.extend_from_slice(&args[1..]);
                Step::Tool(canonical, v)
            }
            "head"
                if a.first()
                    .and_then(|s| s.strip_prefix("--lines="))
                    .is_some_and(|n| {
                        !n.is_empty() && n.len() <= 9 && n.bytes().all(|x| x.is_ascii_digit())
                    })
                    && a[1..].iter().all(|s| !s.starts_with('-')) =>
            {
                let mut v = vec!["-n".into(), a[0]["--lines=".len()..].into()];
                v.extend_from_slice(&args[1..]);
                Step::Tool(canonical, v)
            }
            "grep" if matches!(a.as_slice(),["--fixed-strings",pat,rest @ ..] if !pat.starts_with('-') && rest.iter().all(|s|!s.starts_with('-'))) =>
            {
                let mut v = vec!["-F".into()];
                v.extend_from_slice(&args[1..]);
                Step::Tool(canonical, v)
            }
            "wc" if a.first() == Some(&"--lines") && a[1..].iter().all(|x| !x.starts_with('-')) => {
                let mut v = args.to_vec();
                v[0] = "-l".into();
                Step::Tool(canonical, v)
            }
            "pwd" | "true" | "false" if a.is_empty() => Step::Tool(canonical, vec![]),
            "launchctl" if a == ["list"] => Step::Tool(canonical, args.to_vec()),
            "sysctl" if a == ["-n", "hw.ncpu"] => Step::Tool(canonical, args.to_vec()),
            "sw_vers"
                if a.is_empty()
                    || matches!(
                        a.as_slice(),
                        ["-productName" | "-productVersion" | "-buildVersion"]
                    ) =>
            {
                Step::Tool(canonical, args.to_vec())
            }
            "uname" if a.iter().all(|s| flag(s, "amnprsv")) => Step::Tool(canonical, args.to_vec()),
            "echo"
                if a.first().is_none_or(|s| !s.starts_with('-'))
                    && !a.iter().any(|s| s.contains('\\')) =>
            {
                Step::Tool(canonical, args.to_vec())
            }
            "printf" if a.first().is_some_and(|s| !s.starts_with('-')) => {
                Step::Tool(canonical, args.to_vec())
            }
            "cat" if a.iter().all(|s| !s.starts_with('-') || *s == "-") => {
                Step::Tool(canonical, args.to_vec())
            }
            "wc" | "ls"
                if a.iter().all(|s| {
                    !s.starts_with('-') || flag(s, if name == "ls" { "AadFhlSt1" } else { "clmw" })
                }) =>
            {
                Step::Tool(canonical, args.to_vec())
            }
            "head"
                if a.iter().all(|s| !s.starts_with('-'))
                    || matches!(a.as_slice(),["-n",n,rest @ ..] if !n.is_empty() && n.bytes().all(|x|x.is_ascii_digit()) && rest.iter().all(|s|!s.starts_with('-'))) =>
            {
                Step::Tool(canonical, args.to_vec())
            }
            "grep"
                if {
                    let pos = a.iter().position(|s| !s.starts_with('-'));
                    pos.is_some_and(|i| {
                        a[..i].iter().all(|s| flag(s, "Finvx"))
                            && a[i + 1..].iter().all(|s| !s.starts_with('-'))
                    })
                } =>
            {
                Step::Tool(canonical, args.to_vec())
            }
            _ => return Err(err()),
        };
        if !matches!(step, Step::Capacity(_)) && !Path::new(step.display()).is_file() {
            return Err(refusal(at, name, "native tool is unavailable on this Mac"));
        }
        Ok(vec![vec![step]])
    }
}
fn flag(s: &str, alphabet: &str) -> bool {
    s.strip_prefix('-')
        .is_some_and(|x| !x.is_empty() && x.chars().all(|c| alphabet.contains(c)))
}

fn trash_root(s: &str) -> Res<PathBuf> {
    let root = fs::canonicalize(s).map_err(|_| Site::direct().bad("Trash root does not exist."))?;
    let cwd = std::env::current_dir()
        .and_then(fs::canonicalize)
        .map_err(|_| Site::direct().bad("Cannot resolve working directory."))?;
    // A scope is a specific workspace inside the user's home or the system
    // temp directory, never an arbitrary system path just because it is cwd.
    let home = std::env::var_os("HOME").and_then(|h| fs::canonicalize(h).ok());
    let tmp = fs::canonicalize(std::env::temp_dir()).ok();
    let user_workspace = home
        .as_ref()
        .is_some_and(|h| root.starts_with(h) && !root.starts_with(h.join("Library")));
    let scratch = tmp
        .as_ref()
        .is_some_and(|t| root != *t && root.starts_with(t))
        || root.starts_with("/private/tmp") && root != Path::new("/private/tmp");
    if !(user_workspace || scratch)
        || !root.is_dir()
        || !root.starts_with(&cwd)
        || root.components().count() < 4
        || reserved(&root)
        || std::env::var_os("HOME")
            .and_then(|h| fs::canonicalize(h).ok())
            .as_ref()
            .is_some_and(|h| h.starts_with(&root))
    {
        return Err(Site::direct().bad("Trash root must be a specific non-protected workspace directory at or under the working directory, not the home or a volume root."));
    }
    Ok(root)
}
fn reserved(p: &Path) -> bool {
    p.components().any(|c| {
        c.as_os_str().to_str().is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                ".git"
                    | ".trash"
                    | ".trashes"
                    | ".ssh"
                    | ".gnupg"
                    | ".icloud"
                    | "mobile documents"
                    | "cloudstorage"
            )
        })
    })
}
fn trash_target(root: &Path, input: &Path) -> Result<(PathBuf, PathBuf, (u64, u64)), &'static str> {
    if input.as_os_str().is_empty() || input.components().any(|x| x == Component::ParentDir) {
        return Err("Ambiguous Trash target.");
    }
    let p = if input.is_absolute() {
        input.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|_| "Cannot resolve working directory.")?
            .join(input)
    };
    let meta =
        fs::symlink_metadata(&p).map_err(|_| "Trash target does not exist or is unreadable.")?;
    let actual = fs::canonicalize(&p).map_err(|_| "Cannot resolve Trash target.")?;
    if !meta.is_file()
        || actual.parent() != Some(root)
        || reserved(&actual)
        || sys::is_dataless(&actual.to_string_lossy())
    {
        return Err("Only an existing local regular file directly inside the selected Trash root is eligible.");
    }
    Ok((p, actual, (meta.dev(), meta.ino())))
}

fn options(args: &[String]) -> Res<(Builder, &[String])> {
    if !cfg!(target_os = "macos") {
        return Err("BashMac strict execution is available only on macOS.".into());
    }
    let mut argv = args;
    let mut root = None;
    if argv.first().is_some_and(|s| s == "--trash-root") {
        if argv.len() < 4 || argv[2] != "--" {
            return Err(Site::direct().bad("Expected --trash-root DIR -- COMMAND."));
        }
        root = Some(trash_root(&argv[1])?);
        argv = &argv[3..];
    } else if argv.first().is_some_and(|s| s == "--") {
        argv = &argv[1..];
    }
    Ok((Builder::new(root), argv))
}
pub fn check_text(s: &str) -> (bool, String) {
    if !cfg!(target_os = "macos") {
        return (false, "BashMac strict execution requires macOS.".into());
    }
    // A preflight may read local script source, but must not hydrate cloud placeholders.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                if !sys::thread_materialize_off() {
                    return (
                        false,
                        Site::direct().bad("Cannot disable cloud-file hydration for preflight."),
                    );
                }
                match Builder::new(None).text(s, "command", 0) {
                    Ok(plan) => (true, summary(&plan)),
                    Err(e) => (false, e),
                }
            })
            .join()
            .unwrap_or_else(|_| (false, Site::direct().bad("Cannot complete preflight.")))
    })
}
fn summary(plan: &Plan) -> String {
    let rows = plan
        .iter()
        .map(|p| p.iter().map(Step::display).collect::<Vec<_>>().join(" | "))
        .collect::<Vec<_>>();
    format!(
        "Verified for bashmac run ({} statement(s)). {}",
        rows.len(),
        rows.join("; ")
    )
}
fn prepare_step(step: &Step) -> Res<Command> {
    let mut cmd = match step {
        Step::Tool(tool, args) => {
            let mut c = Command::new(tool);
            c.args(args);
            c
        }
        Step::Capacity(args) => {
            let value = capacity_table(args)?;
            let mut c = Command::new("/usr/bin/printf");
            c.arg("%s").arg(value);
            c
        }
        Step::Trash {
            root,
            request,
            canonical,
            identity,
        } => {
            let (_, p, now) = trash_target(root, request).map_err(str::to_owned)?;
            if &p != canonical || &now != identity {
                return Err("Trash target changed since preflight; not moved.".into());
            }
            let mut c = Command::new("/usr/bin/trash");
            c.arg(p);
            c
        }
    };
    cmd.env_clear().env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    for var in ["HOME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TZ"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    Ok(cmd)
}
fn pipeline(pipe: &Pipe) -> Res<i32> {
    let mut cmds = pipe.iter().map(prepare_step).collect::<Res<Vec<_>>>()?;
    let mut kids: Vec<Child> = vec![];
    let mut prev = None;
    for (i, c) in cmds.iter_mut().enumerate() {
        if let Some(stdout) = prev.take() {
            c.stdin(Stdio::from(stdout));
        }
        if i + 1 < pipe.len() {
            c.stdout(Stdio::piped());
        }
        match c.spawn() {
            Ok(mut child) => {
                prev = child.stdout.take();
                kids.push(child);
            }
            Err(_) => {
                for p in &mut kids {
                    let _ = p.kill();
                    let _ = p.wait();
                }
                return Err("Cannot start verified macOS tool.".into());
            }
        }
    }
    let mut status = 0;
    for k in &mut kids {
        let s = k
            .wait()
            .map_err(|_| "Cannot wait for verified macOS tool.")?;
        use std::os::unix::process::ExitStatusExt;
        status = s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0));
    }
    Ok(status)
}
pub fn cli(args: &[String], execute: bool) -> i32 {
    let result = (|| -> Res<i32> {
        if !sys::materialize_off() {
            return Err(Site::direct().bad("Cannot disable cloud-file hydration; nothing started."));
        }
        let (mut b, argv) = options(args)?;
        let plan = b.argv(argv, &Site::direct(), 0)?;
        if !execute {
            println!("{}", summary(&plan));
            return Ok(0);
        }
        let mut status = 0;
        for pipe in &plan {
            status = pipeline(pipe)?;
        }
        Ok(status)
    })();
    result.unwrap_or_else(|e| {
        eprintln!("{e}");
        BLOCKED
    })
}

/// Return the labeled replacement for common disk space requests. This is
/// intentionally not a POSIX df wire format. Never substitute raw free blocks.
fn capacity_table(args: &[String]) -> Res<String> {
    let mut unit = "512";
    let mut paths = vec![];
    for x in args {
        if x.starts_with('-') {
            unit = match x.as_str() {
                "-h" | "--human-readable" => "h",
                "-H" => "H",
                "-m" => "m",
                "-k" => "k",
                "-g" => "g",
                _ => return Err("Unsupported native capacity option.".into()),
            };
        } else {
            paths.push(x.clone());
        }
    }
    if paths.is_empty() {
        paths.push(std::env::var("HOME").unwrap_or_else(|_| "/".into()));
    }
    let describe = |bytes: u64| -> String {
        if matches!(unit, "h" | "H") {
            let base = if unit == "h" { 1024f64 } else { 1000f64 };
            let labels = if unit == "h" {
                ["B", "KiB", "MiB", "GiB", "TiB", "PiB"]
            } else {
                ["B", "kB", "MB", "GB", "TB", "PB"]
            };
            let mut value = bytes as f64;
            let mut i = 0;
            while value >= base && i + 1 < labels.len() {
                value /= base;
                i += 1;
            }
            format!("{value:.1} {}", labels[i])
        } else {
            let size = match unit {
                "k" => 1024,
                "m" => 1024 * 1024,
                "g" => 1024 * 1024 * 1024,
                _ => 512,
            };
            bytes.div_ceil(size).to_string()
        }
    };
    let mut text = String::from("Path\tSize\tUsed\tAvail (including purgeable)\tUse%\n");
    for path in paths {
        let (avail,total)=if Path::new(&path).exists(){sys::volume_space(&path)}else{None}
            .ok_or("macOS did not report capacity including purgeable for this path; value unknown, not zero.")?;
        let used = total.saturating_sub(avail);
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{:.0}%\n",
            label(&path),
            describe(total),
            describe(used),
            describe(avail),
            (used as f64 * 100.0) / (total as f64)
        ));
    }
    Ok(text)
}

pub const HELP: &str = "BashMac: native macOS command and static script runner.\n\
  bashmac status                              (is the protection on)\n\
  bashmac start                               (add BashMac.app to Login Items)\n\
  bashmac pilot --help                       (staged automatic launch profiles)\n\
  bashmac run [--trash-root DIR] -- COMMAND [ARG...]\n\
  bashmac verify [--trash-root DIR] -- COMMAND [ARG...]\n\
  bashmac run -- /bin/sh SCRIPT\n\
  bashmac search --in DIRECTORY --name TEXT   (Spotlight index only)\n\
  bashmac space [PATH]                        (available including purgeable)\n\
A denied command is not run (status 126). Existing shells are not modified. See README.md for scope.";
pub fn command(args: &[String]) -> i32 {
    match args.split_first() {
        None => {
            println!("{HELP}");
            0
        }
        Some((s, _)) if matches!(s.as_str(), "-h" | "--help" | "help") => {
            println!("{HELP}");
            0
        }
        Some((s, _)) if matches!(s.as_str(), "-V" | "--version" | "version") => {
            println!("BashMac {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some((s, [])) if matches!(s.as_str(), "agent" | "start" | "status") => app::entry(s),
        Some((s, [what])) if s == "santa-guard" => santa::guard(what == "remove"),
        Some((s, rest)) if s == "pilot" => pilot::entry(rest),
        Some((s, rest)) if s == "run" || s == "verify" || s == "check" => cli(rest, s == "run"),
        Some((s, rest)) if s == "search" => {
            let a: Vec<&str> = rest.iter().map(String::as_str).collect();
            if matches!(a.as_slice(), ["--in", _, "--text", _]) {
                let mut passed = vec!["search".into()];
                passed.extend_from_slice(rest);
                return pilot::entry(&passed);
            }
            if let ["--in", dir, "--name", term] = a.as_slice() {
                eprintln!("Existing Spotlight index only. It may be incomplete; an empty result does not trigger a recursive scan.");
                cli(
                    &[
                        "mdfind".into(),
                        "-onlyin".into(),
                        dir.to_string(),
                        "-name".into(),
                        term.to_string(),
                    ],
                    true,
                )
            } else {
                eprintln!("Expected: bashmac search --in DIRECTORY --name TEXT");
                2
            }
        }
        Some((s, rest)) if s == "space" && rest.len() <= 1 => {
            let path = rest
                .first()
                .cloned()
                .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| "/".into()));
            if let Some((bytes, _)) = Path::new(&path)
                .exists()
                .then(|| sys::volume_space(&path))
                .flatten()
            {
                println!("Available including purgeable (macOS important-use capacity): {:.1} GB ({bytes} bytes)",bytes as f64/1e9);
                0
            } else {
                eprintln!("macOS did not report available capacity including purgeable; value unknown, not zero.");
                1
            }
        }
        _ => {
            eprintln!("{HELP}");
            2
        }
    }
}
