#!/bin/sh
# Builds the installer and copies it to OUT_DIR (default: the project root).
# Usage: scripts/build.sh [OUT_DIR]      example: scripts/build.sh tmp/out
# Installs nothing.
# The app is put together on a disk image kept in tmp/: inside Documents macOS adds
# its own attributes to every .app, they would go into the PKG as a file "._BashMac.app"
# and break the signature of the installed app.
# pkgbuild also turns the com.apple.provenance attribute into AppleDouble (._)
# entries, so every component package is rebuilt without them (see
# rebuild_without_appledouble below).
set -eu
cd "$(dirname "$0")/.."
OUT_DIR=${1:-$PWD}
VERSION=$(/usr/bin/sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | /usr/bin/head -n 1)
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/tmp/target}" COPYFILE_DISABLE=1
# Keep this Mac's cargo/rustup and checkout paths out of the compiled program.
if [ -z "${RUSTFLAGS:-}" ]; then
  _cargo=$(cd "${CARGO_HOME:-$HOME/.cargo}" 2>/dev/null && pwd -P || true)
  _rustup=$(cd "${RUSTUP_HOME:-$HOME/.rustup}" 2>/dev/null && pwd -P || true)
  _repo=$(pwd -P)
  RUSTFLAGS="-C strip=symbols --remap-path-prefix=$_repo=."
  [ -z "$_cargo" ] || RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$_cargo=.cargo"
  [ -z "$_rustup" ] || RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$_rustup=.rustup"
  export RUSTFLAGS
fi
IMAGE="$CARGO_TARGET_DIR/build.dmg"
mkdir -p "$CARGO_TARGET_DIR" "$OUT_DIR"
/usr/bin/hdiutil create -quiet -ov -size 600m -fs APFS -volname BashMacBuild "$IMAGE"
OUT=$(/usr/bin/hdiutil attach -nobrowse "$IMAGE" 2>/dev/null | /usr/bin/sed -n 's|.*\(/Volumes/.*\)|\1|p')
[ -d "$OUT" ] || { echo "The build image did not open."; exit 1; }
trap '/usr/bin/hdiutil detach -quiet "$OUT"' EXIT

# pkgbuild copies com.apple.provenance (macOS puts it on every file in Documents)
# into the Bom and Payload as AppleDouble (._) entries; an installed app with them
# fails its signature check. Rebuild the component package without them: the Bom
# from its own listing minus the ._ lines, Payload and Scripts as cpio without
# xattrs and with owner and group 0 (root/wheel), the rest unchanged.
# $1 component package, $2 scratch folder
rebuild_without_appledouble() {
  /usr/sbin/pkgutil --expand-full "$1" "$2"
  /usr/bin/lsbom "$2/Bom" | /usr/bin/grep -v -E '(^|/)\._' > "$2/bom.txt"
  /usr/bin/mkbom -i "$2/bom.txt" "$2/Bom"
  /bin/mv "$2/Payload" "$2.payload"
  (cd "$2.payload" && /usr/bin/tar --format cpio --no-xattrs --owner 0 --group 0 -cf - . | /usr/bin/gzip -c > "$2/Payload")
  /bin/mv "$2/Scripts" "$2.scripts"
  (cd "$2.scripts" && /usr/bin/tar --format cpio --no-xattrs --owner 0 --group 0 -cf - . | /usr/bin/gzip -c > "$2/Scripts")
  (cd "$2" && /usr/bin/xar --compression none --prop-exclude com.apple.provenance \
    -c -f "$1" Bom Payload Scripts PackageInfo)
}

mkdir "$OUT/root" "$OUT/resources"
/bin/sh scripts/build-app.sh "$OUT/root/BashMac.app"
/usr/bin/codesign --verify --deep --strict "$OUT/root/BashMac.app"
cp assets/installer/welcome.txt LICENSE licenses/Santa-LICENSE.txt \
  licenses/Santa-THIRD-PARTY-NOTICES.txt "$OUT/resources/"
