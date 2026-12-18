#!/usr/bin/env bash
set -euo pipefail

if [[ $EUID -eq 0 ]]; then
  echo "Error: Run install.sh as your regular user, not with sudo." >&2
  exit 1
fi

SKIP_FN_KEYS=false
SKIP_BACKLIGHT=false
SKIP_MASK_ASUSD=false
DPCD_MODE="${DPCD_MODE:-3}"

usage() {
  cat <<'EOF'
Usage: ./install.sh [OPTIONS]

Build and install omarchy-rog (Rust daemon, Omarchy bar plugin, udev/tmpfiles
permissions, Hyprland ROG Fn-key bindings, and Zephyrus G16 OLED backlight fix).

Options:
  --skip-fn-keys       Skip installing Hyprland ROG Fn-key bindings
  --skip-backlight     Skip Intel OLED DPCD backlight modprobe fix (GU605)
  --skip-mask-asusd    Skip stopping/masking asusd.service
  --dpcd-mode N        Value for i915 enable_dpcd_backlight (default: 3)
  -h, --help           Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-fn-keys) SKIP_FN_KEYS=true; shift ;;
    --skip-backlight) SKIP_BACKLIGHT=true; shift ;;
    --skip-mask-asusd) SKIP_MASK_ASUSD=true; shift ;;
    --dpcd-mode) DPCD_MODE="${2:?Missing value for --dpcd-mode}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

REPO_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
PLUGIN_DEST="$CONFIG_HOME/omarchy/plugins/cfarfan.rog"
SERVICE_DEST="$CONFIG_HOME/systemd/user/omarchy-rog.service"
HYPR_BINDINGS="$CONFIG_HOME/hypr/bindings.lua"
MODPROBE_CONF="/etc/modprobe.d/i915-backlight.conf"
BIN_DEST="$HOME/.local/bin/omarchy-rog"

# Added with `omarchy plugin add`, this repo is itself the plugin folder. The
# shell watches that folder, so the build goes elsewhere to keep cargo's
# thousands of writes from reloading the plugin over and over.
IN_PLACE=false
TARGET_DIR="$REPO_DIR/target"
if [[ "$(realpath -m "$REPO_DIR")" == "$(realpath -m "$PLUGIN_DEST")" ]]; then
  IN_PLACE=true
  TARGET_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/omarchy-rog/target"
fi
PLUGIN_REPLACED=false

strip_block() {
  local file="$1" start_m="$2" end_m="$3"
  local tmp
  tmp="$(mktemp)"
  awk -v start="$start_m" -v end="$end_m" '
    $0 == start { skip = 1; next }
    $0 == end { skip = 0; drop_blank = 1; next }
    drop_blank && $0 == "" { drop_blank = 0; next }
    { drop_blank = 0 }
    !skip { print }
  ' "$file" > "$tmp"
  mv "$tmp" "$file"
}

echo "Building omarchy-rog (release)..."
cargo build --release --manifest-path "$REPO_DIR/Cargo.toml" --target-dir "$TARGET_DIR"

echo "Installing binary and prompt helper..."
install -Dm755 "$TARGET_DIR/release/omarchy-rog" "$BIN_DEST"
install -Dm755 "$REPO_DIR/gui/omarchy-rog-prompt" "$HOME/.local/bin/omarchy-rog-prompt"

if [[ "$IN_PLACE" == true ]]; then
  echo "Omarchy shell plugin already in place at $PLUGIN_DEST."
elif [[ -d "$PLUGIN_DEST/.git" ]]; then
  # A checkout made by `omarchy plugin add` is not ours to overwrite.
  echo "Leaving the git-managed plugin at $PLUGIN_DEST alone (update it with: omarchy plugin update cfarfan.rog)."
else
  echo "Installing Omarchy shell plugin to $PLUGIN_DEST..."
  [[ -d "$PLUGIN_DEST" ]] && PLUGIN_REPLACED=true
  rm -rf "$PLUGIN_DEST"
  mkdir -p "$PLUGIN_DEST"
  cp -r "$REPO_DIR/manifest.json" "$REPO_DIR/BarWidget.qml" "$REPO_DIR/i18n" "$PLUGIN_DEST/"
fi

if [[ "$SKIP_MASK_ASUSD" == false ]] && systemctl list-unit-files asusd.service >/dev/null 2>&1; then
  echo "Stopping and masking conflicting asusd.service / asus-shutdown.service..."
  sudo systemctl stop asusd.service asus-shutdown.service 2>/dev/null || true
  sudo systemctl mask asusd.service asus-shutdown.service 2>/dev/null || true
fi

