//! REPROG_CONTROLS_V4 (0x1b04): reprogrammable controls (mouse buttons etc.).
//!
//! Layouts follow Solaar's implementation and were checked against the
//! MX Master 4 (see docs/buttons.md).

fn be16(p: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]))
}

/// Capability bits of a control (getControlInfo bytes 4 and 8 combined).
pub mod flag {
    pub const MSE: u16 = 0x0001;
    pub const REPROGRAMMABLE: u16 = 0x0010;
    pub const DIVERTABLE: u16 = 0x0020;
    pub const PERSISTENTLY_DIVERTABLE: u16 = 0x0040;
    pub const VIRTUAL: u16 = 0x0080;
    pub const RAW_XY: u16 = 0x0100;
    pub const FORCE_RAW_XY: u16 = 0x0200;
    pub const ANALYTICS: u16 = 0x0400;
}

/// getControlInfo(index) reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlInfo {
    pub cid: u16,
    pub task_id: u16,
    pub flags: u16,
    pub position: u8,
    pub group: u8,
    pub group_mask: u8,
}

impl ControlInfo {
    pub fn parse(p: &[u8]) -> Option<ControlInfo> {
        Some(ControlInfo {
            cid: be16(p, 0)?,
            task_id: be16(p, 2)?,
            flags: u16::from(*p.get(4)?) | (u16::from(*p.get(8)?) << 8),
            position: *p.get(5)?,
            group: *p.get(6)?,
            group_mask: *p.get(7)?,
        })
    }

    pub fn divertable(&self) -> bool {
        self.flags & flag::DIVERTABLE != 0
    }

    pub fn reprogrammable(&self) -> bool {
        self.flags & flag::REPROGRAMMABLE != 0
    }

    pub fn has_raw_xy(&self) -> bool {
        self.flags & flag::RAW_XY != 0
    }
}

/// Reporting-state bits (getCidReporting).
pub mod mapping {
    pub const DIVERTED: u16 = 0x0001;
    pub const PERSISTENTLY_DIVERTED: u16 = 0x0004;
    pub const RAW_XY_DIVERTED: u16 = 0x0010;
}

/// getCidReporting(cid) reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reporting {
    pub cid: u16,
    pub flags: u16,
    /// Control this one is remapped to (== cid when not remapped).
    pub mapped_to: u16,
}

impl Reporting {
    pub fn parse(p: &[u8]) -> Option<Reporting> {
        let cid = be16(p, 0)?;
        let mapped = be16(p, 3)?;
        Some(Reporting {
            cid,
            flags: u16::from(*p.get(2)?) | (u16::from(p.get(5).copied().unwrap_or(0)) << 8),
            mapped_to: if mapped == 0 { cid } else { mapped },
        })
    }

    pub fn diverted(&self) -> bool {
        self.flags & mapping::DIVERTED != 0
    }
}

/// Human name of a control id (Solaar's `special_keys.CONTROL`, the ones we have seen).
pub fn cid_name(cid: u16) -> Option<&'static str> {
    Some(match cid {
        0x0050 => "Left Button",
        0x0051 => "Right Button",
        0x0052 => "Middle Button",
        0x0053 => "Back Button",
        0x0056 => "Forward Button",
        0x00C3 => "Gesture Button (thumb)",
        0x00C4 => "Smart Shift (top)",
        0x00D7 => "Virtual Gesture Button",
        0x01A0 => "Haptic",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gesture_button_from_mx_master4() {
        // [0] cid=0x00c3 tid=0x009c flags=0x31 pos=0 group=2 gmask=0x03 flags2=0x05
        let p = [0x00, 0xc3, 0x00, 0x9c, 0x31, 0x00, 0x02, 0x03, 0x05];
        let c = ControlInfo::parse(&p).unwrap();
        assert_eq!(
            (c.cid, c.task_id, c.group, c.group_mask),
            (0xc3, 0x9c, 2, 3)
        );
        assert_eq!(c.flags, 0x0531);
        assert!(c.divertable() && c.reprogrammable() && c.has_raw_xy());
    }

    #[test]
    fn left_button_is_not_divertable() {
        let p = [0x00, 0x50, 0x00, 0x38, 0x01, 0x00, 0x01, 0x00, 0x04];
        let c = ControlInfo::parse(&p).unwrap();
        assert!(!c.divertable() && !c.reprogrammable());
    }

    #[test]
    fn reporting() {
        let r = Reporting::parse(&[0x00, 0xc3, 0x01, 0x00, 0x00, 0x00]).unwrap();
        assert!(r.diverted());
        assert_eq!(r.mapped_to, 0xc3);
        let r = Reporting::parse(&[0x00, 0x53, 0x00, 0x00, 0x56, 0x00]).unwrap();
        assert!(!r.diverted());
        assert_eq!(r.mapped_to, 0x56);
    }

    #[test]
    fn names() {
        assert_eq!(cid_name(0x1a0), Some("Haptic"));
        assert_eq!(cid_name(0x9999), None);
    }
}
