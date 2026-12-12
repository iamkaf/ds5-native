//! Godot 4 GDExtension for ds5-native.
//!
//! Classes: `DualSense`, `DualSenseHaptics`, `DualSenseVoice`, `DualSenseHub` and `DualSenseOfflineEngine`.
//! Everything that can fail reports through Godot's error log and returns null or `false`;
//! nothing unwinds into the engine.

mod dualsense;
mod engine;
mod hub;
mod offline;
mod triggers;
mod voice;

use godot::prelude::*;

struct Ds5NativeExtension;

// SAFETY: this is the standard gdext entry point; Godot calls it once with a matching API.
#[gdextension]
unsafe impl ExtensionLibrary for Ds5NativeExtension {}
