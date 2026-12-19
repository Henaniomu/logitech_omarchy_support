//! HID++ report framing (short 0x10, long 0x11, very long 0x12).

use thiserror::Error;

pub const SHORT: u8 = 0x10;
pub const LONG: u8 = 0x11;
pub const VERY_LONG: u8 = 0x12;
pub const LONG_LEN: usize = 20;

/// Device index used by receivers to address themselves.
pub const RECEIVER_INDEX: u8 = 0xFF;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ReportError {
    #[error("not a HID++ report")]
    NotHidpp,
    #[error("report too short ({0} bytes)")]
    TooShort(usize),
}

/// An outgoing HID++ 2.0 request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub index: u8,
    pub feature: u8,
    pub func: u8,
    pub sw_id: u8,
    pub params: Vec<u8>,
}

impl Report {
    /// Encode as a long (20 byte) report. Params beyond 16 bytes are truncated.
    pub fn encode(&self) -> [u8; LONG_LEN] {
        let mut b = [0u8; LONG_LEN];
        b[0] = LONG;
        b[1] = self.index;
        b[2] = self.feature;
        b[3] = (self.func << 4) | (self.sw_id & 0x0F);
        let n = self.params.len().min(16);
        b[4..4 + n].copy_from_slice(&self.params[..n]);
        b
    }
}

/// A decoded incoming report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// HID++ 2.0 reply to a request (or a feature event when `sw_id == 0`).
    Message {
        index: u8,
        feature: u8,
        func: u8,
        sw_id: u8,
        params: Vec<u8>,
    },
    /// HID++ 2.0 error (sub-id 0xFF).
    Error20 {
        index: u8,
        feature: u8,
        func: u8,
        sw_id: u8,
        code: u8,
    },
    /// HID++ 1.0 error (sub-id 0x8F).
    Error10 {
        index: u8,
        sub_id: u8,
        address: u8,
        code: u8,
    },
    /// HID++ 1.0 notification / register traffic. HID++ 2.0 feature indices are
    /// always < 0x40, so a sub-id >= 0x40 (other than 0x8F) is a 1.0 frame.
    Notification10 {
        index: u8,
        sub_id: u8,
        address: u8,
        params: Vec<u8>,
    },
}

impl Frame {
    pub fn decode(data: &[u8]) -> Result<Frame, ReportError> {
        match data.first() {
            Some(&SHORT) | Some(&LONG) | Some(&VERY_LONG) => {}
            _ => return Err(ReportError::NotHidpp),
        }
        if data.len() < 7 {
            return Err(ReportError::TooShort(data.len()));
        }
        let index = data[1];
        let sub = data[2];
        match sub {
            0xFF => Ok(Frame::Error20 {
                index,
                feature: data[3],
                func: data[4] >> 4,
                sw_id: data[4] & 0x0F,
                code: data[5],
            }),
            0x8F => Ok(Frame::Error10 {
                index,
                sub_id: data[3],
                address: data[4],
                code: data[5],
            }),
            s if s >= 0x40 => Ok(Frame::Notification10 {
                index,
                sub_id: s,
                address: data[3],
                params: data[4..].to_vec(),
            }),
            _ => Ok(Frame::Message {
                index,
                feature: sub,
                func: data[3] >> 4,
                sw_id: data[3] & 0x0F,
                params: data[4..].to_vec(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_ping() {
        let r = Report {
            index: 2,
            feature: 0,
            func: 1,
            sw_id: 0x0A,
            params: vec![0, 0, 0x5A],
        };
        let b = r.encode();
        assert_eq!(&b[..7], &[0x11, 0x02, 0x00, 0x1A, 0x00, 0x00, 0x5A]);
        assert_eq!(b.len(), 20);
    }

    #[test]
    fn decode_ping_reply_from_mx_master4() {
        let mut raw = [0u8; 20];
        raw[..7].copy_from_slice(&[0x11, 0x02, 0x00, 0x1A, 0x04, 0x05, 0x5A]);
        match Frame::decode(&raw).unwrap() {
            Frame::Message {
                index,
                feature,
                func,
                sw_id,
                params,
            } => {
                assert_eq!((index, feature, func, sw_id), (2, 0, 1, 0x0A));
                assert_eq!(&params[..3], &[4, 5, 0x5A]);
            }
            f => panic!("unexpected {f:?}"),
        }
    }

    #[test]
    fn decode_error10_unknown_device() {
        let raw = [0x10, 0x03, 0x8F, 0x00, 0x1A, 0x09, 0x00];
        assert_eq!(
            Frame::decode(&raw).unwrap(),
            Frame::Error10 {
                index: 3,
                sub_id: 0x00,
                address: 0x1A,
                code: 9
            }
        );
    }

    #[test]
    fn decode_error20() {
        let raw = [
            0x11, 0x01, 0xFF, 0x08, 0x1A, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(
            Frame::decode(&raw).unwrap(),
            Frame::Error20 {
                index: 1,
                feature: 8,
                func: 1,
                sw_id: 0x0A,
                code: 2
            }
        );
    }

    #[test]
    fn decode_connect_notification() {
        // 0x41 = device connection notification on receivers.
        let raw = [0x10, 0x02, 0x41, 0x04, 0x40, 0x4D, 0xB0];
        match Frame::decode(&raw).unwrap() {
            Frame::Notification10 { index, sub_id, .. } => assert_eq!((index, sub_id), (2, 0x41)),
            f => panic!("unexpected {f:?}"),
        }
    }

    #[test]
    fn rejects_non_hidpp() {
        assert_eq!(
            Frame::decode(&[0x01, 0, 0, 0, 0, 0, 0]),
            Err(ReportError::NotHidpp)
        );
        assert_eq!(Frame::decode(&[0x10, 0, 0]), Err(ReportError::TooShort(3)));
    }
}
