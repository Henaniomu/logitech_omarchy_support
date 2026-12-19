//! Parsing of read-only lighting queries: RGB_EFFECTS (0x8071) info and
//! BRIGHTNESS_CONTROL (0x8040) info. Layouts follow Solaar's implementation.

fn be16(p: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]))
}

/// RGB_EFFECTS.getInfo(0xFF, 0xFF, 0x00).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbInfo {
    pub zone_count: u8,
    pub capabilities: u16,
}

impl RgbInfo {
    pub fn parse(p: &[u8]) -> Option<RgbInfo> {
        Some(RgbInfo {
            zone_count: *p.get(2)?,
            capabilities: be16(p, 5)?,
        })
    }
    /// The device can report its current effect.
    pub fn readable(&self) -> bool {
        self.capabilities & 1 != 0
    }
}

/// RGB_EFFECTS.getInfo(zone, 0xFF, 0x00).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneInfo {
    pub location: u16,
    pub effect_count: u8,
}

impl ZoneInfo {
    pub fn parse(p: &[u8]) -> Option<ZoneInfo> {
        Some(ZoneInfo {
            location: be16(p, 2)?,
            effect_count: *p.get(4)?,
        })
    }
}

/// RGB_EFFECTS.getInfo(zone, effect, 0x00).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectInfo {
    pub zone: u8,
    pub index: u8,
    pub id: u16,
    pub capabilities: u16,
    pub period: u16,
}

impl EffectInfo {
    pub fn parse(p: &[u8]) -> Option<EffectInfo> {
        Some(EffectInfo {
            zone: *p.first()?,
            index: *p.get(1)?,
            id: be16(p, 2)?,
            capabilities: be16(p, 4)?,
            period: be16(p, 6)?,
        })
    }
}

/// BRIGHTNESS_CONTROL.getInfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrightnessInfo {
    pub max: u16,
    pub min: u16,
    pub steps: u8,
    pub capabilities: u8,
}

impl BrightnessInfo {
    pub fn parse(p: &[u8]) -> Option<BrightnessInfo> {
        Some(BrightnessInfo {
            max: be16(p, 0)?,
            steps: p.get(2)? & 0x0F,
            capabilities: *p.get(3)?,
            min: be16(p, 4)?,
        })
    }
    /// The device has a separate on/off switch for the backlight.
    pub fn has_on_off(&self) -> bool {
        self.capabilities & 0x04 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_info() {
        let p = [0xff, 0x00, 0x01, 0x00, 0x63, 0x00, 0x26, 0x06];
        let i = RgbInfo::parse(&p).unwrap();
        assert_eq!(i.zone_count, 1);
        assert_eq!(i.capabilities, 0x26);
        assert!(!i.readable());
    }

    #[test]
    fn effect_info() {
        let p = [0, 2, 0x00, 0x0a, 0xc0, 0x01, 0x1e, 0x0b];
        let e = EffectInfo::parse(&p).unwrap();
        assert_eq!(
            (e.zone, e.index, e.id, e.capabilities, e.period),
            (0, 2, 0x0a, 0xc001, 7691)
        );
    }

    #[test]
    fn brightness_info() {
        let b = BrightnessInfo::parse(&[0x03, 0xe8, 0x14, 0x04, 0x00, 0x0a]).unwrap();
        assert_eq!((b.max, b.min, b.steps), (1000, 10, 4));
        assert!(b.has_on_off());
    }

    #[test]
    fn short_input_is_none() {
        assert_eq!(RgbInfo::parse(&[1, 2]), None);
        assert_eq!(EffectInfo::parse(&[0; 5]), None);
    }
}
