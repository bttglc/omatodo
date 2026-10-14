# Source over SSH in the Omarchy VM before running omatodo, omarchy-* commands or the e2e tools:
# it loads the graphical session's environment (Wayland, Hyprland, Omarchy paths) and the user's
# bin folders, which a plain SSH shell doesn't have.
#
#   source tools/e2e/env.sh; eval "$(mise env -s bash)"; export CARGO_TARGET_DIR=$HOME/.cache/omatodo-target
set -a
eval "$(systemctl --user show-environment | grep -E "^(WAYLAND_DISPLAY|XDG_RUNTIME_DIR|OMARCHY_PATH|HYPRLAND_INSTANCE_SIGNATURE|PATH)=")"
set +a
export PATH=$HOME/.local/bin:$HOME/.local/share/omarchy/bin:$PATH
