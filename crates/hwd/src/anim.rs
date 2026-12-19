//! Software lighting effects.
//!
//! The G515 firmware accepts Breathe/Cycle/Wave/Ripple zone effects but does not show them
//! while the host owns the LEDs (verified on hardware: the backlight just goes dark). So the
//! daemon draws the animation itself, one frame at a time, through the per-key layer.
//! A frame is a list of colour groups: one colour and the key ids that share it, which maps to
//! one `SetRgbZonesSingleValue` message per 13 keys.

use config::{Direction, Effect, Form, Lighting};
use hidpp::keymap::G515_TKL_ISO;
use std::sync::OnceLock;

pub type Group = ([u8; 3], Vec<u8>);

/// Is this an effect the daemon animates itself?
pub fn is_animated(effect: Effect) -> bool {
    matches!(
        effect,
        Effect::Breathe | Effect::Cycle | Effect::Wave | Effect::Ripple
    )
}

/// Key id with its position on the keyboard, 0.0..=1.0 on both axes.
struct Spot {
    id: u8,
    name: &'static str,
    x: f32,
    y: f32,
}

fn spots() -> &'static [Spot] {
    static SPOTS: OnceLock<Vec<Spot>> = OnceLock::new();
    SPOTS.get_or_init(|| {
        let rows = G515_TKL_ISO.iter().map(|k| k.row).max().unwrap_or(0);
        G515_TKL_ISO
            .iter()
            .map(|k| {
                let n = G515_TKL_ISO.iter().filter(|o| o.row == k.row).count();
                let i = G515_TKL_ISO
                    .iter()
                    .filter(|o| o.row == k.row)
                    .position(|o| o.id == k.id)
                    .unwrap_or(0);
                Spot {
                    id: k.id,
                    name: k.name,
                    x: i as f32 / n.saturating_sub(1).max(1) as f32,
                    y: f32::from(k.row) / f32::from(rows.max(1)),
                }
            })
            .collect()
    })
}

/// 0..=1 shape of one breathing cycle at `phase` (0..1).
fn breath(form: Form, phase: f32) -> f32 {
    match form {
        Form::Sine => 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos(),
        Form::Square => f32::from(phase < 0.5),
        Form::Triangle => 1.0 - (2.0 * phase - 1.0).abs(),
        Form::Sawtooth => phase,
        Form::SharkFin => {
            if phase < 0.2 {
                phase / 0.2
            } else {
                1.0 - (phase - 0.2) / 0.8
            }
        }
        Form::Exponential => {
            let s = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            s * s * s
        }
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let (i, f) = (h.floor(), h - h.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as u8 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn scale(rgb: [u8; 3], k: f32) -> [u8; 3] {
    rgb.map(|c| (f32::from(c) * k.clamp(0.0, 1.0)).round() as u8)
}

/// Position of a key along the wave's travel direction, 0..=1.
fn along(dir: Direction, s: &Spot) -> f32 {
    let centre = ((s.x - 0.5).powi(2) + ((s.y - 0.5) * 0.6).powi(2)).sqrt() * 1.6;
    match dir {
        Direction::Right => s.x,
        Direction::Left => 1.0 - s.x,
        Direction::Down => s.y,
        Direction::Up => 1.0 - s.y,
        Direction::CenterOut => centre,
        Direction::CenterIn => 1.0 - centre,
    }
}

/// Number of distinct colours per frame is capped so a frame stays a handful of messages.
const LEVELS: f32 = 32.0;

/// Colour groups for the frame at `t_ms` since the animation started. Keys named in `skip`
/// (per-key overrides, battery gauge) are left alone.
pub fn frame(l: &Lighting, t_ms: u64, skip: &[&str]) -> Vec<Group> {
    let period = f32::from(l.period_ms.unwrap_or(5000).max(200));
    let phase = (t_ms as f32 / period).fract();
    let sat = f32::from(l.saturation.min(100)) / 100.0;
    let inten = f32::from(l.intensity.min(100)) / 100.0;
    let base = l.color.0;
    let mut groups: Vec<Group> = Vec::new();
    let mut put = |rgb: [u8; 3], id: u8| match groups.iter_mut().find(|g| g.0 == rgb) {
        Some(g) => g.1.push(id),
        None => groups.push((rgb, vec![id])),
    };
    for s in spots().iter().filter(|s| !skip.contains(&s.name)) {
        let rgb = match l.effect {
            Effect::Breathe => {
                let w = breath(l.form, phase);
                scale(base, (1.0 - inten) + inten * w)
            }
            Effect::Cycle => hsv((phase * LEVELS).floor() / LEVELS, sat, inten),
            Effect::Wave => {
                let h = phase - along(l.direction, s) * 0.7;
                hsv((h * LEVELS).floor() / LEVELS, sat, inten)
            }
            Effect::Ripple => {
                // A ring leaves the centre and fades out while it widens.
                let d = ((s.x - 0.5).powi(2) + ((s.y - 0.5) * 0.6).powi(2)).sqrt() * 1.6;
                let ring = 1.0 - ((d - phase * 1.2).abs() / 0.18).min(1.0);
                let lit = (ring * (1.0 - phase * 0.6) * LEVELS).floor() / LEVELS;
                scale(base, (1.0 - inten) * 0.1 + lit * inten.max(0.3))
            }
            Effect::Static | Effect::Off => base,
        };
        put(rgb, s.id);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::Color;

    fn l(effect: Effect) -> Lighting {
        Lighting {
            effect,
            color: Color([200, 100, 50]),
            ..Lighting::default()
        }
    }

    #[test]
    fn every_key_is_painted_once() {
        for e in [Effect::Breathe, Effect::Cycle, Effect::Wave, Effect::Ripple] {
            let total: usize = frame(&l(e), 1234, &[]).iter().map(|g| g.1.len()).sum();
            assert_eq!(total, G515_TKL_ISO.len(), "{e:?}");
        }
    }

    #[test]
    fn skipped_keys_are_left_alone() {
        let n: usize = frame(&l(Effect::Cycle), 0, &["1", "F1"])
            .iter()
            .map(|g| g.1.len())
            .sum();
        assert_eq!(n, G515_TKL_ISO.len() - 2);
    }

    #[test]
    fn breathing_goes_dark_and_back() {
        let mut lit = l(Effect::Breathe);
        lit.period_ms = Some(1000);
        let at = |t| frame(&lit, t, &[])[0].0;
        assert_eq!(at(0), [0, 0, 0]);
        assert_eq!(at(500), [200, 100, 50]);
    }

    #[test]
    fn wave_has_many_colours_cycle_has_one() {
        assert_eq!(frame(&l(Effect::Cycle), 700, &[]).len(), 1);
        assert!(frame(&l(Effect::Wave), 700, &[]).len() > 4);
    }
}
