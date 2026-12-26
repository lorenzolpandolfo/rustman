#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
ICON_DIR="${DATA_DIR}/icons/hicolor/scalable/apps"
APP_DIR="${DATA_DIR}/applications"

mkdir -p "${BIN_DIR}" "${ICON_DIR}" "${APP_DIR}"
install -m 755 "${SCRIPT_DIR}/rustman" "${BIN_DIR}/rustman"
install -m 644 "${SCRIPT_DIR}/rustman.svg" "${ICON_DIR}/rustman.svg"
sed "s|^Exec=.*|Exec=\"${BIN_DIR}/rustman\"|" "${SCRIPT_DIR}/rustman.desktop" > "${APP_DIR}/rustman.desktop"
chmod 644 "${APP_DIR}/rustman.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "${DATA_DIR}/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Rustman installed to ${BIN_DIR}/rustman"
