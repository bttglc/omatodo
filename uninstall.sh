#!/usr/bin/env bash
# Remove what install.sh added. Your to-dos (the database) are kept.
set -euo pipefail

cd "$(dirname "$0")"
# shellcheck source=packaging/blocks.sh
source "$PWD/packaging/blocks.sh"

bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
hypr_dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"

rm -f "$bin_dir/omagtd" \
  "$data_home/applications/omagtd.desktop" \
  "$data_home/icons/hicolor/scalable/apps/omagtd.svg"
drop_block "$hypr_dir/bindings.lua"
drop_block "$hypr_dir/hyprland.lua"
if command -v hyprctl >/dev/null; then
  hyprctl reload >/dev/null 2>&1 || true
fi

echo "Removed omagtd. Your to-dos are still in $data_home/omagtd/omagtd.db"
