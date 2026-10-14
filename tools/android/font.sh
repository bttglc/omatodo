#!/usr/bin/env bash
# Makes the phone's font: Omarchy's JetBrains Mono Nerd Font (Mono), Regular and Bold, cut down to
# Latin, punctuation, box drawing and the glyphs omatodo draws (`src/ui/icons.rs`, `Look.kt`).
# Downloads the Nerd Fonts release once; needs uv (for fonttools). Other scripts and emoji are left
# to the phone's own fonts.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
version=v3.4.0
out="$root/android/app/src/main/res/font"
work="$(mktemp -d)"
trap 'command rm -rf "$work"' EXIT

curl -fsSL -o "$work/JetBrainsMono.tar.xz" \
  "https://github.com/ryanoasis/nerd-fonts/releases/download/$version/JetBrainsMono.tar.xz"
tar -xJf "$work/JetBrainsMono.tar.xz" -C "$work"

# Latin, punctuation (› …), arrows, math (⋮), box drawing and blocks (─ ▌), and the Nerd glyphs:
# lists, checkboxes, progress, area, notes, flag, bell, repeat, checklist, back.
unicodes="U+0020-007E,U+00A0-017F,U+2000-206F,U+2190-21FF,U+2200-22FF,U+2500-259F"
unicodes+=",U+F01C,U+F005,U+F073,U+F24D,U+F187,U+F14A,U+F1F8"
unicodes+=",U+F096,U+F046,U+F147,U+F10C,U+F042,U+F058"
unicodes+=",U+F1B2,U+F0F6,U+F024,U+F0F3,U+F01E,U+F0AE,U+F053"

mkdir -p "$out" "$root/android/fonts"
for style in Regular:omatodo_mono Bold:omatodo_mono_bold; do
  uvx --from fonttools pyftsubset "$work/JetBrainsMonoNerdFontMono-${style%%:*}.ttf" \
    --unicodes="$unicodes" --layout-features='*' --output-file="$out/${style##*:}.ttf"
done
command cp -f "$work/OFL.txt" "$root/android/fonts/OFL.txt"
ls -l "$out"
