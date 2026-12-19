//! hidraw transport for Logitech HID++ devices: discovery, async channel,
//! device probing and kernel hotplug events.

pub mod channel;
pub mod device;
pub mod discover;
pub mod hotplug;

pub use channel::{Channel, Error, Event};
pub use device::{probe, Device, Probe};
pub use discover::{scan, Kind, Node};
