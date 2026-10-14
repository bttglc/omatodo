#!/usr/bin/env bash
# Makes the README's demo: records the real window through scripted sessions (src/demo.rs), then
# renders the video (render.py). Needs Python 3.11+ with Pillow, and ffmpeg.
#   tools/demo/make.sh            → docs/media/demo.mp4 and docs/media/demo.gif
set -euo pipefail
cd "$(dirname "$0")/../.."
frames=$(mktemp -t omatodo-demo-XXXXXX)
trap 'rm -f "$frames"' EXIT
OMATODO_DEMO_FRAMES="$frames" cargo test --quiet --lib record_demo_frames -- --ignored >/dev/null
mkdir -p docs/media
python3 tools/demo/render.py "$frames" docs/media/demo.mp4
python3 tools/demo/render.py "$frames" docs/media/demo.gif --fps 12 --width 960
ls -lh docs/media/demo.mp4 docs/media/demo.gif
