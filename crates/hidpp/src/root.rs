//! IRoot (0x0000) and IFeatureSet (0x0001) helpers.

use crate::report::Report;
use std::collections::BTreeMap;

pub const ROOT_INDEX: u8 = 0x00;

/// IRoot.getFeature(feature_id) -> request.
pub fn get_feature(index: u8, sw_id: u8, feature_id: u16) -> Report {
    Report {
        index,
        feature: ROOT_INDEX,
        func: 0,
        sw_id,
        params: feature_id.to_be_bytes().to_vec(),
    }
}

/// IRoot.getProtocolVersion / ping.
pub fn ping(index: u8, sw_id: u8) -> Report {
    Report {
        index,
        feature: ROOT_INDEX,
        func: 1,
        sw_id,
        params: vec![0, 0, 0x5A],
    }
}

/// Parse a ping reply: (major, minor), validating the echoed marker byte.
pub fn parse_ping(params: &[u8]) -> Option<(u8, u8)> {
    (params.len() >= 3 && params[2] == 0x5A).then(|| (params[0], params[1]))
}

/// Parse a getFeature reply: the feature's index, or None if unsupported.
pub fn parse_get_feature(params: &[u8]) -> Option<u8> {
    match params.first() {
        Some(&0) | None => None,
        Some(&i) => Some(i),
    }
}

/// IFeatureSet.getCount (function 0) on the given feature-set index.
pub fn feature_count(index: u8, set_index: u8, sw_id: u8) -> Report {
    Report {
        index,
        feature: set_index,
        func: 0,
        sw_id,
        params: vec![],
    }
}

/// IFeatureSet.getFeatureID (function 1).
pub fn feature_id_at(index: u8, set_index: u8, sw_id: u8, i: u8) -> Report {
    Report {
        index,
        feature: set_index,
        func: 1,
        sw_id,
        params: vec![i],
    }
}

/// Parse a getFeatureID reply into (feature_id, type_flags, version).
pub fn parse_feature_id(params: &[u8]) -> Option<(u16, u8, u8)> {
    (params.len() >= 4).then(|| {
        (
            u16::from_be_bytes([params[0], params[1]]),
            params[2],
            params[3],
        )
    })
}

/// Mapping of feature id -> feature index on a device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureTable {
    map: BTreeMap<u16, (u8, u8)>, // id -> (index, version)
}

impl FeatureTable {
    pub fn insert(&mut self, id: u16, index: u8, version: u8) {
        self.map.insert(id, (index, version));
    }
    pub fn index_of(&self, id: u16) -> Option<u8> {
        self.map.get(&id).map(|v| v.0)
    }
    pub fn version_of(&self, id: u16) -> Option<u8> {
        self.map.get(&id).map(|v| v.1)
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.map.keys().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_feature_encodes_big_endian_id() {
        let r = get_feature(1, 0x0A, 0x1004);
        assert_eq!(r.params, vec![0x10, 0x04]);
        assert_eq!(r.func, 0);
    }

    #[test]
    fn ping_parse() {
        assert_eq!(parse_ping(&[4, 5, 0x5A, 0]), Some((4, 5)));
        assert_eq!(parse_ping(&[4, 5, 0x00]), None);
    }

    #[test]
    fn feature_parsing() {
        assert_eq!(parse_get_feature(&[0x08, 0x00]), Some(8));
        assert_eq!(parse_get_feature(&[0x00]), None);
        assert_eq!(
            parse_feature_id(&[0x10, 0x04, 0x00, 0x05]),
            Some((0x1004, 0, 5))
        );
    }

    #[test]
    fn table_lookup() {
        let mut t = FeatureTable::default();
        t.insert(0x1004, 8, 5);
        assert_eq!(t.index_of(0x1004), Some(8));
        assert_eq!(t.version_of(0x1004), Some(5));
        assert_eq!(t.index_of(0x8071), None);
    }
}
