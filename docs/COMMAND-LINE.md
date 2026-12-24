# Command line `bashmac`

The same program as the app: `/Applications/BashMac.app/Contents/MacOS/BashMac`.
It turns **verified** Linux/GNU spellings into macOS operations. If it cannot
determine an equivalent, it refuses before running anything. A request to execute a
local shell script is preflighted in full, not line by line after side effects have
happened.

## Build and try it without installing

On macOS with an installed Rust toolchain (tested with Rust 1.100.1 and Apple command-line tools):

```sh
cargo build --locked --offline --release
tmp/target/release/bashmac --version
tmp/target/release/bashmac run -- uname --kernel-name
tmp/target/release/bashmac verify -- /bin/sh ./tests/examples/inventory.sh
tmp/target/release/bashmac run -- /bin/sh ./tests/examples/inventory.sh
```

The result is one native executable, `tmp/target/release/bashmac`. Cargo has **zero external crate dependencies**; no server, other application, daemon, network account, administrator privilege, shell plug-in or system extension is required. If Cargo has a custom target directory, use the binary there instead. The first example prints `Darwin`.

You can keep running the program by absolute path, or copy the executable to a new name in your own tools folder (for example `~/bin/bashmac-VERSION`). Do not replace a pre-existing executable. Point one agent's **command launcher** at `/absolute/path/to/bashmac run --` with real argv rather than a shell-expanded command string. First use `verify` to preview a representative job. No system-wide install or alias change is needed. For rollback, restore that agent's previous launcher; move the optional copied binary to Trash. Ordinary Terminal windows are unchanged throughout.

## CLI

| Command | Contract |
| --- | --- |
| `bashmac run -- COMMAND [ARGS...]` | Plan the full job and run reviewed native executables by pinned absolute paths, not through the caller's PATH. |
| `bashmac verify -- COMMAND [ARGS...]` | Use the same planner, print native stage names, run no planned stage. `check` is an alias. |
| `bashmac run -- sh FILE` or `bashmac run -- ./job.sh` | Read a small local file, build a plan for all statements and nested literal scripts, then run it. A direct script needs a supported shebang. |
| `bashmac run -- /bin/sh -c '...'` | Accept the reviewed static shell subset. Single quotes preserve literal data; source text is never executed by a shell. |
| `bashmac search --in DIR --name TEXT` | Search the Spotlight index **in that directory** with native `mdfind`. This is not an exhaustive filesystem walk. |
| `bashmac space [PATH]` | Show numeric available bytes and decimal GB from macOS's **capacity for important usage** (includes reclaimable space). Defaults to the home volume. If unavailable, say "unknown" and exit nonzero; never substitute raw free blocks. |
| `bashmac verify --trash-root DIR -- rm FILE` | Validate a possible native Trash move. Substitute `run` only when the actual move is intended. |

## Examples of verified behavior

| Request | macOS behavior |
| --- | --- |
| `stat -c %s FILE` | `/usr/bin/stat -f %z FILE`; `%n` becomes `%N`. Limited exact formats only. |
| `find . -type f -name '*.md'` | Apple's BSD `/usr/bin/find` walks the named tree, including unindexed files. Trailing GNU `-printf '%p\n'` / `'%p\0'` maps to `-print` / `-print0`. |
| `wc --lines FILE`, `head --lines=2 FILE` | Native `wc -l` and `head -n 2`. |
| `grep --fixed-strings TEXT FILE` | Native `grep -F` with separate arguments. |
| `uname --kernel-name`, `ls --directory DIR` | Native `uname -s`, `ls -d`. |
| `nproc`, `nproc --all` | macOS active/logical CPU count via `sysctl`; ambiguous thread-limit overrides are refused. |
| `df -h PATH` | A labeled macOS capacity table including purgeable space. This is **not** the POSIX `df` output format. |
| `systemctl status xyz`, `apt ...`, unknown flags | Status **126**; reason and a native alternative if known. No unrelated operation is substituted. |

Other reviewed basic forms include `pwd`, `ls`, `cat`, `printf`, `echo`, `sw_vers`, `true`, `false` and read-only `launchctl list`. A supported command name does not mean all flags or modes are supported. Unknown commands are not executed to discover what they do.

## Scripts, side effects and Trash

Scripts support literal argv, quotes, comments, newlines, `;`, pipelines and nested static `sh`, `bash` or `zsh` script invocations. They are interpreted as this **restricted literal subset**, not by launching a general shell. Variables/command substitutions, glob expansion, redirections, loops, functions, conditional operators, multiline quoted literals and unsupported interpreters are rejected before the first stage starts. Quote literal patterns such as `'*.md'`. Limits: 256 KiB total reviewed source, 256 command stages, 32 stages per pipeline and bounded nesting. Cloud-only, binary, non-UTF-8 and symlinked scripts are refused. No preflight token cache: `run` inspects the actual current file again.

For example, if a script begins with a valid Trash operation but later contains `systemctl`, **neither command runs**. Runtime failures after a valid plan are not transactions; already-completed calls are not undone. Pipelines return their last stage's exit status, as in plain POSIX sh.

A Trash move is restricted to **one existing, local, non-symlink regular file directly below an explicitly named workspace root** at or below the current directory, inside a user workspace or a temporary test directory. Home/volume roots, protected locations, hidden service directories and cloud storage roots are not suitable targets. Previously checked file identity is rechecked before invoking Apple's `/usr/bin/trash`. No directory recursion, force mode, emptying Trash, permanent fallback, or raw `rm`. A filesystem with no native Trash support is not silently downgraded. Restore normal files using Finder's Trash.

**Scope:** this is an opt-in command launcher and translation policy, **not** a macOS-wide interception service, security sandbox or full shell interpreter. Apps launching arbitrary processes independently are outside its coverage. Only a tested equivalent is better than an honest refusal.
