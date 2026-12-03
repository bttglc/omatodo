#!/usr/bin/env bash
# Remove what install.sh added. Your to-dos (the database) are kept.
set -euo pipefail

cd "$(dirname "$0")"
# shellcheck source=packaging/blocks.sh
source "$PWD/packaging/blocks.sh"

bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
hypr_dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
omarchy_dir="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy"

# The plugin (Today on the bar) first, so the bar doesn't keep restarting a removed binary.
plugin_dir="$omarchy_dir/plugins/omatodo"
if [[ -d $plugin_dir ]]; then
  if command -v omarchy-plugin-disable >/dev/null; then
    omarchy-plugin-disable omatodo >/dev/null 2>&1 || true
  fi
  rm -rf "$plugin_dir"
  if command -v omarchy-shell >/dev/null; then
    omarchy-shell -q shell rescanPlugins || true
  fi
fi
# Outside the graphical session the shell can't be asked, so take the widget off the bar directly.
drop_bar_widget "$omarchy_dir/shell.json" omatodo
binary_re=$(printf '%s' "$bin_dir/omatodo" | sed 's/[.[\*^$()+?{|]/\\&/g')
pkill -f "^$binary_re bar\$" 2>/dev/null || true
drop_jsonc_block "$omarchy_dir/extensions/omarchy-menu.jsonc"

if command -v systemctl >/dev/null; then
  systemctl --user disable --now omatodo-notify.timer >/dev/null 2>&1 || true
fi
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
rm -f "$units/omatodo-notify.service" "$units/omatodo-notify.timer"

rm -f "$bin_dir/omatodo" \
  "$data_home/applications/omatodo.desktop" \
  "$data_home/icons/hicolor/scalable/apps/omatodo.svg"
for size in 16 32 48 64 128 256; do
  rm -f "$data_home/icons/hicolor/${size}x${size}/apps/omatodo.png"
done
drop_block "$hypr_dir/bindings.lua"
drop_block "$hypr_dir/hyprland.lua"
if command -v hyprctl >/dev/null; then
  hyprctl reload >/dev/null 2>&1 || true
fi

echo "Removed omatodo. Your to-dos are still in $data_home/omatodo/omatodo.db"
