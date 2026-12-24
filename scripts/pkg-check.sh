#!/bin/bash
# Installs a BashMac PKG on a clean Mac and checks the whole life of the app.
# Runs on a clean test Mac only.
# Usage: pkg-check.sh BashMac-VERSION.pkg [PKG of an earlier version, to try the update]
[ "${GITHUB_ACTIONS-}" = true ] || { echo "Only for a clean test Mac."; exit 1; }
PKG=$1 OLD=${2-} APP=/Applications/BashMac.app LABEL=io.bashmac.app.background
BIN=$APP/Contents/MacOS/BashMac RES=$APP/Contents/Resources DOM=gui/$(id -u)
PICS=$RUNNER_TEMP/pictures; mkdir -p "$PICS"
bad=0
ok() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; bad=1; fi; }
new_shell() { env -i HOME="$HOME" PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/zsh -c "$1"; }
wait_for() { local end=$((SECONDS + ${2:-60})); while [ $SECONDS -lt $end ]; do eval "$1" && return 0; sleep 0.5; done; return 1; }
is_on() { [ "$(new_shell 'echo "$BASHMAC_PILOT_SHIMS"')" = "$RES/bin" ]; }
is_clean() {
  [ -z "$(new_shell 'echo "$BASHMAC_PILOT_SHIMS"')" ] && ! grep -qs BashMac "$HOME/.zshenv" &&
    [ ! -e "$HOME/Library/Application Support/BashMac" ] && [ -z "$(launchctl getenv BASH_ENV)" ]
}
refused() { new_shell 'brctl status' >/dev/null 2>"$RUNNER_TEMP/err"; [ $? = 126 ] && grep -q 'BashMac:' "$RUNNER_TEMP/err"; }
runs() { launchctl print "$DOM/$LABEL" 2>/dev/null | grep -q 'state = running'; }
# Santa. Only here, on a test Mac without system protection, the two permissions are
# given by this script: the first by a click as a person does it, the second in the
# privacy database.
CTL=/Applications/Santa.app/Contents/MacOS/santactl HELPER=/Library/PrivilegedHelperTools/BashMac-Santa
# macOS asks an administrator to confirm: this test makes one of its own.
ADMIN=bashmactest PASS=test-Mac-1212
rules() { "$CTL" status --json 2>/dev/null | sed -n 's/.*"signingid_rules" *: *\([0-9]*\).*/\1/p'; }
waiting() { systemextensionsctl list | grep santa.daemon | grep -q 'waiting for user'; }
enabled() { systemextensionsctl list | grep santa.daemon | grep -q 'activated enabled'; }
killed() { perl -e "alarm 15; exec @ARGV" -- "$@" >/dev/null 2>&1; [ $? = 137 ]; }
python_killed() { [ "$(/usr/bin/python3 -c 'import subprocess; print(subprocess.run(["/usr/bin/brctl", "status"], env={}, capture_output=True, timeout=15).returncode)')" = -9 ]; }
click() { osascript -l JavaScript - "$1" "$2" <<'J'
ObjC.import('CoreGraphics');
function run(a) {
  var p = {x: Number(a[0]), y: Number(a[1])};
  [5, 1, 2].forEach(function (t) { $.CGEventPost(0, $.CGEventCreateMouseEvent($(), t, p, 0)); delay(0.2); });
}
J
}
# Where a window of a process is: "x y"; nothing when it has none.
where() { osascript -e "tell application \"System Events\" to tell window 1 of process \"$1\"
set {x, y} to position
return (x as text) & \" \" & (y as text)
end tell" 2>/dev/null; }
# Answers macOS's question for an administrator.
type_password() {
  local at
  wait_for '[ -n "$(where SecurityAgent)" ]' || { echo "no password question"; return; }
  at=$(where SecurityAgent); click $((${at% *} + 98)) $((${at#* } + 234)); sleep 0.5
  osascript <<A
tell application "System Events"
  keystroke "a" using command down
  delay 0.3
  keystroke "$ADMIN"
  delay 0.3
  keystroke tab
  delay 0.3
  keystroke "$PASS"
  delay 0.5
  key code 36
end tell
A
}
picture() { screencapture -x "$PICS/$1.png" 2>&1; }

sw_vers; uname -m
ok "clean before" is_clean
if [ -n "$OLD" ]; then
  ok "earlier version runs: $(basename "$OLD")" 'sudo installer -pkg "$OLD" -target / && wait_for "runs && is_on"'
fi
ok "installer" 'sudo installer -pkg "$PKG" -target /'
[ "$bad" = 0 ] || { sudo tail -60 /var/log/install.log; exit 1; }
wait_for "runs && is_on"
if [ -n "$OLD" ]; then
  sleep 12 # longer than macOS waits before it starts a refused program again
  ok "update: the new background part runs" 'runs && is_on'
  launchctl print "$DOM/$LABEL" | grep -E "state = |bundle version|exit code"
fi
ok "only the app was installed" '[ -z "$(pkgutil --files io.bashmac.app.pkg | grep -v "^BashMac.app")" ] && [ "$(pkgutil --pkgs | grep -c bashmac)" = 2 ]'
ok "the person owns the app" '[ "$(stat -f %Su "$APP")" = "$(id -un)" ]'
ok "one universal program" '[ "$(find "$APP/Contents/MacOS" -type f | wc -l | tr -d " ")" = 1 ] && [ "$(lipo -archs "$BIN")" = "x86_64 arm64" ]'
ok "signature" 'codesign --verify --deep --strict "$APP" && codesign -d -r- "$APP" 2>&1 | grep "identifier"'
ok "background part runs" runs
ok "new shells are guarded" is_on
ok "brctl status is refused" refused
ok "Linux spelling is translated" '[ "$(new_shell "uname --kernel-name")" = Darwin ]'
ok "apps get BASH_ENV" '[ "$(launchctl getenv BASH_ENV)" = "$RES/shell.bash" ]'
ok "window opened by itself" 'pgrep -x BashMac | wc -l | grep -q "[2-9]"'
sleep 2; picture 1-window
sudo sfltool dumpbtm 2>/dev/null | grep -B3 -A14 -i 'bashmac' | head -60
open "x-apple.systempreferences:com.apple.LoginItems-Settings.extension"; sleep 8; picture 2-login-items

echo "--- Santa"
ok "Santa waits for its first switch" waiting
ok "helper runs, only root can change it" 'pgrep -f "$HELPER santa-guard remove" >/dev/null && [ "$(stat -f %Su:%Lp $HELPER)" = root:755 ]'
sudo sysadminctl -addUser "$ADMIN" -password "$PASS" -admin 2>&1 | tail -1
osascript -e 'tell application "System Settings" to quit'; sleep 2
at=$(where UserNotificationCenter); [ -z "$at" ] || click $((${at% *} + 130)) $((${at#* } + 252)); sleep 1
allow() { osascript <<'A'
tell application "System Events" to tell process "BashMac"
  set frontmost to true
  click button "Allow Santa" of window 1
end tell
A
}
switch() { osascript -e 'tell application "System Events" to tell process "System Settings" to tell checkbox 1 of group 2 of scroll area 1 of group 1 of group 1 of sheet 1 of window 1
set {x, y} to position
set {w, h} to size
return ((x + w / 2) as integer as text) & " " & ((y + h / 2) as integer as text)
end tell' 2>/dev/null; }
# A slow Mac opens System Settings without the list the first time: press again, as a person does.
for _ in 1 2 3 4; do allow; wait_for '[ -n "$(switch)" ]' 25 && break; done
picture 3-allow-santa; sleep 2; click $(switch)
sleep 4; picture 4-password; type_password; sleep 4; picture 5-after-password
ok "Santa is allowed" 'wait_for enabled'
sleep 12; picture 6-full-disk-access
T="/Library/Application Support/com.apple.TCC/TCC.db"
HEX=$(codesign -d -r- /Library/SystemExtensions/*/com.northpolesec.santa.daemon.systemextension 2>&1 | sed -n 's/^designated => //p' |
  csreq -r- -b "$RUNNER_TEMP/req" && xxd -p "$RUNNER_TEMP/req" | tr -d '\n')
sudo sqlite3 "$T" "insert or replace into access(service,client,client_type,auth_value,auth_reason,auth_version,csreq,indirect_object_identifier,flags) values('kTCCServiceSystemPolicyAllFiles','com.northpolesec.santa.daemon',0,2,4,1,X'$HEX','UNUSED',0)"
sudo killall tccd
ok "Santa runs" 'wait_for "$CTL status >/dev/null 2>&1"'
ok "our rules are in Santa" 'wait_for "[ \"\$(rules)\" = 3 ]"'
"$CTL" status | head -20
sleep 4; picture 7-all-on
ok "brctl status is stopped without BashMac's shell" 'killed env -i /usr/bin/brctl status'
ok "also from Python, by full path" python_killed
ok "fileproviderctl dump is stopped" 'killed env -i /usr/bin/fileproviderctl dump'
ok "the live iCloud database is closed" 'killed env -i /usr/bin/sqlite3 "$HOME/Library/Application Support/CloudDocs/session/db/client.db" "select 1"'
ok "other brctl commands work" '/usr/bin/brctl 2>&1 | grep -q Usage'
ok "ordinary sqlite3 works" '[ "$(/usr/bin/sqlite3 :memory: "select 7")" = 7 ]'
ok "Terminal, shells, ssh and sudo open" 'open -a Terminal && sleep 3 && pgrep -x Terminal >/dev/null && zsh -ic true && bash -lc true && ssh -V 2>/dev/null && sudo true'

echo "--- a wrong rule: the helper sees a stopped program and takes our rules out"
sudo "$CTL" rule --block --signingid --identifier platform:com.apple.open >/dev/null
sudo launchctl kickstart -k system/io.bashmac.santa
ok "our rules are out by themselves" 'wait_for "[ \"\$(rules)\" = 1 ]"'
sudo "$CTL" rule --remove --signingid --identifier platform:com.apple.open >/dev/null
sudo launchctl kickstart -k system/io.bashmac.santa
ok "they come back when it is right" 'wait_for "[ \"\$(rules)\" = 3 ]"'

echo "--- stopped by macOS, as when the switch goes off"
launchctl bootout "$DOM/$LABEL"
ok "switched off: nothing is left" 'wait_for is_clean'
ok "switched off: no rules in Santa" 'wait_for "[ \"\$(rules)\" = 0 ]"'
ok "switched off: brctl runs" '! killed env -i /usr/bin/brctl dump --help'
ok "switched on again" '"$BIN" start; wait_for is_on'
ok "switched on: rules are back" 'wait_for "[ \"\$(rules)\" = 3 ]"'
ok "comes back after a crash" 'pkill -9 -f "BashMac agent"; sleep 1; wait_for "runs && is_on"'
# New shells opened all through an update by this version: are they guarded, is PATH whole?
( while [ ! -e "$RUNNER_TEMP/stop" ]; do is_on || echo miss; sleep 0.1; done ) >"$RUNNER_TEMP/misses" &
ok "installing again works" 'sudo installer -pkg "$PKG" -target / && sleep 3 && wait_for "runs && is_on"'
touch "$RUNNER_TEMP/stop"; wait
echo "unguarded shells during the update: $(grep -c miss "$RUNNER_TEMP/misses")"
ok "no break during an update" '[ "$(grep -c miss "$RUNNER_TEMP/misses")" -le 1 ]'
ok "installing again keeps Santa and the rules" 'wait_for "[ \"\$(rules)\" = 3 ]" && pgrep -f "$HELPER santa-guard remove" >/dev/null'

echo "--- moved to the Trash, $SECONDS s"
pkill -f "$BIN\$"
mkdir -p "$HOME/.Trash"; mv "$APP" "$HOME/.Trash/"
ok "deleted: nothing is left" 'wait_for is_clean'
ok "deleted: the background part ended" 'wait_for "! pgrep -f \"BashMac agent\""'
ok "deleted: a new shell works" '[ "$(new_shell "whence -p rm; /bin/bash -lc \"echo fine\"" | tr "\n" " ")" = "/bin/rm fine " ]'
sleep 22; picture 8-remove-santa; type_password; sleep 5; picture 9-removed
gone() { [ ! -e /Applications/Santa.app ] && [ ! -e $HELPER ] && [ ! -e /Library/LaunchDaemons/io.bashmac.santa.plist ] && [ ! -e /private/var/db/santa ]; }
ok "deleted: Santa and the helper are gone" 'wait_for gone'
ok "deleted: no receipts" '! pkgutil --pkgs | grep -i "bashmac\|santa"'
systemextensionsctl list | tail -2; sudo ls /Library/LaunchDaemons /Library/LaunchAgents | grep -i santa
ok "back from the Trash: works again" 'mv "$HOME/.Trash/BashMac.app" /Applications/ && open "$APP" && wait_for is_on'
echo "after $SECONDS s"; picture 10-back; "$BIN" status; launchctl print "$DOM/$LABEL" | head -30; pgrep -lf BashMac
exit $bad
