#!/usr/bin/env bash
# Remove what install.sh added. Your to-dos (the database) are kept.
set -euo pipefail

cd "$(dirname "$0")"
# shellcheck source=packaging/blocks.sh
source "$PWD/packaging/blocks.sh"

bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
hypr_dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"

if command -v systemctl >/dev/null; then
  systemctl --user disable --now omagtd-notify.timer >/dev/null 2>&1 || true
fi
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
rm -f "$units/omagtd-notify.service" "$units/omagtd-notify.timer"

rm -f "$bin_dir/omagtd" \
  "$data_home/applications/omagtd.desktop" \
  "$data_home/icons/hicolor/scalable/apps/omagtd.svg"
for size in 16 32 48 64 128 256; do
  rm -f "$data_home/icons/hicolor/${size}x${size}/apps/omagtd.png"
done
drop_block "$hypr_dir/bindings.lua"
drop_block "$hypr_dir/hyprland.lua"
if command -v hyprctl >/dev/null; then
  hyprctl reload >/dev/null 2>&1 || true
fi

echo "Removed omagtd. Your to-dos are still in $data_home/omagtd/omagtd.db"
