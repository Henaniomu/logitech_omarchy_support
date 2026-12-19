# G515 LS TKL: lighting

English | [Українська](uk/lighting.md)

Protocol source: Solaar (`hidpp20.py`, `settings_templates.py`, `rgb_power.py`), verified on the real keyboard.

## What the device reports (`hwd lighting`, read-only)
- RGB_EFFECTS `0x8071`: **one zone** (location 1), capabilities `0x0026`. The state is **not readable**, so the host keeps it.
- Zone 0 effects: `[0]` Disabled `0x00`, `[1]` Static `0x01`, `[2]` Breathe `0x0A`, `[3]` Cycle `0x15`, `[4]` Wave `0x16`, `[5]` Ripple `0x17`.
- BRIGHTNESS_CONTROL `0x8040`: range 0..100, 5 steps, no separate on/off switch.
- PROFILE_MANAGEMENT `0x8101` and PER_KEY_LIGHTING_V2 `0x8081` are present.

## Write sequence (verified)
1. **Claim:** PROFILE_MANAGEMENT fn6 `[05]`, then RGB_EFFECTS fn5 `[01 03 04]` (SetSWControl: mode 3, flag NVCONFIG). The state then reads `00 03 04 00`.
2. **Zone effect:** RGB_EFFECTS fn1 `[zone, effect_index, 10 parameter bytes, 01]`. Static parameters: `[R G B 02 ...]`.
3. **Brightness:** BRIGHTNESS fn2 `[u16 BE]`.
4. **Per-key:** PER_KEY fn1 `[key_id R G B]` x up to 4; fn5 `[first_id last_id R G B]` fills a range; fn6 `[R G B id...]` up to 13 keys of one colour; fn7 `[00 x5]` commits the frame. Per-key colours can not be read back.
5. **Release:** RGB_EFFECTS fn5 `[01 00 00]`, PROFILE_MANAGEMENT fn6 `[03]`. The keyboard returns to its onboard profile.

## Animated effects are drawn by the daemon
The firmware accepts Breathe, Cycle, Wave and Ripple commands without any error, but **shows nothing for them while the host owns
the LEDs** (the backlight simply goes dark). This was checked with raw byte probes (`hwd fx-probe`): different parameter values, claim flags,
persist byte, and released/claimed state all gave the same result. Only Static plus the per-key layer is visible.

So for these four effects the daemon sets Static black as the base and draws every frame itself (`crates/hwd/src/anim.rs`):
a frame is a list of colour groups, sent as `PER_KEY fn6` messages (13 keys each) plus one `fn7` commit, every 70 ms.
Colours are quantised to 32 levels so a frame stays within a handful of messages. Breathe uses the configured waveform, intensity and period;
Cycle changes one hue over all keys; Wave offsets the hue by key position along the chosen direction; Ripple sends a ring from the centre
(it does not react to key presses, which the firmware version did). Keys with a per-key colour and the battery gauge are left untouched.
Animation runs only while the keyboard is online and not idle.

Parameter layouts of the firmware effects (Solaar `LEDEffects`), kept for reference: Static `R G B 02`; Breathe `R G B`, period u16 (bytes 3-4), form (5), intensity (6);
Cycle saturation (1), period (6-7), intensity (8); Wave the same plus direction (9); Ripple `R G B`, saturation (3), period (6-7, 100 ms steps).

## Idle and sleep
- While we hold the LEDs the firmware does not dim them; it only sends `RGB_EFFECTS` fn1 events (`[0]` = idle, otherwise user activity, in bursts).
- The idle timer is read with `fn7 [00]` (reply `.. idle_hi idle_lo sleep_hi sleep_lo`, here 60 s / 300 s) and written with `fn7 [01 00 00 idle_hi idle_lo sleep_hi sleep_lo]`.
- On idle: `fn5 [01 03 02]` (firmware watches for activity) and a black fill. On activity: `fn5 [01 03 04]` and repaint. Config: `idle_off_after_secs` (60 by default, 0 = never).
- The lighting survives power cycles and sleep: the firmware's reconfigure request triggers a repaint.

## Key map
The 88 keys of the ISO G515 LS TKL match the table in `crates/hidpp/src/keymap.rs` (confirmed on hardware, `hwd perkey-map`).
Key ids >= 153 (media keys, Logo) are rejected by the keyboard (HID++ error 0x02) and are not part of the map. Names used in the config: `Esc`, `F1`..`F12`, `1`..`0`, `A`..`Z`, and so on (see `keymap.rs`).

## Battery on the keys
`[keyboard.battery]`: the keyboard on digits 1..0, the mouse on F1..F4. A key is filled when the charge covers its share; the boundary key is blended with the
empty colour. Up to 20 % red, up to 50 % yellow, otherwise green; blue while charging; an offline device is shown empty. Updated on every battery event and every 2 minutes.

## Lessons
- After release the keyboard goes back to its **onboard profile**; test colours never overwrite it, and the persist byte of fn1 does not store anything.
  So the daemon holds control while it runs, re-claims and repaints on every `on_device_ready` (sleep, reconnect), and releases on exit.
- Write-only test commands (`fx-test`, `fx-probe`, `lighting-static`) are diagnostics; nothing needs saving before them because release restores the profile.
