//! G515 LS TKL lighting control (RGB_EFFECTS 0x8071, PER_KEY_LIGHTING_V2
//! 0x8081, BRIGHTNESS_CONTROL 0x8040, PROFILE_MANAGEMENT 0x8101).
//!
//! Protocol as verified on hardware, see docs/lighting.md.

use crate::anim;
use config::{Color, Effect, Lighting};
use hidpp::feature::{BRIGHTNESS, PER_KEY_LIGHTING, PROFILE_MANAGEMENT, RGB_EFFECTS};
use hidpp::keymap;
use hidpp::lighting::{EffectInfo, ZoneInfo};
use std::sync::atomic::{AtomicU8, Ordering};

/// Colours for keys that show the battery charge (key name, colour).
pub type Overlay = [(String, Color)];
use tracing::warn;
use transport::{Device, Error};

/// RGB_EFFECTS effect ids (layouts of the parameter bytes follow Solaar's table).
const EFFECT_STATIC: u16 = 0x0001;
const EFFECT_BREATHE: u16 = 0x000A;
const EFFECT_CYCLE: u16 = 0x0015;
const EFFECT_WAVE: u16 = 0x0016;
const EFFECT_RIPPLE: u16 = 0x0017;
/// Range of key ids covering every key (see hidpp::keymap).
const FIRST_KEY_ID: u8 = 1;
const LAST_KEY_ID: u8 = 111;
const UNKNOWN: u8 = 0xFF;
/// Zone-0 index of each effect id (< 0x20), looked up once; same on every unit of this model.
static EFFECT_INDEX: [AtomicU8; 0x20] = [const { AtomicU8::new(UNKNOWN) }; 0x20];
/// SetSWControl flags: firmware watches for idleness / for activity.
const FLAG_NVCONFIG: u8 = 0x04;
const FLAG_POWER: u8 = 0x02;
/// SetSWControl mode byte when we own the LEDs.
const SW_MODE_OURS: u8 = 0x03;

pub fn has_lighting(d: &Device) -> bool {
    d.features.index_of(RGB_EFFECTS).is_some() && d.features.index_of(PER_KEY_LIGHTING).is_some()
}

/// Take control of the LEDs from the keyboard firmware.
pub async fn claim(d: &Device) -> Result<(), Error> {
    d.call(PROFILE_MANAGEMENT, 6, &[0x05]).await?;
    d.call(RGB_EFFECTS, 5, &[0x01, SW_MODE_OURS, FLAG_NVCONFIG])
        .await?;
    Ok(())
}

/// Hand the LEDs back to the firmware (its onboard profile takes over).
pub async fn release(d: &Device) -> Result<(), Error> {
    let a = d.call(RGB_EFFECTS, 5, &[0x01, 0x00, 0x00]).await;
    let b = d.call(PROFILE_MANAGEMENT, 6, &[0x03]).await;
    a?;
    b?;
    Ok(())
}

/// Do we currently own the LEDs? (False after a power cycle / firmware takeover.)
pub async fn is_claimed(d: &Device) -> Result<bool, Error> {
    let p = d.call(RGB_EFFECTS, 5, &[]).await?;
    Ok(p.get(1) == Some(&SW_MODE_OURS))
}

/// Index of an effect (by id) within zone 0.
async fn effect_index(d: &Device, id: u16) -> Result<u8, Error> {
    let zone = d.call(RGB_EFFECTS, 0, &[0, 0xFF, 0x00]).await?;
    let count = ZoneInfo::parse(&zone).map_or(0, |z| z.effect_count);
    for e in 0..count {
        let raw = d.call(RGB_EFFECTS, 0, &[0, e, 0x00]).await?;
        if EffectInfo::parse(&raw).is_some_and(|i| i.id == id) {
            return Ok(e);
        }
    }
    Err(Error::Unsupported)
}

/// Claim the LEDs, set the idle timer and paint the configured lighting.
pub async fn apply(d: &Device, l: &Lighting, overlay: &Overlay) -> Result<(), Error> {
    claim(d).await?;
    if l.idle_off_after_secs > 0 {
        set_idle_timer(d, l.idle_off_after_secs).await?;
    }
    paint(d, l, overlay, false).await
}

/// Keyboard woke from idle: firmware is told to watch for idleness again, then repaint.
pub async fn wake(d: &Device, l: &Lighting, overlay: &Overlay) -> Result<(), Error> {
    d.call(RGB_EFFECTS, 5, &[0x01, SW_MODE_OURS, FLAG_NVCONFIG])
        .await?;
    paint(d, l, overlay, false).await
}

/// Idle: switch the firmware to watching for activity and turn the LEDs off.
pub async fn enter_idle(d: &Device, l: &Lighting) -> Result<(), Error> {
    d.call(RGB_EFFECTS, 5, &[0x01, SW_MODE_OURS, FLAG_POWER])
        .await?;
    paint(d, l, &[], true).await
}

