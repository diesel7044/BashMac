# Read-only look at BashMac and Santa on this Mac.
date
defaults read /Applications/BashMac.app/Contents/Info CFBundleShortVersionString
pkgutil --pkgs | grep -iE 'bashmac|santa'
systemextensionsctl list 2>&1 | grep -i santa
pgrep -lx 'BashMac|Santa|santad|santasyncservice|com.northpolesec.santa.daemon'
pgrep -lf 'santa-guard|com.northpolesec.santa' | cut -c1-160
[ -x /usr/local/bin/santactl ] && /usr/local/bin/santactl status 2>&1 | head -40
ls -l /Library/PrivilegedHelperTools /Library/LaunchDaemons | grep -iE 'bashmac|santa'
tail -15 /Library/Logs/BashMac-Santa.log 2>/dev/null
