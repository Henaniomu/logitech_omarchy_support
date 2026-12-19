# MX Master 4: haptic feedback

English | [Українська](uk/haptic.md)

`hwd haptic` (read), `hwd haptic-play <name|id|all>` (play directly, without the daemon).

## HAPTIC (0x19b0), verified
- `fn0` capabilities: bytes 4..8 = waveform mask (u32 BE); here `0x08007fff` = 16 waveforms (ids 0x00..0x0e and 0x1b).
- `fn1` getConfig: `[enabled, level 0..100, flags]`, for example `01 3c 00` = enabled, level 60.
- `fn2` setConfig: `[enabled, level]`.
- `fn4` play: `[waveform id]`. The answer takes 15-20 ms when the mouse is awake; a sleeping mouse needs retries (up to about 2 s).
- Waveforms: sharp_state_change, damp_state_change, sharp_collision, damp_collision, subtle_collision, happy_alert, angry_alert, completed, square, wave, firework, mad, knock, jingle, ringing, whisper_collision.

## Events (`[haptic.events]`)
Event name -> waveform. Fire with `hwd event <name>` (through the socket `$XDG_RUNTIME_DIR/hw_customize.sock`) or `hwd play <waveform>`.
Storm guard: at most one vibration per 70 ms. Vibration runs as its own task and never blocks the daemon.
A mouse button can also vibrate: `on_press = { type = "haptic", waveform = "completed" }`. The radial menu vibrates on sector change and on choice.

## Omarchy integration
Omarchy notifications are handled by its own Quickshell daemon (not mako), so there is no "on notification" hook. The native event hooks used:
- `battery-low.d/50-hw-customize-haptic` -> event `warning`
- `post-update.d/50-hw-customize-haptic` -> event `success`

They are installed by `scripts/install.sh`. The script stays silent and exits 0 if `hwd` is missing or not running.
Possible additions: `post-boot.d`, `theme-set.d`; vibration for arbitrary notifications would need D-Bus watching of `org.freedesktop.Notifications`.
