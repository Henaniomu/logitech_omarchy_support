//! HID++ 2.0 protocol: pure encoding/decoding, no I/O.

pub mod battery;
pub mod feature;
pub mod haptic;
pub mod keymap;
pub mod lighting;
pub mod report;
pub mod reprog;
pub mod root;

pub use report::{Frame, Report, ReportError};