/// Set the firmware's idle timer (seconds), keeping its sleep timer.
/// fn7 get -> [.., idle_hi, idle_lo, sleep_hi, sleep_lo]; fn7 set uses prefix [01 00 00].
async fn set_idle_timer(d: &Device, secs: u16) -> Result<(), Error> {
    let cur = d.call(RGB_EFFECTS, 7, &[0x00]).await?;
    let sleep = [
        cur.get(5).copied().unwrap_or(0x01),
        cur.get(6).copied().unwrap_or(0x2c),
    ];
    let [hi, lo] = secs.to_be_bytes();
    d.call(
        RGB_EFFECTS,
        7,
        &[0x01, 0x00, 0x00, hi, lo, sleep[0], sleep[1]],
    )
    .await?;
    Ok(())
}

/// Is this RGB_EFFECTS event an activity change? Some(true) = idle, Some(false) = active again.
pub fn parse_activity(func: u8, params: &[u8]) -> Option<bool> {
    (func == 1).then(|| params.first().copied().unwrap_or(0xFF) == 0)
}

/// The 10 parameter bytes of a zone effect, plus the effect id (pure; unit-tested).
fn effect_params(l: &Lighting, dark: bool) -> (u16, [u8; 10]) {
    let [r, g, b] = l.color.0;
    let pct = |v: u8| (u16::from(v.min(100)) * 255 / 100) as u8;
    let mut p = [0u8; 10];
    let effect = if dark { Effect::Off } else { l.effect };
    let id = match effect {
        Effect::Off => {
            p[3] = 0x02; // static black, no ramp
            EFFECT_STATIC
        }
        Effect::Static => {
            p[..4].copy_from_slice(&[r, g, b, 0x02]);
            EFFECT_STATIC
        }
        Effect::Breathe => {
            p[..3].copy_from_slice(&[r, g, b]);
            p[3..5].copy_from_slice(&l.period_ms.unwrap_or(5000).to_be_bytes());
            p[5] = l.form.code();
            p[6] = l.intensity.min(100);
            EFFECT_BREATHE
        }
        Effect::Cycle | Effect::Wave => {
            p[1] = pct(l.saturation);
            p[6..8].copy_from_slice(&l.period_ms.unwrap_or(5000).to_be_bytes());
            p[8] = l.intensity.min(100);
            if effect == Effect::Wave {
                p[9] = l.direction.code();
                EFFECT_WAVE
            } else {
                EFFECT_CYCLE
            }
        }
        Effect::Ripple => {
            p[..3].copy_from_slice(&[r, g, b]);
            p[3] = pct(l.saturation);
            // The ripple period is counted in 100 ms steps (2..=200).
            let steps = (l.period_ms.unwrap_or(2000) / 100).clamp(2, 200);
            p[6..8].copy_from_slice(&steps.to_be_bytes());
            EFFECT_RIPPLE
        }
    };
    (id, p)
}

/// Send the zone effect only (no per-key writes). Returns the effect id and parameter bytes.
pub async fn send_effect(d: &Device, l: &Lighting, dark: bool) -> Result<(u16, [u8; 10]), Error> {
    let (id, params) = effect_params(l, dark);
    let idx = effect_index_cached(d, id).await?;
    // [zone, effect index, 10 parameter bytes, persist flag]
    let mut cmd = vec![0u8, idx];
    cmd.extend_from_slice(&params);
    cmd.push(0x01);
    d.call(RGB_EFFECTS, 1, &cmd).await?;
    Ok((id, params))
}

/// Fill every key with one colour in the per-key layer and commit.
pub async fn flood(d: &Device, rgb: [u8; 3]) -> Result<(), Error> {
    d.call(
        PER_KEY_LIGHTING,
        5,
        &[FIRST_KEY_ID, LAST_KEY_ID, rgb[0], rgb[1], rgb[2]],
    )
    .await?;
    d.call(PER_KEY_LIGHTING, 7, &[0; 5]).await?;
    Ok(())
}

/// Write per-key colours (four `[id, R, G, B]` entries per request); does not commit.
async fn write_keys(d: &Device, keys: &[(String, Color)]) -> Result<(), Error> {
    let mut entries: Vec<u8> = Vec::new();
    for (name, color) in keys {
        let Some(key) = keymap::by_name(name) else {
            warn!(key = %name, "unknown key name; ignored");
            continue;
        };
        entries.extend_from_slice(&[key.id, color.0[0], color.0[1], color.0[2]]);
        if entries.len() == 16 {
            d.call(PER_KEY_LIGHTING, 1, &entries).await?;
            entries.clear();
        }
    }
    if !entries.is_empty() {
        d.call(PER_KEY_LIGHTING, 1, &entries).await?;
    }
    Ok(())
}

/// Update only the battery keys (no base repaint) and commit.
pub async fn paint_overlay(d: &Device, overlay: &Overlay) -> Result<(), Error> {
    write_keys(d, overlay).await?;
    d.call(PER_KEY_LIGHTING, 7, &[0; 5]).await?;
    Ok(())
}

