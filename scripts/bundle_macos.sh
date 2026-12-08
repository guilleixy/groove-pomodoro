#!/usr/bin/env bash
# Wraps a release binary into "Groove Pomodoro.app", with its icon and an ad-hoc signature.
# macOS only (uses sips, iconutil and codesign, which come with the system).
#
# Usage: scripts/bundle_macos.sh <binary> <output dir>
set -euo pipefail
cd "$(dirname "$0")/.."

if [ $# -ne 2 ]; then
    echo "usage: $0 <binary> <output dir>" >&2
    exit 1
fi
binary=$1
out=$2

app="$out/Groove Pomodoro.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/groove-pomodoro"
chmod +x "$app/Contents/MacOS/groove-pomodoro"

# The icon in every size macOS asks for, made from the 1024 px PNG.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
iconset="$tmp/AppIcon.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" assets/icon-1024.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z "$double" "$double" assets/icon-1024.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Groove Pomodoro</string>
    <key>CFBundleDisplayName</key>
    <string>Groove Pomodoro</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.guilleixy.groove-pomodoro</string>
    <key>CFBundleExecutable</key>
    <string>groove-pomodoro</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${version}</string>
    <key>CFBundleVersion</key>
    <string>${version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>10.13</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.productivity</string>
    <key>NSAppleEventsUsageDescription</key>
    <string>Groove Pomodoro plays, pauses and follows Spotify and Music to keep them in step with the timer.</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

# Ad-hoc signature (no Apple developer identity). It doesn't avoid the Gatekeeper warning,
# but Apple Silicon needs a consistently signed bundle, or macOS says the app is "damaged".
codesign --force --deep --sign - "$app"

echo "Created $app (version $version)"