# The scripts of a package need fixed names.
mkdir "$OUT/app" "$OUT/santa"
cp scripts/installer/app-preinstall "$OUT/app/preinstall"
cp scripts/installer/app-postinstall "$OUT/app/postinstall"
cp scripts/installer/santa-postinstall "$OUT/santa/postinstall"
chmod 755 "$OUT/app/"* "$OUT/santa/"*
/usr/bin/sed "s/VERSION/$VERSION/g" assets/installer/distribution.xml > "$OUT/distribution.xml"
# Always into /Applications, also when another copy of the app is somewhere else.
/usr/bin/pkgbuild --analyze --root "$OUT/root" "$OUT/component.plist" >/dev/null
/usr/bin/plutil -replace 0.BundleIsRelocatable -bool NO "$OUT/component.plist"
/usr/bin/pkgbuild --root "$OUT/root" --component-plist "$OUT/component.plist" --scripts "$OUT/app" \
  --ownership recommended --identifier io.bashmac.app.pkg --version "$VERSION" \
  --install-location /Applications "$OUT/app.pkg"
rebuild_without_appledouble "$OUT/app.pkg" "$OUT/app-expand"
# Santa: the package inside the official installer, unchanged.
# Not in git: fetch the official release into tmp/ when it is missing.
SANTA="$PWD/tmp/santa-2026.11.pkg"
SANTA_URL=https://github.com/northpolesec/santa/releases/download/2026.11/santa-2026.11.pkg
if [ ! -f "$SANTA" ]; then
  mkdir -p "$PWD/tmp"
  /usr/bin/curl -fL --retry 3 -o "$SANTA" "$SANTA_URL"
fi
[ "$(/usr/bin/shasum -a 256 "$SANTA" | /usr/bin/cut -d' ' -f1)" = \
  c72408b27bc6d1e03ba04e1636a76b68b59be2fa462d3ff02e216caf3867bf22 ] || { echo "$SANTA is not the official file."; exit 1; }
mkdir "$OUT/x"
/usr/bin/xar -x -C "$OUT/x" -f "$SANTA"
(cd "$OUT/x/app.pkg" && /usr/bin/xar --compression none -c -f "$OUT/santa.pkg" *)
# Our root helper for it: a copy of the program that only root can change.
mkdir -p "$OUT/helper/PrivilegedHelperTools" "$OUT/helper/LaunchDaemons"
cp "$OUT/root/BashMac.app/Contents/MacOS/BashMac" "$OUT/helper/PrivilegedHelperTools/BashMac-Santa"
/usr/bin/codesign --force --sign - --identifier io.bashmac.santa "$OUT/helper/PrivilegedHelperTools/BashMac-Santa"
cp assets/io.bashmac.santa.plist "$OUT/helper/LaunchDaemons/"
chmod 755 "$OUT/helper/PrivilegedHelperTools/BashMac-Santa"; chmod 644 "$OUT/helper/LaunchDaemons/io.bashmac.santa.plist"
/usr/bin/pkgbuild --root "$OUT/helper" --scripts "$OUT/santa" --ownership recommended \
  --identifier io.bashmac.santa.pkg --version "$VERSION" --install-location /Library "$OUT/helper.pkg"
rebuild_without_appledouble "$OUT/helper.pkg" "$OUT/helper-expand"
/usr/bin/productbuild --distribution "$OUT/distribution.xml" --resources "$OUT/resources" \
  --package-path "$OUT" "$OUT/BashMac-$VERSION.pkg"
payloads=$(/usr/sbin/pkgutil --payload-files "$OUT/BashMac-$VERSION.pkg")
if printf '%s\n' "$payloads" | /usr/bin/grep '/\._'; then
  echo "The PKG holds files that do not belong in it."; exit 1
fi
# The app as it comes out of the finished PKG must keep its signature.
/usr/sbin/pkgutil --expand-full "$OUT/BashMac-$VERSION.pkg" "$OUT/final"
/usr/bin/codesign --verify --deep --strict "$OUT/final/app.pkg/Payload/BashMac.app"
/bin/cp "$OUT/BashMac-$VERSION.pkg" "$OUT_DIR/"
/usr/bin/shasum -a 256 "$OUT_DIR/BashMac-$VERSION.pkg"
