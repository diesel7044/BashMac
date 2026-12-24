# BashMac

BashMac is a macOS app that checks commands before they run in Terminal, SSH
sessions, scripts and agent-launched shells. It translates common Linux command
spellings into their macOS forms, refuses commands that can delete or damage
protected paths, and stops commands that lock iCloud's live database. Refusals
print a safer alternative. When BashMac is off, missing or damaged, shells and
SSH open as usual.

It is for people and automated agents who work in a shell on a Mac, use
Linux-style commands or work near iCloud Drive, and want to avoid permanently
deleting files or stalling iCloud sync. It is a command guard, not a sandbox or
a system-wide security policy: see [How it works](docs/HOW-IT-WORKS.md) and
[Known limits](docs/HOW-IT-WORKS.md#not-covered) for the exact coverage.

Commands guarded in covered shells and SSH sessions include:
- `rm` and `trash` move files to the Trash, including cloud-only items without
  downloading them; protected paths and unsafe flags are refused.
- `brctl status`, `dump`, `diagnose`, `monitor`; `fileproviderctl dump`,
  `diagnose`, `check`, `repair`; and `sqlite3` on the live CloudDocs or
  FileProvider databases are refused in every program. These calls queue on a
  single serial database service and can stop iCloud downloads.
- Linux flags such as `uname --kernel-name`, `wc --lines` and `stat -c %s` are
  translated to macOS equivalents.
- Reading a cloud-only (`dataless`) file in a guarded shell is refused, because
  it would trigger an on-demand download. Use `ls -lO FILE` to check and
  `brctl download FILE` to fetch it. See the
  [iCloud guard](docs/ICLOUD-GUARD.md).

## Requirements

- macOS 14.0 or later, on Intel or Apple silicon (one universal app). macOS 26
  and 27 are supported.
- Administrator authorization to run the installer package.
- Approval of Santa's Endpoint Security system extension and Full Disk Access
  in System Settings, if you want protection outside guarded shells.
- For building from source: Xcode command line tools, rustup with the
  `aarch64-apple-darwin` and `x86_64-apple-darwin` targets, and network access
  to fetch the official Santa 2026.11 package.

## What it changes on the Mac

- **Application:** `/Applications/BashMac.app`, holding one universal Rust
  executable, `Contents/Resources/shell.zsh`, `shell.bash`, `AppIcon.icns`,
  `bin/` and `icloud/` symlink folders, and
  `Contents/Library/LaunchAgents/io.bashmac.app.background.plist`. The
  `bashmac` command in `bin/` links to the same executable.
- **Login Item:** `io.bashmac.app.background`, registered with SMAppService and
  listed under System Settings > General > Login Items & Extensions. This one
  switch turns the protection on and off.
- **Shell start files:** while on, the background item prepends one line to
  `~/.zshenv` and leaves the rest of the file byte for byte unchanged. It puts
  the app's `Resources/icloud` folder first in the `launchctl` PATH, sets
  `BASH_ENV` to `Resources/shell.bash`, and sets `BASHMAC_ON` to the path of the
  marker `~/Library/Application Support/BashMac/on`. All of that is removed
  when the protection is off.
- **SSH:** no changes to `sshd_config`, ForceCommand, SSH keys, or the login
  shell. Incoming SSH sessions are covered through `~/.zshenv` for zsh and
  `BASH_ENV` for bash; file transfers such as sftp and scp pass untouched.
- **Santa and its system extension:** the installer also brings the
  unmodified upstream Santa 2026.11 package from North Pole Security. Santa
  installs an Endpoint Security system extension and needs Full Disk Access.
  BashMac adds three CEL signing-id rules (in
  [assets/santa-icloud-rules.json](assets/santa-icloud-rules.json)) for
  `brctl`, `fileproviderctl` and `sqlite3` so programs that never open a
  guarded shell cannot lock iCloud. Rules are installed only while Santa is in
  Monitor mode and are withdrawn automatically if they would block ordinary
  shells, ssh, sudo or open.
- **Root helper:** `/Library/PrivilegedHelperTools/BashMac-Santa`, launched by
  `/Library/LaunchDaemons/io.bashmac.santa.plist`. It is a root-owned copy of
  the same program whose only job is to add and remove those Santa rules; the
  app in Applications does not run as root.

## Install

Download the current `BashMac-<version>.pkg` from the **Releases** page of this
project's GitHub repository, and open that downloaded package. Do not install
from a package in a source checkout.

1. Run the PKG and authorize with an administrator password. BashMac is
   installed in `/Applications`, registers its Login Item and switches on.
   If Gatekeeper blocks the unsigned package, use System Settings >
   Privacy & Security > Open Anyway.
2. The BashMac window guides you through the two macOS switches Santa needs:
   Endpoint Security Extensions and Full Disk Access. Until they are allowed,
   only guarded shells and SSH sessions are protected.
3. To update, download and run the newer PKG from Releases. The protection
   comes back by itself within seconds.

## Switch off

Open System Settings > General > Login Items & Extensions and switch BashMac
off. The background item removes the `~/.zshenv` line, the environment settings
and the marker, and the root helper removes all three Santa rules. Santa itself
stays installed but stops nothing. The same switch turns BashMac back on.

For a single shell, `BASHMAC_OFF=1` skips BashMac without changing anything
else.

## Remove

Move `/Applications/BashMac.app` to the Trash. Within seconds the background
item removes the `~/.zshenv` line, environment settings and marker. The root
helper removes the Santa rules, then removes the helper binary, its launch
daemon plist and both BashMac package receipts. If BashMac installed Santa, the
helper also uninstalls Santa using Santa's own uninstall steps; macOS asks for
a password to unload the system extension.

## What is left behind

- If the password to unload Santa's system extension is declined, or if Santa
  was already installed before BashMac, Santa stays on the Mac without any
  BashMac rules and does not block anything.
- BashMac never changes `sshd_config`, SSH keys or the login shell, and never
  empties the Trash. Files already moved to the Trash stay there.
- No Login Item, launch agent, launch daemon, shell hook, environment variable
  or Santa rule belonging to BashMac remains after a complete removal.

## Build from source

```sh
sh scripts/build.sh [OUT_DIR]
cargo test --locked --offline
```

`scripts/build.sh` builds the universal app and the installer PKG and copies
`BashMac-<version>.pkg` to `OUT_DIR` (default: the repository root); all build
output stays in `tmp/`. The script does not install anything. It requires Xcode
command line tools and rustup with `aarch64-apple-darwin` and
`x86_64-apple-darwin`.

The build downloads the unmodified upstream Santa 2026.11 package from Santa's
official GitHub release into `tmp/` if it is missing, and checks its SHA-256
(see `scripts/build.sh`). The Rust program has no external crate dependencies,
so `cargo test --locked --offline` runs offline; further verification steps are
in [Verification](docs/TESTING.md).

## Licence

BashMac is MIT licensed; see [LICENSE](LICENSE). Santa 2026.11 is third-party
software by North Pole Security under the Apache-2.0 licence; its original
licence is in [licenses/Santa-LICENSE.txt](licenses/Santa-LICENSE.txt), and
Santa's third-party notices are in
[licenses/Santa-THIRD-PARTY-NOTICES.txt](licenses/Santa-THIRD-PARTY-NOTICES.txt).

BashMac is not affiliated with Apple or North Pole Security.

## In this folder

- `src/`: the Rust program and the `shell.zsh` and `shell.bash` startup files.
- `assets/`: icon, app and installer plists and texts, and Santa rules.
- `scripts/`: build and installer scripts and checks.
- `tests/`: Rust tests and live checks.
- `docs/`: how it works, iCloud guard, command line, SSH, automation and testing.
- `.cargo/`: Cargo build directory configuration.

Further reading: [How it works](docs/HOW-IT-WORKS.md) -
[iCloud guard](docs/ICLOUD-GUARD.md) -
[Command line](docs/COMMAND-LINE.md) -
[Verification](docs/TESTING.md) -
[Changelog](CHANGELOG.md)

## Contact

mike@tolok.us
