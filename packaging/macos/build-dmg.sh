#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-1.0.0}"
ARCH="${2:-arm64}"
BIN_PATH="${BIN_PATH:-target/release/locallmy}"
OUT_DIR="dist"
APP_DIR="${OUT_DIR}/locallmy.app"
DMG_PATH="${OUT_DIR}/locallmy-macos-${ARCH}.dmg"

rm -rf "${APP_DIR}" "${DMG_PATH}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

cp "${BIN_PATH}" "${APP_DIR}/Contents/MacOS/locallmy"
chmod +x "${APP_DIR}/Contents/MacOS/locallmy"

cat > "${APP_DIR}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>locallmy</string>
  <key>CFBundleIdentifier</key>
  <string>io.riff4.locallmy</string>
  <key>CFBundleName</key>
  <string>locallmy</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
</dict>
</plist>
EOF

if [[ -n "${APPLE_CODESIGN_IDENTITY:-}" ]]; then
  codesign --deep --force --verify --options runtime --sign "${APPLE_CODESIGN_IDENTITY}" "${APP_DIR}"
fi

hdiutil create -volname "locallmy" -srcfolder "${APP_DIR}" -ov -format UDZO "${DMG_PATH}"

if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
  xcrun notarytool submit "${DMG_PATH}" --keychain-profile "${APPLE_NOTARY_PROFILE}" --wait
  xcrun stapler staple "${DMG_PATH}"
fi

echo "Built ${DMG_PATH}"
