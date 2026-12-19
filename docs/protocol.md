# Protocol notes: devices and feature tables

English | [Українська](uk/protocol.md)

Read from the real hardware (read-only probe, `docs/dev/probe_phase0.py`).

## Topology
| Device | Receiver | HID++ interface | Device index | HID++ |
|---|---|---|---|---|
| G515 LS TKL | Lightspeed `046d:c547` | the receiver's interface 2 (a `hidraw` node; a virtual DJ node duplicates it and is ignored) | **1** | 4.2 |
| MX Master 4 | Bolt `046d:c548` | the receiver's interface 2 | **2** | 4.5 |

`hidraw` numbers are not stable: devices are found by `HID_ID` and interface, never by number.
The Bolt receiver answers with HID++ 1.0 errors: `8` = unknown device, `9` = resource error (empty slot).

## Behaviour
- **A sleeping mouse** times out on the first request after idling and answers the second one. Use a retry with a pause, not "device gone".
- The probe only reads (IRoot, IFeatureSet, getStatus, getControlInfo).

## G515 LS TKL: feature table (34 features)
Key ones: `0x1004` UNIFIED_BATTERY (v5), `0x8071` RGB_EFFECTS (v4), `0x8081` PER_KEY_LIGHTING_V2, `0x8040` BRIGHTNESS_CONTROL,
`0x8101` PROFILE_MANAGEMENT, `0x1d4b` wireless status. `0x1b04` is absent: the keyboard's keys cannot be remapped through REPROG.
Battery: `getStatus` -> `53 08 00 00` = 83 %, not charging.

## MX Master 4: feature table (46 features)
Key ones: `0x1004` battery, **`0x1b04` REPROG_CONTROLS_V4 (v6)**, **`0x19b0` haptic**, `0x2111` SmartShift, `0x2121` hi-res wheel,
`0x2150/0x2250/0x2251/0x2201` wheel, thumb wheel, DPI.
Battery: `55 08 00 00` = 85 %.

### Controls (REPROG_CONTROLS_V4, 9 entries)
| # | CID | TID | flags | Meaning |
|---|---|---|---|---|
| 0 | 0x0050 | 0x0038 | 0x01 | left |
| 1 | 0x0051 | 0x0039 | 0x01 | right |
| 2 | 0x0052 | 0x003a | 0x31 | middle |
| 3 | 0x0053 | 0x003c | 0x31 | back |
| 4 | 0x0056 | 0x003e | 0x31 | forward |
| 5 | 0x00c3 | 0x009c | 0x31 | Gesture (small buttons above the thumb) |
| 6 | 0x00c4 | 0x009d | 0x31 | Smart Shift |
| 7 | 0x01a0 | 0x0109 | 0x31 | Haptic panel (under the thumb) |
| 8 | 0x00d7 | 0x00b4 | 0xa0 | virtual gesture |

`flags 0x31` = reprogrammable and divertable. Left and right are never diverted.
