#!/usr/bin/env bash
# Build omagtd and wire it into Omarchy: app launcher entry, SUPER+SHIFT+T, floating window.
# Safe to run again (updates in place). Undo with ./uninstall.sh.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: ./install.sh [--no-bind] [--no-build]

  --no-bind   Don't add the SUPER+SHIFT+T binding and floating-window rule to Hyprland
  --no-build  Install the existing build (target/release/omagtd, or under $CARGO_TARGET_DIR)
EOF
}

bind=1
build=1
for arg in "$@"; do
  case $arg in
    --no-bind) bind=0 ;;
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
binary="$bin_dir/omagtd"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
icon_sizes=(16 32 48 64 128 256)

if (( build )); then
  if ! command -v cargo >/dev/null; then
    echo "cargo not found. On Omarchy: sudo pacman -S --needed rust" >&2
    exit 1
  fi
  echo "Building omagtd…"
  cargo build --release --locked --quiet
fi

install -d "$bin_dir"
install -m 755 "$target_dir/release/omagtd" "$binary"
echo "Installed $binary"

if [[ $(uname -s) == Linux ]]; then
  install -d "$data_home/icons/hicolor/scalable/apps" "$data_home/applications"
  install -m 644 "$root/packaging/omagtd.svg" "$data_home/icons/hicolor/scalable/apps/omagtd.svg"
  # Pixel art stays sharp only at whole pixels per cell, so the common sizes ship as PNGs too.
  for size in "${icon_sizes[@]}"; do
    install -D -m 644 "$root/packaging/icons/omagtd-$size.png" "$data_home/icons/hicolor/${size}x${size}/apps/omagtd.png"
  done
  if command -v omarchy-launch-or-focus-tui >/dev/null; then
    exec_line="Exec=omarchy-launch-or-focus-tui $binary"
    terminal=false
  else
    exec_line="Exec=$binary"
    terminal=true
  fi
  sed -e "s|^Exec=.*|$exec_line|" -e "s|^Terminal=.*|Terminal=$terminal|" \
    "$root/packaging/omagtd.desktop" >"$data_home/applications/omagtd.desktop"
  gtk-update-icon-cache -q "$data_home/icons/hicolor" 2>/dev/null || true
  echo "Added omagtd to the app launcher"
fi

if [[ $(uname -s) == Linux ]] && command -v systemctl >/dev/null; then
  units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
  install -d "$units"
  install -m 644 "$root/packaging/omagtd-notify.timer" "$units/"
  # The unit names the installed binary, which may live under $XDG_BIN_HOME.
  sed "s|^ExecStart=.*|ExecStart=$binary notify|" "$root/packaging/omagtd-notify.service" >"$units/omagtd-notify.service"
  if systemctl --user daemon-reload 2>/dev/null && systemctl --user enable --now omagtd-notify.timer >/dev/null 2>&1; then
    echo "Reminders on (systemd timer omagtd-notify)"
  else
    echo "Installed the reminder timer; enable it with: systemctl --user enable --now omagtd-notify.timer"
  fi
fi

if (( bind )) && [[ -f $hypr_dir/hyprland.lua ]]; then
  put_block "$hypr_dir/bindings.lua" \
    "o.bind(\"SUPER + SHIFT + T\", \"omagtd\", { tui = \"$binary\", focus = true })
o.bind(\"SUPER + ALT + T\", \"omagtd quick entry\", { launch = \"omarchy-launch-tui --app-id=org.omarchy.omagtd-quick $binary quick\" })"
  put_block "$hypr_dir/hyprland.lua" \
    'o.window("^org\\.omarchy\\.omagtd$", { tag = "+floating-window" })
o.window("^org\\.omarchy\\.omagtd-quick$", { float = true })
o.window("^org\\.omarchy\\.omagtd-quick$", { center = true })
o.window("^org\\.omarchy\\.omagtd-quick$", { size = { 720, 120 } })'
  if command -v hyprctl >/dev/null; then
    hyprctl reload >/dev/null 2>&1 || true
  fi
  echo "Bound SUPER+SHIFT+T (omagtd) and SUPER+ALT+T (quick entry)"
elif (( bind )); then
  echo "No Omarchy Hyprland config found; skipped the keybinding"
fi

echo "Done. Run omagtd, or press SUPER+SHIFT+T on Omarchy."
