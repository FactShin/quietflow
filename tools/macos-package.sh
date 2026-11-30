#!/usr/bin/env bash
# Builds QuietFlow.app and a .dmg on a Mac (Apple silicon or Intel).
#   bash tools/macos-package.sh
set -euo pipefail
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal; source "$HOME/.cargo/env"; }

VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
ARCH=$(uname -m)            # arm64 or x86_64
cargo build --release
BIN=target/release/quietflow

OUT=dist
APP="$OUT/QuietFlow.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/QuietFlow"
# QuietFlow's own license, and the notices and license texts of the software it is built from.
cp LICENSE.md THIRD_PARTY_NOTICES.md "$APP/Contents/Resources/"

# Icon: the program draws it; iconutil turns it into .icns.
TMP=$(mktemp -d)
"$BIN" --write-icons "$TMP/png" >/dev/null
SET="$TMP/QuietFlow.iconset"
mkdir -p "$SET"
for s in 16 32 128 256 512; do
  cp "$TMP/png/${s}x${s}.png" "$SET/icon_${s}x${s}.png"
  d=$((s * 2)); cp "$TMP/png/${d}x${d}.png" "$SET/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/QuietFlow.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>QuietFlow</string>
  <key>CFBundleDisplayName</key><string>QuietFlow</string>
  <key>CFBundleIdentifier</key><string>app.quietflow.desktop</string>
  <key>CFBundleVersion</key><string>${VER}</string>
  <key>CFBundleShortVersionString</key><string>${VER}</string>
  <key>CFBundleExecutable</key><string>QuietFlow</string>
  <key>CFBundleIconFile</key><string>QuietFlow</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>QuietFlow listens while you hold the shortcut so it can type what you say.</string>
  <key>NSAppleEventsUsageDescription</key><string>QuietFlow pastes your words into the app you are using.</string>
</dict>
</plist>
EOF

# Ad-hoc signature so it opens on Apple silicon (not notarised: right-click → Open the first time).
codesign --force --deep --sign - "$APP"

DMGROOT="$TMP/dmg"
mkdir -p "$DMGROOT"
cp -R "$APP" "$DMGROOT/"
ln -s /Applications "$DMGROOT/Applications"
cp INSTALL.md "$DMGROOT/"
hdiutil create -volname "QuietFlow" -srcfolder "$DMGROOT" -ov -format UDZO "$OUT/QuietFlow-${VER}-macos-${ARCH}.dmg"
rm -rf "$TMP"
ls -la "$OUT"/QuietFlow-"${VER}"-macos-*.dmg
