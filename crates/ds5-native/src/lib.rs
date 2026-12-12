//! Native Sony DualSense support: waveform HD haptics, adaptive triggers, motion, touch, lights,
//! speaker and microphone, over USB and Bluetooth, without SDL or Steam Input.
//!
//! # Getting started
//!
//! ```no_run
//! use ds5_native::haptics::effects::{self, Foot, Surface};
//! use ds5_native::protocol::{Rgb, TriggerEffect};
//! use ds5_native::{Controller, Trigger};
//!
//! # fn main() -> Result<(), ds5_native::Error> {
//! let pad = Controller::open_first()?;
//! pad.set_lightbar(Rgb::new(255, 80, 0));
//! pad.set_trigger(Trigger::Right, TriggerEffect::Weapon { start: 4, end: 6, strength: 6 })?;
//! pad.haptics().play(effects::footstep(Surface::Gravel, Foot::Left, 0.8));
//! println!("{:?}", pad.input().buttons);
//! # Ok(())
//! # }
//! ```
//!
//! Games should use [`Hub`], which finds controllers as they connect and keeps one
//! [`Controller`] handle per physical controller across disconnections and transport changes.
//!
//! # Layout
//!
//! - [`Controller`]: an open controller. Input is read on a background thread; output (lights,
//!   triggers, rumble, haptics, speaker audio) is written by a second one. Every method is
//!   non-blocking and safe to call from any thread.
//! - [`haptics`]: the haptics engine and effect library.
//! - [`audio`]: speaker, microphone and the USB audio interface.
//! - [`protocol`]: pure encoders and decoders for every report, usable with your own HID layer.
//! - [`hid`]: device discovery and raw report I/O.
//! - [`session`]: the same driver without threads or I/O, for hosts with their own HID layer
//!   (WebHID, an engine's input system).
//!
//! # Threads and latency
//!
//! Each connection runs an input thread and an output thread (plus an audio thread for USB
//! haptics). The output thread paces Bluetooth haptics at one 32-frame block every 10⅔ ms and
//! never waits on game threads: voices are queued through a lock the mixer only ever tries,
//! and it reads live controls without waiting. Measured onset latency, from [`Haptics::play`] to motion
//! at the accelerometer, is about 30 ms over Bluetooth with the default buffer depth.
//!
//! Hardware coverage is documented in the repository's compatibility matrix.

#![warn(missing_docs)]

pub mod audio;
mod controller;
pub mod haptics;
pub mod hid;
mod hub;
pub mod protocol;
pub mod session;
mod util;

pub use controller::{
    Controller, ControllerInfo, Error, HapticsPath, InputCursor, Options, Stats, Trigger,
};
pub use haptics::Haptics;
pub use hid::{DeviceInfo, Model, Transport};
pub use hub::{Hub, HubEvent};
