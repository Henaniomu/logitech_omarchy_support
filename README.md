# hw_customize

**English** | [Українська](README.uk.md)

A small Rust replacement for [Solaar](https://github.com/pwr-Solaar/Solaar) for two Logitech devices:
the **G515 LS TKL** keyboard (Lightspeed receiver) and the **MX Master 4** mouse (Bolt receiver).
It was written for [Omarchy](https://omarchy.org/) (Arch Linux + Hyprland), where it also provides radial menus.

- **Keyboard lighting:** static colour, per-key colours, brightness, idle-off, and animated effects
  (breathe, cycle, wave, ripple) that the daemon draws itself.
- **Battery on the keys:** the keyboard charge on the digit row, the mouse charge on `F1`-`F4`.
- **Mouse buttons:** run a command, vibrate, or open a radial menu from the Gesture and Haptic-panel buttons.
- **Radial menus:** hold a button, flick towards a sector, release to choose; destructive actions ask first.
- **Haptics:** vibration feedback for events (`hwd event warning`) and for the radial menu.
- **Web UI** (`hw_customize`): a separate process, started on demand, that edits the config.
- **Light:** the daemon is one thread, about 3 MB of RAM, and idle between events. It runs as a systemd user service.

Tested on exactly the two devices above. Other Logitech HID++ 2.0 devices may be detected but are not supported.
The web UI is currently in Ukrainian only.

## Requirements

- Linux with `hidraw` and systemd (user services); Rust toolchain to build (`cargo`).
- The radial menus need the Omarchy shell (Quickshell) and Hyprland. Without them everything else still works.
- The menus call `hyprctl` (Hyprland with the Lua configuration, 0.57+, `hl.dsp.*` dispatchers), `jq` and `omarchy-shell`.

## Install

```bash
# 1. Once: access to /dev/hidraw* for your user (needs sudo)
sudo install -m644 packaging/71-logitech.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
# 2. Build, install and start (no sudo)
scripts/install.sh
```

The script installs `~/.local/bin/{hwd,hw_customize,hw-keys}`, the `hwd.service` user unit,
the Omarchy hooks (`battery-low`, `post-update`), the radial-menu shell plugin
(`~/.config/omarchy/plugins/henaniomu.radial`, enabled automatically) and a launcher entry.
Running it again updates to a new build. If the plugin files changed it restarts the Omarchy shell once.

## Web UI

```bash
hw_customize                      # http://127.0.0.1:7878, opens the browser; Ctrl-C stops it
hw_customize --port 7900 --no-open
```

It is a normal foreground process: nothing runs in the background when you close it.
The printed URL contains a one-time token (without it the server answers 401); it listens on loopback only
and checks `Host` and `Origin`. Tabs: keyboard (effect, colours, brightness, idle, per-key colours, battery gauge),
mouse (action of each button, radial menu and its vibrations), feedback (vibration level, waveform gallery, events).
"Save and apply" writes the config (keeping `config.toml.bak`) and asks the daemon to reload it; a validation
error is shown and the previous configuration stays active. Saving from the UI rewrites the file, so hand-written
comments are lost (they stay in `config.toml.bak`).

## Radial menus

Bind a button to a menu (UI: Mouse, type "Menu") or in the config:

```toml
[mouse.buttons.haptic]    # panel under the thumb
on_press = { type = "radial", menu = "actions", tick = "sharp_state_change", choose = "completed" }
[mouse.buttons.gesture]   # small buttons above the thumb
on_press = { type = "radial", menu = "switcher" }
```

Hold the button, move the mouse towards a sector, release to choose; releasing in the centre cancels.
`tick` / `choose` are the vibration waveforms when the highlighted sector changes / when one is chosen;
an empty string turns that vibration off. The cursor returns to where it was.

- **`actions`:** Copy, Paste, Cut, Select all, Clipboard history, Screenshot, Emoji, Close window.
  Copy and paste use `Ctrl+Shift+C/V` in terminals so `Ctrl+C` never kills a process. Close window asks to confirm
  (click to confirm; no answer in 5 s or `Esc` cancels).
- **`switcher`:** inner ring = workspaces 1-5 of the focused monitor's block with window counts,
  outer ring = the most recent windows with their app icons.

Menu contents live in `~/.config/omarchy/plugins/henaniomu.radial/menus.json` (the installer never overwrites it).
Details: [docs/radial-menu.md](docs/radial-menu.md).

## Configuration: `~/.config/hw_customize/config.toml`

Created on first start. After editing run `hwd reload`; on an error you get the explanation and the previous config stays.

```toml
[keyboard.lighting]
effect = "static"            # static | breathe | cycle | wave | ripple | off
color = "#ff3ea5"
# brightness = 25            # 0..100; unset = leave as is
idle_off_after_secs = 60     # lights off without activity (0 = never)
# period_ms = 3000           # 200..5000, longer = slower (breathe/cycle/wave/ripple)
# intensity = 100            # 0..100 (breathe/cycle/wave/ripple)
# saturation = 100           # 0..100 (cycle/wave/ripple)
# form = "sine"              # breathe: sine square triangle sawtooth shark_fin exponential
# direction = "right"        # wave: right left up down center_out center_in
[keyboard.lighting.keys]     # per-key colours (key names: docs/lighting.md)
# Esc = "#ff0000"

# Charge on the keys: keyboard on 1..0, mouse on F1..F4 (each key = a share of the charge)
[keyboard.battery]
# enabled = true
# keyboard_keys = ["1","2","3","4","5","6","7","8","9","0"]
# mouse_keys = ["F1","F2","F3","F4"]
# good / mid / low / charging / empty = "#rrggbb"   (above 50% / 21-50% / up to 20% / charging / empty keys)

# Buttons: gesture, haptic, smart_shift, middle, back, forward
[mouse.buttons.gesture]
on_press = { type = "command", cmd = "hyprctl dispatch workspace e+1" }
[mouse.buttons.haptic]
on_press = { type = "haptic", waveform = "completed" }   # or { type = "radial", menu = "actions" }

[haptic]
# level = 60                 # 0..100
[haptic.events]              # event name -> waveform
notification = "happy_alert"
error = "angry_alert"
success = "completed"
warning = "knock"
```

Waveforms: `sharp_state_change damp_state_change sharp_collision damp_collision subtle_collision happy_alert angry_alert completed square wave firework mad knock jingle ringing whisper_collision`.
Buttons `smart_shift`, `middle`, `back`, `forward` keep working natively until you give them an action.

## Controlling the daemon

| Action | Command |
|---|---|
| Status (devices, battery) | `systemctl --user status hwd` |
| Live logs | `journalctl --user -u hwd -f` |
| Restart | `systemctl --user restart hwd` |
| Reload config | `hwd reload` or `systemctl --user reload hwd` |
| Stop for now | `systemctl --user stop hwd` |
| Do not start at login | `systemctl --user disable hwd` |
| Start / enable again | `systemctl --user enable --now hwd` |
| One-off device listing | `hwd status` |
| Vibrate from a script | `hwd event <name>` (from `[haptic.events]`) or `hwd play <waveform>` |

Stopping the daemon in any way (stop, logout, SIGTERM) hands the keyboard lighting and the mouse buttons back to the
firmware, so the devices behave as they do out of the box. The Omarchy `battery-low` and `post-update` hooks already call
`hwd event warning` / `success`.

## Logs and resources

The daemon logs events only (connect, battery, applied settings): about 50 lines per session. A rate limit of 100 messages
per 30 s applies, and the journal size is bounded by journald (`SystemMaxUse`). More detail: `RUST_LOG=debug`.
Animated lighting sends a frame every 70 ms, which costs some keyboard battery; static lighting sends nothing.

## Troubleshooting

- **Keyboard dark or odd:** `systemctl --user restart hwd`. Emergency, without the daemon: `hwd lighting-static ffffff`, then stop the service so the firmware takes over.
- **No access to hidraw:** check the udev rule and re-plug the receiver.
- **Button does nothing:** `hwd buttons`, `hwd buttons-test`; test a command with `hwd action-test '<command>'`.
- **"another hwd is already running":** the service (or a manual `hwd run`) is already up.
- **No vibration:** the mouse must be connected; `journalctl --user -u hwd -n 30`.
- **Radial menu does not open:** `omarchy plugin list` must show `henaniomu.radial` as enabled; `omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions"}'` opens it by hand.

## Uninstall

```bash
systemctl --user disable --now hwd      # stop and remove autostart
scripts/install.sh --uninstall          # + binaries, unit, hooks, plugin, launcher entry
rm -rf ~/.config/hw_customize           # (optional) the config
sudo rm /etc/udev/rules.d/71-logitech.rules && sudo udevadm control --reload   # (optional) the permissions
```

Emergency kill: `systemctl --user kill -s KILL hwd` (the service restarts itself; `stop` it first to prevent that).

## Project layout

```
crates/hidpp      HID++ 2.0 protocol (no I/O)          crates/config   config schema, validation
crates/transport  hidraw, discovery, hotplug            crates/hwd      the daemon and its CLI
crates/web        hw_customize (axum + embedded UI)     plugin/         Omarchy shell plugin (radial menus)
packaging/        udev rule, systemd unit, hooks, icon  scripts/        install.sh, hw-keys
docs/             protocol notes, English + docs/uk
```

Documentation: [protocol](docs/protocol.md), [lighting](docs/lighting.md), [buttons](docs/buttons.md),
[radial menu](docs/radial-menu.md), [haptics](docs/haptic.md), [service](docs/service.md).
Development: `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
`hwd fx-test` and `hwd fx-probe` are diagnostics that write to the keyboard (stop the service first).

## License

[MIT](LICENSE).

## Roadmap

Not done: macros and per-application profiles, a package for the Arch User Repository, an English web UI,
editing radial-menu items in the web UI.
