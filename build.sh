#!/bin/zsh
set -eu
cd "${0:A:h}"

cargo build --release

APP="$PWD/build/MailFinder.app"
ICONSET="$PWD/build/AppIcon.iconset"
rm -rf "$APP" "$ICONSET"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp target/release/MailFinder "$APP/Contents/MacOS/MailFinder"

target/release/MailFinder --gen-icon "$ICONSET"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>MailFinder</string>
<key>CFBundleIdentifier</key><string>local.nathansamani.MailFinder</string>
<key>CFBundleName</key><string>MailFinder</string>
<key>CFBundleDisplayName</key><string>MailFinder</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.1</string>
<key>CFBundleVersion</key><string>2</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST

codesign --force --deep --sign "${MAILFINDER_SIGN_IDENTITY:--}" "$APP" >/dev/null
print "$APP"
