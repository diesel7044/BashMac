#!/bin/sh
# Builds BashMac.app for Intel and Apple silicon. Installs nothing.
# Usage: build-app.sh NEW_APP_PATH [LAB_NAME]
# LAB_NAME gives a copy with its own name and identifier for a live try.
# Needs Xcode tools and a rustup toolchain with both macOS targets.
set -eu
APP=$1 LAB=${2:-}
cd "$(dirname "$0")/.."
if [ -z "${RUSTUP:-}" ]; then
  RUSTUP=$(command -v rustup || echo /opt/homebrew/bin/rustup)
fi
TOOLS=$(dirname "$("$RUSTUP" which --toolchain stable cargo)")
export PATH="$TOOLS:/usr/bin:/bin:/usr/sbin:/sbin" MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/tmp/target}"
if [ -z "${RUSTFLAGS:-}" ]; then
  _cargo=$(cd "${CARGO_HOME:-$HOME/.cargo}" 2>/dev/null && pwd -P || true)
  _rustup=$(cd "${RUSTUP_HOME:-$HOME/.rustup}" 2>/dev/null && pwd -P || true)
  _repo=$(pwd -P)
  RUSTFLAGS="-C strip=symbols --remap-path-prefix=$_repo=."
  [ -z "$_cargo" ] || RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$_cargo=.cargo"
  [ -z "$_rustup" ] || RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$_rustup=.rustup"
  export RUSTFLAGS
fi
VERSION=$(/usr/bin/sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | /usr/bin/head -n 1)
[ ! -e "$APP" ] || { echo "$APP exists already."; exit 1; }
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  "$TOOLS/cargo" build --release --locked --offline --target "$t"
done
C="$APP/Contents"
mkdir -p "$C/MacOS" "$C/Resources" "$C/Library/LaunchAgents"
/usr/bin/lipo -create -output "$C/MacOS/BashMac" \
  "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/bashmac" "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/bashmac"
/usr/bin/sed "s/VERSION/$VERSION/g" assets/Info.plist > "$C/Info.plist"
cp assets/io.bashmac.app.background.plist "$C/Library/LaunchAgents/"
cp src/shell.zsh src/shell.bash assets/AppIcon.icns "$C/Resources/"
cp LICENSE licenses/Santa-LICENSE.txt licenses/Santa-THIRD-PARTY-NOTICES.txt "$C/Resources/"
if [ -n "$LAB" ]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier io.bashmac.lab" -c "Set :CFBundleName $LAB" \
    -c "Set :CFBundleDisplayName $LAB" -c "Set :CFBundleVersion ${LAB_VERSION:-1}" "$C/Info.plist"
  G="$C/Library/LaunchAgents/io.bashmac.lab.background.plist"
  mv "$C/Library/LaunchAgents/io.bashmac.app.background.plist" "$G"
  /usr/libexec/PlistBuddy -c "Set :Label io.bashmac.lab.background" -c "Set :AssociatedBundleIdentifiers io.bashmac.lab" \
    -c "Set :ProgramArguments:3 $HOME/Applications/$LAB.app/Contents/MacOS/BashMac" \
    -c "Add :EnvironmentVariables dict" -c "Add :EnvironmentVariables:BASHMAC_LAB string 1" \
    -c "Add :EnvironmentVariables:HOME string $LAB_HOME" "$G"
fi
"$C/MacOS/BashMac" pilot bundle "$C/Resources"
chmod -R u+rwX,go=rX "$APP"
# A fixed requirement: macOS then sees an update as the same app. Inside Documents macOS
# puts its own attributes on a new .app at any moment, and codesign refuses them.
ID=$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$C/Info.plist")
n=0
until /usr/bin/xattr -cr "$APP" &&
  /usr/bin/codesign --force --sign - --identifier "$ID" -r="designated => identifier \"$ID\"" "$APP" 2>/dev/null; do
  n=$((n + 1)); [ "$n" -lt 20 ] || { echo "codesign did not accept the app."; exit 1; }
  sleep 0.5
done
/usr/bin/codesign --verify --deep "$APP"
