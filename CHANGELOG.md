# Changelog

## 0.8.4 (2026-12-22)

- Local shell tabs keep and restore their command history, including in Terminal, Ghostty, kitty
  and iTerm2, and across an update.
- Checked that with BashMac, Terminal, SSH logins, zsh, bash and sh find the same programs and keep
  the same history as without it.

## 0.8.3 (2026-12-22)

- Updates finish on their own in a few seconds, without crash notices.
- The background item is now `io.bashmac.app.background`. macOS 27 ties a Login Item to one exact
  executable, so each new version looked like an unfamiliar item and its refusal was reported as a
  crash. The item now names the system shell, which hands over to BashMac, so updates no longer
  break that link.

## 0.8.2 (2026-12-22, never installed)

- BashMac retries starting after an update until it runs (up to 6 rounds, about half a minute);
  a short gap between attempts is fine.
- Refused starts still showed as crash notices; fixed in 0.8.3.

## 0.8.1 (2026-12-22)

- After an update, BashMac re-adds its Login Items entry if the new version does not start.
  On macOS 27 this was not enough on its own; see 0.8.2 and 0.8.3.
- The installer closes a window from the earlier version, which could show Off and hide the Santa
  step.

## 0.8.0 (2026-12-22)

- One installer brings BashMac and the unmodified Santa 2026.11 with BashMac's three iCloud rules.
  Commands that lock iCloud are refused in every program, not only in shells.
- The window guides through the macOS permissions Santa needs.
- Switching off removes the rules from Santa; removing the app also removes Santa and the helper if
  BashMac installed them.
- A helper checks shells, SSH and sudo and takes the rules out by itself if they would block access.

## 0.7.2 (2026-12-22)

- Fixed the installer leaving an extra empty `._BashMac.app` beside the app, which made macOS
  refuse the app's signature.

## 0.7.1 (2026-12-22, never installed)

- The name is BashMac everywhere: program, app and folder. "Translator" is gone.
- The app has a fixed signing requirement, so macOS sees an update as the same app.

## 0.7.0 (2026-12-22, never installed)

- BashMac is an ordinary Mac app in Applications, with an icon and a window showing whether the
  protection is on.
- One switch in Login Items turns everything off and on; moving the app to the Trash removes what
  it installed. While on, `~/.zshenv` has one added line. The shell installer, LaunchAgent file,
  `BashMac Off.command` and `~/BashMac-Protected` are gone, and every zsh window is protected
  without a separate Terminal profile.
- `rm` and `trash` move cloud-only files to the Trash without downloading them; over SSH this
  previously failed with error -8013.

## 0.6.1 (2026-12-22)

- The installer moves leftovers from older versions to the Trash: LaunchDaemon, support files,
  logs and dead `/etc/paths` and SSH settings.

## 0.6.0 (2026-12-22, never installed)

- Incoming SSH, new agents and apps are covered: every `zsh -c`, `bash -c` and SSH shell runs
  under the guard, and full paths such as `/usr/bin/brctl` are checked. First universal installer
  for Intel and Apple silicon.
- SSH opens as usual if BashMac is missing, damaged or hangs.
- In iCloud folders, only `find` with `-exec`, `-ok`, `-delete`, `-fprint` or `-fls` is refused;
  `find` that only lists names is allowed.
- `sqlite3` on live iCloud databases is caught through relative names and symlinks; `%` and
  non-ASCII text no longer crash it.
- `rm` refuses `.`, `..` and whole project folders, judges symlinks by where they live, and
  `rm -f` of a missing file succeeds.

## 0.5.0 (2026-12-22)

- `brctl status`, `dump`, `diagnose`, `monitor`, `fileproviderctl dump`, `diagnose`, `check`,
  `repair` and `sqlite3` on the live iCloud databases are refused, with a safe replacement.
  Repeated `brctl status` calls could stall all iCloud downloads.
- `cat`, `head`, `tail`, `wc` and `grep` name a cloud-only file and say how to get it, instead of
  starting a download.
- Simple `rm` forms move files to the Trash; protected paths are refused.
- SSH, new agents and apps were not covered yet; added in 0.6.0.

## 0.5.0-alpha.1 (2026-12-21)

- A separate Terminal profile and adapters for agent launchers.

## 0.4.0 (2026-12-21)

- A standalone command launcher with verified translations from Linux to macOS, plus `verify` and
  `run`, which check a whole script before its first line runs.
