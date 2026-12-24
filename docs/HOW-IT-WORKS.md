# How BashMac.app works

## One app, one program, one switch

`/Applications/BashMac.app` holds one universal Rust program,
`Contents/MacOS/BashMac`. It is the window, the background item, the command
`bashmac` and every checked command: `Resources/bin` has only links to it, because a
shell finds commands by file name. zsh and bash read settings only from text files,
so there are two: `Resources/shell.zsh` and `Resources/shell.bash`.

The background item is registered with Apple's SMAppService and stands in Login
Items under the name BashMac. **The protection is on exactly while it runs:**

| Moment | What happens |
| --- | --- |
| Install, login, switch goes on | The item starts. It writes `~/Library/Application Support/BashMac/on`, puts one line first in `~/.zshenv`, checks that a new shell opens, and sets `PATH`, `BASH_ENV` and `BASHMAC_ON` for apps opened later. If the shell does not open, everything goes back. |
| Switch goes off, logout | macOS stops the item; it takes all of that out again. |
| Update | The old item ends and takes everything out; the new one starts, within seconds. The item names `/bin/sh`, which hands over to BashMac with `exec`: macOS 27 ties an item to the exact program it names and would refuse a new BashMac and report a crash. |
| App moved to the Trash | The item sees within seconds that its app is gone, takes all of that out and ends. |
| Crash, power loss | The line may stay. It does nothing when the app is missing. |

Everything else in `~/.zshenv` stays byte for byte. Programs opened while BashMac was
on keep running after it is switched off or deleted; they are fully ordinary after
they are opened again. iCloud's own service runs only in the login session, so
nothing is unprotected after a logout.

## What is covered

- zsh: every terminal window, SSH login and `zsh -c`, whatever agent opened it, starts
  under `bashmac-agent`. File transfers (sftp, scp) pass untouched. The guard is tried
  first for at most 3 seconds; if it is damaged or hangs, the ordinary shell opens.
- bash: the same for `bash -c`, through `BASH_ENV`. bash hides its own options and
  arguments while it reads that file, so they come from the system
  (`bashmac pilot argv PID`).
- Full paths such as `/usr/bin/brctl` go to the guard through shell functions.
- Script files, and windows of apps that bring their own zsh startup folder (VS Code),
  get only the commands that lock iCloud: `brctl`, `fileproviderctl`, `sqlite3`.

SSH keys, the SSH server and the login shell are not changed.

Effect to know about: a guarded program cannot make macOS download a cloud-only file
by reading it. It gets an error; `brctl download FILE` fetches the file. `rm` and
`trash` do move cloud-only files and folders to the Trash, without a download.

## Santa: all other programs

A program can start `/usr/bin/brctl` from its own code, without a shell. Santa, a
system extension by North Pole Security, sees every start of a program and refuses
these. It is the original, unchanged package from its official installer (Santa 2026.11,
downloaded from the official GitHub release into `tmp/` when missing and checked by
SHA-256 at every build); nothing of it is ours. Ours are three rules (`assets/santa-icloud-rules.json`) and a small root helper
(`src/santa.rs`), a copy of the same program at
`/Library/PrivilegedHelperTools/BashMac-Santa`. Changing rules needs root, and the
app in Applications is owned by the user, so root must not run it from there.

| Moment | What the helper does |
| --- | --- |
| Installation | macOS wants two switches for Santa: Endpoint Security Extensions and Full Disk Access. The window opens both lists, one after the other, and sees by itself when a switch is on. Until then only the shells are guarded. |
| BashMac on | Puts the three rules in, then checks them. |
| BashMac off, logout, or the helper's own switch (`BashMac-Santa` in Login Items) off | Takes the three rules out. Santa stays and stops nothing. |
| App moved to the Trash | Rules out within seconds. After 20 seconds Santa is removed with the steps of its own uninstall script, if BashMac had brought it; macOS asks for the password. Without the password Santa stays, without rules. Then the helper removes itself. |

**A mistake in a rule cannot close the Mac:**

- The rules may name only `brctl`, `fileproviderctl` and `sqlite3`, and refuse only some
  of their arguments. A test in the build stops any other rule.
- The rules go in only while Santa is in Monitor mode: everything without a rule runs.
- After adding the rules the helper starts zsh, bash, sh, ssh, sshd, sudo and open. If one
  of them is stopped, or an ordinary `brctl` or `sqlite3`, it takes the rules out at once
  and leaves them out until it starts again.
- Santa itself never blocks the programs macOS needs to run.
- By hand: `sudo santactl rule --clean`.

Santa writes its log to `/var/db/santa/santa.log` and rotates it. It shows no window for
our refusals; the refused program gets the reason in its terminal.

## Not covered

- Translation for a program that starts Linux spellings from its own code. The
  iCloud-locking commands are covered there by Santa.
- Another copy of sqlite3, for example from Homebrew or inside Python, on the live iCloud
  database, outside a guarded shell.
- `bash -lc` and `zsh -lc` nested in a guarded process, when another program such as
  `xargs` starts the command.
- Root, `sudo` and launchd system jobs: only Santa covers them.

## If a shell ever misbehaves

`BASHMAC_OFF=1` in the environment skips BashMac for one shell. sftp bypasses
`~/.zshenv`, so the line can always be taken out from another computer.

## Build and check

- `sh scripts/build.sh [OUT_DIR]`: the app and the PKG; the PKG is copied to `OUT_DIR` (default: the project root), the build itself stays in `tmp/`.
- `python3 tests/guard-routes-check.py [BashMac.app]`: new agents, scripts, options,
  switch off and on, delete, damaged copy; a synthetic home, in a sandbox in which
  macOS refuses to start the real `brctl`. 37 checks.
- `python3 tests/ssh-guard-loopback.py [BashMac.app]`: a private SSH server on 127.0.0.1
  with throwaway keys; damaged, hanging, missing and switched-off BashMac. 27 checks.

Neither touches Login Items, the live SSH service or the real home folder.

`scripts/pkg-check.sh` checks a finished PKG on a clean test Mac.
A guarded command takes about 25 ms longer. The app has an ad-hoc signature
with a fixed requirement (`identifier "io.bashmac.app"`).
