#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

pub mod audio;
mod controller;
pub mod haptics;
pub mod hid;
mod hub;
pub mod protocol;
mod util;

pub use controller::{
    Controller, ControllerInfo, Error, HapticsPath, InputCursor, Options, Stats, Trigger,
};
pub use haptics::Haptics;
pub use hid::{DeviceInfo, Model, Transport};
pub use hub::{Hub, HubEvent};