/// Paint the effect, per-key overrides, the battery overlay and commit. `dark` paints everything black.
async fn paint(d: &Device, l: &Lighting, overlay: &Overlay, dark: bool) -> Result<(), Error> {
    // Animated effects are drawn by the daemon (see anim.rs): the firmware shows nothing for
    // them while we own the LEDs, so the base is plain black and `animate` paints the frames.
    let base;
    let l = if anim::is_animated(l.effect) && !dark {
        base = Lighting {
            effect: Effect::Static,
            color: Color([0, 0, 0]),
            ..l.clone()
        };
        &base
    } else {
        l
    };
    let (id, params) = send_effect(d, l, dark).await?;

    let static_like = id == EFFECT_STATIC;
    let keys: Vec<(String, Color)> = if dark {
        Vec::new()
    } else {
        l.keys
            .iter()
            .map(|(k, c)| (k.clone(), *c))
            .chain(overlay.iter().cloned())
            .collect()
    };
    if static_like {
        // Per-key mode keeps whatever each key had before, so flood every key with
        // the base colour first (range [first id, last id, R, G, B]); otherwise a
        // changed base colour would not show once any per-key colour is written.
        let [r, g, b] = [params[0], params[1], params[2]];
        d.call(PER_KEY_LIGHTING, 5, &[FIRST_KEY_ID, LAST_KEY_ID, r, g, b])
            .await?;
    }
    // With a moving effect, per-key writes are only attempted when there is something to show.
    if static_like || !keys.is_empty() {
        write_keys(d, &keys).await?;
        // Commit the frame (for a static base it also flushes the base colour).
        d.call(PER_KEY_LIGHTING, 7, &[0; 5]).await?;
    }

    if !dark {
        if let Some(level) = l.brightness {
            d.call(BRIGHTNESS, 2, &level.to_be_bytes()).await?;
        }
    }
    Ok(())
}

/// Draw one frame of a software effect (keys in `overlay` and `l.keys` keep their colours).
pub async fn animate(d: &Device, l: &Lighting, overlay: &Overlay, t_ms: u64) -> Result<(), Error> {
    let skip: Vec<&str> = l
        .keys
        .keys()
        .map(String::as_str)
        .chain(overlay.iter().map(|(k, _)| k.as_str()))
        .collect();
    for ([r, g, b], ids) in anim::frame(l, t_ms, &skip) {
        for chunk in ids.chunks(13) {
            let mut msg = vec![r, g, b];
            msg.extend_from_slice(chunk);
            d.call(PER_KEY_LIGHTING, 6, &msg).await?;
        }
    }
    d.call(PER_KEY_LIGHTING, 7, &[0; 5]).await?;
    Ok(())
}

/// Index of an effect, looked up once and cached.
pub async fn effect_index_cached(d: &Device, id: u16) -> Result<u8, Error> {
    let slot = EFFECT_INDEX
        .get(usize::from(id))
        .ok_or(Error::Unsupported)?;
    let cached = slot.load(Ordering::Relaxed);
    if cached != UNKNOWN {
        return Ok(cached);
    }
    let idx = effect_index(d, id).await?;
    slot.store(idx, Ordering::Relaxed);
    Ok(idx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::{Direction, Form};

    fn l(effect: Effect) -> Lighting {
        Lighting {
            effect,
            color: Color([1, 2, 3]),
            ..Lighting::default()
        }
    }

    #[test]
    fn static_and_off() {
        assert_eq!(
            effect_params(&l(Effect::Static), false),
            (0x01, [1, 2, 3, 2, 0, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            effect_params(&l(Effect::Static), true),
            (0x01, [0, 0, 0, 2, 0, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            effect_params(&l(Effect::Off), false).1,
            [0, 0, 0, 2, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn breathe_layout() {
        let mut x = l(Effect::Breathe);
        x.period_ms = Some(0x0FA0);
        x.form = Form::Triangle;
        x.intensity = 80;
        assert_eq!(
            effect_params(&x, false),
            (0x0A, [1, 2, 3, 0x0F, 0xA0, 3, 80, 0, 0, 0])
        );
    }

    #[test]
    fn cycle_and_wave_layout() {
        let mut x = l(Effect::Wave);
        x.period_ms = Some(3000);
        x.saturation = 100;
        x.direction = Direction::Left;
        x.intensity = 50;
        let (id, p) = effect_params(&x, false);
        assert_eq!((id, p), (0x16, [0, 255, 0, 0, 0, 0, 0x0B, 0xB8, 50, 6]));
        x.effect = Effect::Cycle;
        assert_eq!(
            effect_params(&x, false),
            (0x15, [0, 255, 0, 0, 0, 0, 0x0B, 0xB8, 50, 0])
        );
    }

    #[test]
    fn ripple_layout() {
        let (id, p) = effect_params(&l(Effect::Ripple), false);
        assert_eq!((id, p), (0x17, [1, 2, 3, 255, 0, 0, 0, 20, 0, 0]));
    }
}