echo "Installing udev rules and tmpfiles permissions for ASUS ROG HID & sysfs..."
# Remove legacy standalone Aura LampArray unlock (now built directly into omarchy-rog)
sudo rm -f /etc/udev/rules.d/99-asus-rog-aura-unlock.rules /usr/local/bin/asus-rog-aura-unlock
sudo install -Dm644 "$REPO_DIR/udev/60-omarchy-rog.rules" /etc/udev/rules.d/60-omarchy-rog.rules
sudo install -Dm644 "$REPO_DIR/tmpfiles/omarchy-rog.conf" /etc/tmpfiles.d/omarchy-rog.conf
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw
sudo systemd-tmpfiles --create /etc/tmpfiles.d/omarchy-rog.conf

if [[ "$SKIP_FN_KEYS" == false ]]; then
  echo "Configuring Hyprland ASUS ROG Fn-key bindings in $HYPR_BINDINGS..."
  mkdir -p "$(dirname "$HYPR_BINDINGS")"
  if [[ -f "$HYPR_BINDINGS" ]]; then
    cp "$HYPR_BINDINGS" "${HYPR_BINDINGS}.bak.$(date +%s)"
    strip_block "$HYPR_BINDINGS" "-- BEGIN omarchy-scripts: fix-asus-rog-g16" "-- END omarchy-scripts: fix-asus-rog-g16"
    strip_block "$HYPR_BINDINGS" "-- BEGIN omarchy-rog" "-- END omarchy-rog"
  else
    touch "$HYPR_BINDINGS"
  fi

  cat >> "$HYPR_BINDINGS" <<'EOF'

-- BEGIN omarchy-rog
-- ASUS ROG Fn keys (managed by omarchy-rog)
o.rebind("SUPER + SHIFT + S", "Screenshot", "omarchy-capture-screenshot")
o.bind("XF86SelectiveScreenshot", "Screenshot", "omarchy-capture-screenshot")
o.bind("ALT + XF86SelectiveScreenshot", "Screenrecording", "omarchy-capture-screenrecording --stop-recording || omarchy-menu toggle trigger.capture.screenrecord")
o.bind("SUPER + CTRL + XF86SelectiveScreenshot", "Extract text (OCR) from screenshot", "omarchy-capture-text")
o.bind("XF86Launch3", "Next Aura RGB mode", "omarchy-rog next-aura --notify", { locked = true })
o.bind("SHIFT + XF86Launch3", "Previous Aura RGB mode", "omarchy-rog prev-aura --notify", { locked = true })
o.bind("XF86Launch4", "Cycle thermal profile", "omarchy-rog next-perf --notify", { locked = true })
o.bind("XF86Launch1", "ASUS ROG Control", "omarchy-rog toggle-popup")
-- END omarchy-rog
EOF

  if command -v hyprctl >/dev/null 2>&1 && [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
    hyprctl reload >/dev/null
  fi
fi

BOARD_NAME="$(cat /sys/class/dmi/id/board_name 2>/dev/null || true)"
if [[ "$SKIP_BACKLIGHT" == false && "$BOARD_NAME" == GU605* ]]; then
  desired_conf="# ASUS ROG Zephyrus G16 (GU605) OLED: force Intel HDR/DPCD backlight interface
options i915 enable_dpcd_backlight=$DPCD_MODE"
  if [[ -f "$MODPROBE_CONF" && "$(<"$MODPROBE_CONF")" == "$desired_conf" ]]; then
    echo "$MODPROBE_CONF already matches (enable_dpcd_backlight=$DPCD_MODE); skipping boot rebuild."
  else
    printf '%s\n' "$desired_conf" | sudo install -Dm644 /dev/stdin "$MODPROBE_CONF"
    echo "Wrote $MODPROBE_CONF (enable_dpcd_backlight=$DPCD_MODE)"
    if command -v omarchy-boot-rebuild >/dev/null 2>&1; then
      echo "Rebuilding boot image (omarchy-boot-rebuild)..."
      sudo omarchy-boot-rebuild
    fi
    echo "Reboot for the OLED backlight fix to take effect."
  fi
fi

echo "Installing systemd user service to $SERVICE_DEST..."
install -Dm644 "$REPO_DIR/systemd/omarchy-rog.service" "$SERVICE_DEST"
systemctl --user daemon-reload
systemctl --user enable omarchy-rog.service
# restart (not just start) so an already-running daemon picks up the new binary
systemctl --user restart omarchy-rog.service

if command -v omarchy >/dev/null 2>&1; then
  omarchy plugin validate "$PLUGIN_DEST"
  omarchy bar put cfarfan.rog --section right || true

  # A running shell keeps the widget code it already loaded, so a replaced
  # plugin needs a shell restart (the bar blinks for a moment).
  if [[ "$PLUGIN_REPLACED" == true ]] && command -v omarchy-restart-shell >/dev/null 2>&1; then
    echo "Restarting the Omarchy shell to load the updated widget..."
    omarchy-restart-shell >/dev/null 2>&1 || echo "Could not restart the shell; run omarchy-restart-shell yourself." >&2
  fi
fi

echo "Done! Config lives at ~/.config/omarchy-rog/config.toml"
