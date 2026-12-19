#!/bin/bash
# Install hw_customize for the current user. Never uses sudo; it only tells you what is missing.
#   scripts/install.sh              build, install binary + service + Omarchy hooks, enable and start
#   scripts/install.sh --uninstall  stop and remove all of it (your config is kept)
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="$HOME/.local/bin/hwd"
WEB_BIN="$HOME/.local/bin/hw_customize"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT="$UNIT_DIR/hwd.service"
HOOKS=(battery-low post-update)
HOOK_NAME=50-hw-customize-haptic
HOOK_DIR="$HOME/.config/omarchy/hooks"
PLUGIN_ID=henaniomu.radial
PLUGIN_DIR="$HOME/.config/omarchy/plugins/$PLUGIN_ID"

if [[ "${1:-}" == "--uninstall" ]]; then
  systemctl --user disable --now hwd.service 2>/dev/null || true
  rm -f "$UNIT" "$BIN" "$WEB_BIN"
  for h in "${HOOKS[@]}"; do rm -f "$HOOK_DIR/$h.d/$HOOK_NAME"; done
  if command -v omarchy >/dev/null; then
    omarchy plugin disable "$PLUGIN_ID" 2>/dev/null || true
  fi
  rm -rf "$PLUGIN_DIR" "$HOME/.local/bin/hw-keys"
  command -v omarchy >/dev/null && omarchy tui remove "hw_customize" 2>/dev/null || true
  rm -f "$HOME/.local/share/applications/hw_customize.desktop" "$HOME/.local/share/icons/hicolor/256x256/apps/hw-customize.svg"
  systemctl --user daemon-reload
  echo "Removed. Config kept: ~/.config/hw_customize/ (udev rule /etc/udev/rules.d/71-logitech.rules is also kept)."
  exit 0
fi

# The daemon needs read/write access to /dev/hidraw*, granted by this udev rule.
if [[ ! -f /etc/udev/rules.d/71-logitech.rules ]]; then
  echo "Missing udev rule. Run once:"
  echo "  sudo install -m644 packaging/71-logitech.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw"
  exit 1
fi

# A manually started daemon would block the service (single-instance guard).
if [[ -S "${XDG_RUNTIME_DIR:-/run/user/$UID}/hw_customize.sock" ]] && ! systemctl --user is-active --quiet hwd.service; then
  echo "A daemon is already running outside systemd. Stop it (Ctrl-C in its terminal) and run this again."
  exit 1
fi

cargo build --release
systemctl --user stop hwd.service 2>/dev/null || true
install -Dm755 target/release/hwd "$BIN"
install -Dm755 target/release/hw_customize "$WEB_BIN"
install -Dm644 packaging/hwd.service "$UNIT"
for h in "${HOOKS[@]}"; do
  install -Dm755 packaging/omarchy-hooks/$HOOK_NAME "$HOOK_DIR/$h.d/$HOOK_NAME"
done
# Radial-menu plugin for the Omarchy shell + the helper it calls. The shell does not pick up
# changed QML on the fly, so it is restarted when (and only when) the plugin files changed.
install -Dm755 scripts/hw-keys "$HOME/.local/bin/hw-keys"
if command -v omarchy >/dev/null; then
  changed=0
  if [[ -d $PLUGIN_DIR ]] && diff -rq plugin/$PLUGIN_ID "$PLUGIN_DIR" >/dev/null 2>&1; then :; else changed=1; fi
  if (( changed )); then
    # menus.json is the user's to edit: keep an existing one.
    if [[ -f $PLUGIN_DIR/menus.json ]]; then cp "$PLUGIN_DIR/menus.json" "$PLUGIN_DIR/../.menus.json.keep"; fi
    mkdir -p "$PLUGIN_DIR"
    cp -r plugin/$PLUGIN_ID/. "$PLUGIN_DIR/"
    if [[ -f $PLUGIN_DIR/../.menus.json.keep ]]; then mv "$PLUGIN_DIR/../.menus.json.keep" "$PLUGIN_DIR/menus.json"; fi
    omarchy plugin enable "$PLUGIN_ID" >/dev/null 2>&1 || true
    omarchy restart shell >/dev/null 2>&1 || true
  fi
fi

# Launcher entry (a floating terminal window running the web UI; closing it stops the server).
if command -v omarchy >/dev/null; then
  omarchy tui install "hw_customize" "$WEB_BIN" float "$PWD/packaging/hw_customize.svg" >/dev/null
fi
systemctl --user daemon-reload
systemctl --user enable --now hwd.service
sleep 2
systemctl --user --no-pager status hwd.service | head -12
