#!/usr/bin/env bash
# Build omatodo and wire it into Omarchy: app launcher entry, SUPER+SHIFT+T, floating window,
# the omatodo plugin (Today on the bar, quick entry over the screen) and Trigger › To-do in the Omarchy menu.
# Safe to run again (updates in place). Undo with ./uninstall.sh.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: ./install.sh [--no-bind] [--no-bar] [--no-build]

  --no-bind   Don't add the SUPER+SHIFT+T binding, the floating-window rule or the menu entry
  --no-bar    Don't install the Omarchy plugin (Today on the bar, quick entry over the screen);
              quick entry then opens in a small terminal window
  --no-build  Install the existing build (target/release/omatodo, or under $CARGO_TARGET_DIR)
EOF
}

bind=1
bar=1
build=1
for arg in "$@"; do
  case $arg in
    --no-bind) bind=0 ;;
    --no-bar) bar=0 ;;
    --no-build) build=0 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "install.sh: unknown option $arg" >&2; usage >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")"
root=$PWD

# shellcheck source=packaging/blocks.sh
source "$root/packaging/blocks.sh"

bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
hypr_dir="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
omarchy_dir="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy"
binary="$bin_dir/omatodo"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
icon_sizes=(16 32 48 64 128 256)

# The binary's path goes into a launcher entry, a systemd unit, Lua bindings, QML and JSONC:
# allow only simple absolute paths before writing anything.
if [[ ! $binary =~ ^/[A-Za-z0-9._/@:+-]+$ ]]; then
  echo "install.sh: the binary would go to \"$binary\"; a path with spaces or special characters breaks its launchers." >&2
  echo "Set XDG_BIN_HOME to a simple path (for example ~/.local/bin)." >&2
  exit 1
fi
binary_re=$(printf '%s' "$binary" | sed 's/[.[\*^$()+?{|]/\\&/g')

if (( build )); then
  if ! command -v cargo >/dev/null; then
    echo "cargo not found. On Omarchy: sudo pacman -S --needed rust" >&2
    exit 1
  fi
  echo "Building omatodo…"
  cargo build --release --locked --quiet
fi

install -d "$bin_dir"
install -m 755 "$target_dir/release/omatodo" "$binary"
echo "Installed $binary"
# A bar already showing Today restarts it within seconds, on the new build.
pkill -f "^$binary_re bar\$" 2>/dev/null || true

if [[ $(uname -s) == Linux ]]; then
  install -d "$data_home/icons/hicolor/scalable/apps" "$data_home/applications"
  install -m 644 "$root/packaging/omatodo.svg" "$data_home/icons/hicolor/scalable/apps/omatodo.svg"
  # Pixel art stays sharp only at whole pixels per cell, so the common sizes ship as PNGs too.
  for size in "${icon_sizes[@]}"; do
    install -D -m 644 "$root/packaging/icons/omatodo-$size.png" "$data_home/icons/hicolor/${size}x${size}/apps/omatodo.png"
  done
  if command -v omarchy-launch-or-focus-tui >/dev/null; then
    exec_line="Exec=omarchy-launch-or-focus-tui $binary"
    terminal=false
  else
    exec_line="Exec=$binary"
    terminal=true
  fi
  sed -e "s|^Exec=.*|$exec_line|" -e "s|^Terminal=.*|Terminal=$terminal|" \
    "$root/packaging/omatodo.desktop" >"$data_home/applications/omatodo.desktop"
  gtk-update-icon-cache -q "$data_home/icons/hicolor" 2>/dev/null || true
  echo "Added omatodo to the app launcher"
fi

if [[ $(uname -s) == Linux ]] && command -v systemctl >/dev/null; then
  units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
  install -d "$units"
  install -m 644 "$root/packaging/omatodo-notify.timer" "$units/"
  # The unit names the installed binary, which may live under $XDG_BIN_HOME.
  sed "s|^ExecStart=.*|ExecStart=$binary notify|" "$root/packaging/omatodo-notify.service" >"$units/omatodo-notify.service"
  if systemctl --user daemon-reload 2>/dev/null && systemctl --user enable --now omatodo-notify.timer >/dev/null 2>&1; then
    echo "Reminders on (systemd timer omatodo-notify)"
  else
    echo "Installed the reminder timer; enable it with: systemctl --user enable --now omatodo-notify.timer"
  fi
