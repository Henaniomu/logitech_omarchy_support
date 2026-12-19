//! Probing a device on a channel: ping, feature table, name.

use crate::channel::{Channel, Error};
use hidpp::battery::BatteryStatus;
use hidpp::feature::{BATTERY_UNIFIED, DEVICE_NAME, FEATURE_SET};
use hidpp::root::{self, FeatureTable, ROOT_INDEX};
use std::time::Duration;
use tracing::{debug, trace};

const PING_TIMEOUT: Duration = Duration::from_millis(500);
const PING_ATTEMPTS: u32 = 4;
const REQ_TIMEOUT: Duration = Duration::from_millis(700);
const REQ_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone)]
pub struct Device {
    pub channel: Channel,
    pub index: u8,
    pub name: String,
    pub protocol: (u8, u8),
    pub features: FeatureTable,
}

impl Device {
    /// Raw call of `func` on a feature by id. Returns the reply parameters.
    pub async fn call(&self, feature_id: u16, func: u8, params: &[u8]) -> Result<Vec<u8>, Error> {
        let idx = self
            .features
            .index_of(feature_id)
            .ok_or(Error::Unsupported)?;
        self.channel
            .request_retry(self.index, idx, func, params, REQ_TIMEOUT, REQ_ATTEMPTS)
            .await
    }

    /// Read the current battery status (UNIFIED_BATTERY getStatus).
    pub async fn battery(&self) -> Result<BatteryStatus, Error> {
        let idx = self
            .features
            .index_of(BATTERY_UNIFIED)
            .ok_or(Error::Unsupported)?;
        let p = self
            .channel
            .request_retry(self.index, idx, 1, &[], REQ_TIMEOUT, 2)
            .await?;
        BatteryStatus::parse(&p).ok_or(Error::Device20(0))
    }
}

#[derive(Debug)]
pub enum Probe {
    Found(Device),
    /// The receiver says no device is paired in this slot.
    Absent,
    /// A device may exist but never answered (asleep / out of range).
    Unresponsive,
}

/// Probe device `index` on `channel`. Read-only: ping, feature enumeration, name.
pub async fn probe(channel: &Channel, index: u8) -> Result<Probe, Error> {
    let protocol = match ping(channel, index).await {
        Ok(p) => p,
        // Other 1.0 errors from a receiver (unknown device 8, resource error 9)
        // mean the slot is empty; "unreachable" codes are transient (above).
        Err(e) if e.is_transient() => return Ok(Probe::Unresponsive),
        Err(Error::Device10(_)) => return Ok(Probe::Absent),
        Err(e) => return Err(e),
    };

    let set_idx = feature_index(channel, index, FEATURE_SET)
        .await?
        .ok_or(Error::Device20(0))?;
    let count = channel
        .request_retry(index, set_idx, 0, &[], REQ_TIMEOUT, REQ_ATTEMPTS)
        .await?
        .first()
        .copied()
        .unwrap_or(0);

    let mut features = FeatureTable::default();
    features.insert(0x0000, ROOT_INDEX, 0);
    for i in 1..=count {
        let p = channel
            .request_retry(index, set_idx, 1, &[i], REQ_TIMEOUT, REQ_ATTEMPTS)
            .await?;
        if let Some((id, _flags, ver)) = root::parse_feature_id(&p) {
            features.insert(id, i, ver);
        }
    }

    let name = read_name(channel, index, &features)
        .await
        .unwrap_or_else(|e| {
            debug!(error = %e, "device name unavailable");
            String::from("(unknown)")
        });
    Ok(Probe::Found(Device {
        channel: channel.clone(),
        index,
        name,
        protocol,
        features,
    }))
}

async fn ping(channel: &Channel, index: u8) -> Result<(u8, u8), Error> {
    let p = channel
        .request_retry(
            index,
            ROOT_INDEX,
            1,
            &[0, 0, 0x5A],
            PING_TIMEOUT,
            PING_ATTEMPTS,
        )
        .await?;
    root::parse_ping(&p).ok_or(Error::Device20(0))
}

async fn feature_index(channel: &Channel, index: u8, id: u16) -> Result<Option<u8>, Error> {
    let p = channel
        .request_retry(
            index,
            ROOT_INDEX,
            0,
            &id.to_be_bytes(),
            REQ_TIMEOUT,
            REQ_ATTEMPTS,
        )
        .await?;
    Ok(root::parse_get_feature(&p))
}

async fn read_name(channel: &Channel, index: u8, features: &FeatureTable) -> Result<String, Error> {
    let Some(idx) = features.index_of(DEVICE_NAME) else {
        return Ok(String::from("(no name feature)"));
    };
    let len = channel
        .request_retry(index, idx, 0, &[], REQ_TIMEOUT, REQ_ATTEMPTS)
        .await?
        .first()
        .copied()
        .unwrap_or(0) as usize;
    let mut name = Vec::with_capacity(len);
    while name.len() < len {
        let chunk = channel
            .request_retry(
                index,
                idx,
                1,
                &[name.len() as u8],
                REQ_TIMEOUT,
                REQ_ATTEMPTS,
            )
            .await?;
        let take = chunk.len().min(len - name.len());
        if take == 0 {
            break;
        }
        name.extend_from_slice(&chunk[..take]);
    }
    trace!(len, "read device name");
    Ok(String::from_utf8_lossy(&name)
        .trim_end_matches('\0')
        .to_owned())
}
