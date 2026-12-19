//! UNIFIED_BATTERY (0x1004) status parsing.
//!
//! getStatus / battery event layout:
//!   byte 0: state of charge, percent
//!   byte 1: battery level bitmask (1 critical, 2 low, 4 good, 8 full)
//!   byte 2: charging status (0 discharging, 1 charging, 2 charging slow,
//!           3 charge complete, 4 error)
//!   byte 3: external power status (bit 0: power connected)

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Critical,
    Low,
    Good,
    Full,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charging {
    Discharging,
    Charging,
    ChargingSlow,
    Complete,
    Error(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryStatus {
    pub percent: u8,
    pub level: Level,
    pub charging: Charging,
    pub external_power: bool,
}

impl BatteryStatus {
    pub fn parse(p: &[u8]) -> Option<BatteryStatus> {
        if p.len() < 3 {
            return None;
        }
        let level = match p[1] {
            m if m & 0x08 != 0 => Level::Full,
            m if m & 0x04 != 0 => Level::Good,
            m if m & 0x02 != 0 => Level::Low,
            m if m & 0x01 != 0 => Level::Critical,
            _ => Level::Unknown,
        };
        let charging = match p[2] {
            0 => Charging::Discharging,
            1 => Charging::Charging,
            2 => Charging::ChargingSlow,
            3 => Charging::Complete,
            e => Charging::Error(e),
        };
        Some(BatteryStatus {
            percent: p[0].min(100),
            level,
            charging,
            external_power: p.get(3).is_some_and(|b| b & 1 != 0),
        })
    }
}

impl fmt::Display for BatteryStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Critical => "critical",
            Level::Low => "low",
            Level::Good => "good",
            Level::Full => "full",
            Level::Unknown => "unknown",
        };
        let charging = match self.charging {
            Charging::Discharging => "discharging".to_owned(),
            Charging::Charging => "charging".to_owned(),
            Charging::ChargingSlow => "charging (slow)".to_owned(),
            Charging::Complete => "charge complete".to_owned(),
            Charging::Error(c) => format!("charging error {c}"),
        };
        write!(f, "{}% ({level}, {charging})", self.percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g515_real_reading() {
        // getStatus reply captured from the real device: 53 08 00 00
        let b = BatteryStatus::parse(&[0x53, 0x08, 0x00, 0x00]).unwrap();
        assert_eq!(b.percent, 83);
        assert_eq!(b.level, Level::Full);
        assert_eq!(b.charging, Charging::Discharging);
        assert!(!b.external_power);
        assert_eq!(b.to_string(), "83% (full, discharging)");
    }

    #[test]
    fn charging_and_low() {
        let b = BatteryStatus::parse(&[12, 0x02, 1, 1]).unwrap();
        assert_eq!(b.level, Level::Low);
        assert_eq!(b.charging, Charging::Charging);
        assert!(b.external_power);
    }

    #[test]
    fn too_short() {
        assert_eq!(BatteryStatus::parse(&[50, 4]), None);
    }
}