fi

if (( bind )) && [[ -f $hypr_dir/hyprland.lua ]]; then
  put_block "$hypr_dir/bindings.lua" \
    "o.bind(\"SUPER + SHIFT + T\", \"omatodo\", { tui = \"$binary\", focus = true })
o.bind(\"SUPER + ALT + T\", \"omatodo quick entry\", { launch = \"$binary quick --open\" })"
  put_block "$hypr_dir/hyprland.lua" \
    'o.window("^org\\.omarchy\\.omatodo$", { tag = "+floating-window" })
o.window("^org\\.omarchy\\.omatodo-quick$", { float = true })
o.window("^org\\.omarchy\\.omatodo-quick$", { center = true })
o.window("^org\\.omarchy\\.omatodo-quick$", { size = { 720, 120 } })'
  if command -v hyprctl >/dev/null; then
    hyprctl reload >/dev/null 2>&1 || true
  fi
  echo "Bound SUPER+SHIFT+T (omatodo) and SUPER+ALT+T (quick entry)"
elif (( bind )); then
  echo "No Omarchy Hyprland config found; skipped the keybinding"
fi

# The shell learns about a new plugin a moment after the rescan, so enabling may take a few tries;
# a bar without a clock gets the widget in its usual spot.
enable_today_widget() {
  local try
  for try in 1 2 3 4 5 6; do
    omarchy-plugin-enable omatodo --before omarchy.clock >/dev/null 2>&1 && return 0
    sleep 0.5
  done
  omarchy-plugin-enable omatodo >/dev/null 2>&1
}

# Omarchy 4's shell takes bar widgets and overlays as plugins; one plugin holds Today on the bar and
# quick entry. Turned on (and placed) only on the first install, so a re-run keeps it wherever you
# moved it, or off if you turned it off.
if (( bar )) && command -v omarchy-plugin-enable >/dev/null; then
  plugin_dir="$omarchy_dir/plugins/omatodo"
  first=0
  [[ -d $plugin_dir ]] || first=1
  install -d "$plugin_dir"
  install -m 644 "$root/packaging/omarchy/omatodo/manifest.json" "$plugin_dir/manifest.json"
  for qml in BarWidget.qml QuickEntry.qml; do
    sed "s|@OMATODO@|$binary|g" "$root/packaging/omarchy/omatodo/$qml" >"$plugin_dir/$qml"
  done
  if command -v omarchy-shell >/dev/null; then
    omarchy-shell -q shell rescanPlugins || true
  fi
  if (( ! first )); then
    echo "Updated the omatodo plugin (a changed one shows after you log in again)"
  elif enable_today_widget; then
    echo "Put Today on the Omarchy bar and quick entry over the screen (turn both off with: omarchy plugin disable omatodo)"
  else
    echo "Installed the omatodo plugin; turn it on with: omarchy plugin enable omatodo"
  fi
elif (( bar )) && [[ $(uname -s) == Linux ]]; then
  echo "No Omarchy shell plugins here; for Waybar, see \"On the Omarchy bar\" in README.md"
fi

if (( bind )) && command -v omarchy-menu >/dev/null && [[ -d $omarchy_dir ]]; then
  install -d "$omarchy_dir/extensions"
  put_jsonc_block "$omarchy_dir/extensions/omarchy-menu.jsonc" \
    "  \"trigger.todo\": {\"icon\":\"󰄲\",\"label\":\"To-do\",\"description\":\"Add one to omatodo\",\"action\":\"$binary quick --open\"},"
  echo "Added Trigger › To-do to the Omarchy menu"
fi

# A window that was open keeps the old version until it is reopened (it says so too).
if pgrep -f "^$binary_re( --db [^ ]+)?\$" >/dev/null 2>&1; then
  echo "omatodo is open: quit it (q) and reopen it to use the new version"
fi

echo "Done. Run omatodo, or press SUPER+SHIFT+T on Omarchy."
