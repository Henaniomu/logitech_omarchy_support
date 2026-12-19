//! Find hidraw nodes that speak HID++ (via sysfs, no root needed).

use std::fs;
use std::path::{Path, PathBuf};

const LOGITECH: u16 = 0x046d;

/// Receiver PIDs (Unifying, Nano, Lightspeed, Bolt).
const RECEIVER_PIDS: &[u16] = &[
    0xc52b, 0xc532, 0xc534, 0xc539, 0xc53a, 0xc53d, 0xc53f, 0xc541, 0xc545, 0xc547, 0xc548,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Wireless receiver: devices are addressed by index 1..=6.
    Receiver,
    /// Device on its own hidraw (wired/Bluetooth): addressed as 0xFF.
    Direct,
}

#[derive(Debug, Clone)]
pub struct Node {
    /// e.g. "hidraw3"
    pub name: String,
    pub path: PathBuf,
    pub pid: u16,
    pub kind: Kind,
}

/// All HID++-capable hidraw nodes, excluding virtual child devices that the
/// kernel's hid-logitech-dj creates under a receiver (they duplicate it).
pub fn scan() -> Vec<Node> {
    let Ok(dir) = fs::read_dir("/sys/class/hidraw") else {
        return vec![];
    };
    let mut nodes: Vec<Node> = dir
        .flatten()
        .filter_map(|e| node_from_sysfs(&e.path()))
        .collect();
    nodes.sort_by(|a, b| a.name.cmp(&b.name));
    nodes
}

pub fn node_from_name(name: &str) -> Option<Node> {
    node_from_sysfs(&Path::new("/sys/class/hidraw").join(name))
}

fn node_from_sysfs(sys: &Path) -> Option<Node> {
    let name = sys.file_name()?.to_str()?.to_owned();
    let dev = sys.join("device");
    let uevent = fs::read_to_string(dev.join("uevent")).ok()?;
    let (vid, pid) = parse_hid_id(&uevent)?;
    if vid != LOGITECH {
        return None;
    }
    let desc = fs::read(dev.join("report_descriptor")).ok()?;
    if !has_hidpp_long(&desc) {
        return None;
    }
    // Virtual DJ children live under the receiver's HID device.
    let real = fs::canonicalize(&dev).ok()?;
    if real.to_string_lossy().matches(":046D:").count() > 1 {
        return None;
    }
    let kind = if RECEIVER_PIDS.contains(&pid) {
        Kind::Receiver
    } else {
        Kind::Direct
    };
    Some(Node {
        path: Path::new("/dev").join(&name),
        name,
        pid,
        kind,
    })
}

fn parse_hid_id(uevent: &str) -> Option<(u16, u16)> {
    let id = uevent.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
    let mut it = id.split(':');
    let _bus = it.next()?;
    let vid = u32::from_str_radix(it.next()?, 16).ok()?;
    let pid = u32::from_str_radix(it.next()?, 16).ok()?;
    Some((vid as u16, pid as u16))
}

/// A HID++ interface declares Report ID 0x11 under a vendor usage page.
fn has_hidpp_long(desc: &[u8]) -> bool {
    let has = |pat: &[u8]| desc.windows(pat.len()).any(|w| w == pat);
    has(&[0x85, 0x11]) && (has(&[0x06, 0x00, 0xFF]) || has(&[0x06, 0x43, 0xFF]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_id_parsing() {
        let u = "DRIVER=x\nHID_ID=0003:0000046D:0000C548\nHID_NAME=y\n";
        assert_eq!(parse_hid_id(u), Some((0x046d, 0xc548)));
    }

    #[test]
    fn descriptor_detection() {
        assert!(has_hidpp_long(&[
            0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x11
        ]));
        assert!(!has_hidpp_long(&[0x05, 0x01, 0x09, 0x06]));
    }
}
