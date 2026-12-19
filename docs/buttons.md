# MX Master 4: buttons

English | [Українська](uk/buttons.md)

`hwd buttons` (read) and `hwd buttons-test` (temporary divert, removed on exit).

## Physical buttons and CIDs
| CID | Button | Diverted |
|---|---|---|
| `0x0050` / `0x0051` | Left / Right | no |
| `0x0052` | Middle (wheel click) | yes |
| `0x0053` / `0x0056` | Back / Forward (side) | yes |
| `0x00c3` | Gesture: small buttons above the thumb | yes (did nothing before) |
| `0x00c4` | Smart Shift (top button, changes wheel mode) | yes, but it **works by itself; not touched** |
| `0x01a0` | Haptic: large panel under the thumb | yes (did nothing before) |
| `0x00d7` | Virtual Gesture (internal, not physical) | yes, rawXY |

## REPROG_CONTROLS_V4 (0x1b04, v6)
- `fn0` getControlCount, `fn1 [i]` getControlInfo, `fn2 [cid]` getCidReporting.
- `fn3 [cid_hi cid_lo flags 00 00]` setCidReporting: flags `0x03` = divert on, `0x02` = divert off (valid bit = 0x02).
- Press event: `REPROG` feature, **function 0**, parameters = up to 4 currently pressed CIDs (u16 BE, zeros = empty). An empty list = everything released.
- The divert is temporary: it resets when the mouse powers off, so it is set again on every `on_device_ready`.

## In the daemon
- Config: `[mouse.buttons.<name>] on_press = ...` with `type = "command"`, `"haptic"` or `"radial"`. Names: `gesture`, `haptic`, `smart_shift`, `middle`, `back`, `forward`.
- A button is diverted only if it has an action; with no entry the mouse behaves as before. On exit (Ctrl-C / SIGTERM) the diverts are returned to the mouse.
- Presses and releases are found by comparing the list of held CIDs with the previous one. `radial` opens its menu on press and chooses on release.
- A command runs as `sh -c` for the daemon's user, in a transient systemd unit (`systemd-run --user --slice=app.slice`), so restarting `hwd` does not kill it.
  `HYPRLAND_INSTANCE_SIGNATURE` is detected from `$XDG_RUNTIME_DIR/hypr/` at every run. Test with `hwd action-test '<command>'`.
- Hardware check: 4 Haptic and 4 Gesture presses produced exactly 8 command runs, with no misses or duplicates.
