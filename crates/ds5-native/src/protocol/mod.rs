//! Wire formats, independent of any operating system or transport.
//!
//! Everything here is pure: it turns bytes into values and values into bytes, allocates
//! nothing on the hot paths, and is covered by unit tests. Use it directly to drive a
//! controller through your own HID layer.

pub mod bt_audio;
pub mod crc;
pub mod feature;
pub mod input;
pub mod output;
pub mod trigger;
pub mod usb_audio;

pub use feature::{Calibration, FirmwareInfo, MacAddress};
pub use input::{Battery, Buttons, ChargeState, InputState, Stick, Touch, TriggerStatus};
pub use output::{
    AudioConfig, AudioOutput, LedBrightness, MicInput, MuteLed, OutputState, PlayerLeds,
    PowerReduction, Rgb, Rumble, TriggerBlock,
};
pub use trigger::TriggerEffect;

/// Sony's USB vendor ID.
pub const VENDOR_SONY: u16 = 0x054C;
/// DualSense product ID.
pub const PRODUCT_DUALSENSE: u16 = 0x0CE6;
/// DualSense Edge product ID.
pub const PRODUCT_DUALSENSE_EDGE: u16 = 0x0DF2;

/// Whether a USB/Bluetooth vendor and product ID pair is a DualSense or DualSense Edge.
pub const fn is_dualsense(vendor: u16, product: u16) -> bool {
    vendor == VENDOR_SONY && (product == PRODUCT_DUALSENSE || product == PRODUCT_DUALSENSE_EDGE)
}
