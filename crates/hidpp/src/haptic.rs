//! HAPTIC (0x19b0): vibration feedback of the MX Master 4.
//!
//! fn0 getCapabilities -> [.., .., .., .., mask(4, BE)] (bit n = waveform n supported)
//! fn1 getConfig       -> [enabled (bit 0), level 0..=100, flags (bit 0: four levels only)]
//! fn2 setConfig       <- [enabled, level]
//! fn4 play            <- [waveform id]
//! Layouts follow Solaar's implementation and were checked against the real mouse.

/// (id, config name) of every known waveform.
pub const WAVEFORMS: &[(u8, &str)] = &[
    (0x00, "sharp_state_change"),
    (0x01, "damp_state_change"),
    (0x02, "sharp_collision"),
    (0x03, "damp_collision"),
    (0x04, "subtle_collision"),
    (0x05, "happy_alert"),
    (0x06, "angry_alert"),
    (0x07, "completed"),
    (0x08, "square"),
    (0x09, "wave"),
    (0x0A, "firework"),
    (0x0B, "mad"),
    (0x0C, "knock"),
    (0x0D, "jingle"),
    (0x0E, "ringing"),
    (0x1B, "whisper_collision"),
];

pub fn waveform_id(name: &str) -> Option<u8> {
    WAVEFORMS
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(id, _)| *id)
}

pub fn waveform_name(id: u8) -> Option<&'static str> {
    WAVEFORMS.iter().find(|(i, _)| *i == id).map(|(_, n)| *n)
}

/// getCapabilities reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub waveform_mask: u32,
}

impl Capabilities {
    pub fn parse(p: &[u8]) -> Option<Capabilities> {
        Some(Capabilities {
            waveform_mask: u32::from_be_bytes(p.get(4..8)?.try_into().ok()?),
        })
    }

    pub fn supports(&self, id: u8) -> bool {
        id < 32 && self.waveform_mask & (1 << id) != 0
    }

    /// Supported waveforms as (id, name).
    pub fn waveforms(&self) -> Vec<(u8, &'static str)> {
        WAVEFORMS
            .iter()
            .copied()
            .filter(|(id, _)| self.supports(*id))
            .collect()
    }
}

/// getConfig reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    /// 0..=100
    pub level: u8,
    /// The device only offers four discrete levels.
    pub four_levels: bool,
}

impl Config {
    pub fn parse(p: &[u8]) -> Option<Config> {
        Some(Config {
            enabled: p.first()? & 1 != 0,
            level: *p.get(1)?,
            four_levels: p.get(2).is_some_and(|f| f & 1 != 0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mx_master4_capabilities_from_phase0() {
        // fn0 reply captured in phase 0: 00 01 00 3c 08 00 7f ff
        let c = Capabilities::parse(&[0x00, 0x01, 0x00, 0x3c, 0x08, 0x00, 0x7f, 0xff]).unwrap();
        assert_eq!(c.waveform_mask, 0x0800_7FFF);
        assert!(c.supports(0x00) && c.supports(0x0E) && c.supports(0x1B));
        assert!(!c.supports(0x0F));
        assert_eq!(c.waveforms().len(), 16);
    }

    #[test]
    fn names_roundtrip() {
        for (id, name) in WAVEFORMS {
            assert_eq!(waveform_id(name), Some(*id));
            assert_eq!(waveform_name(*id), Some(*name));
        }
        assert_eq!(waveform_id("nope"), None);
    }

    #[test]
    fn config() {
        let c = Config::parse(&[0x01, 50, 0x00]).unwrap();
        assert!(c.enabled && !c.four_levels);
        assert_eq!(c.level, 50);
        assert!(!Config::parse(&[0x00, 50]).unwrap().enabled);
    }
}
