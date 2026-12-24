#!/usr/bin/env bash
set -euo pipefail

BIN_PATH="${BIN_PATH:-target/release/locallmy}"
OUT_DIR="dist"
APPDIR="${OUT_DIR}/locallmy.AppDir"
OUTPUT="${OUT_DIR}/locallmy-linux-x64.AppImage"

rm -rf "${APPDIR}" "${OUTPUT}"
mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/applications"

cp "${BIN_PATH}" "${APPDIR}/usr/bin/locallmy"
chmod +x "${APPDIR}/usr/bin/locallmy"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/locallmy" "$@"
EOF
chmod +x "${APPDIR}/AppRun"

cat > "${APPDIR}/locallmy.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=locallmy
Comment=Zero-jargon local open-source LLM runner
Exec=locallmy
Terminal=true
Categories=Utility;Development;
EOF

cp "${APPDIR}/locallmy.desktop" "${APPDIR}/usr/share/applications/locallmy.desktop"

if command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool "${APPDIR}" "${OUTPUT}"
  echo "Built ${OUTPUT}"
else
  echo "appimagetool not found; AppDir prepared at ${APPDIR}"
fi
