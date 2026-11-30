//! Authoring haptics: compose a custom effect, load a recorded clip, steer a continuous effect
//! live, and place an effect in space.
//!
//! Optionally pass a WAV file (mono, stereo or 4-channel) to play it as a haptic clip.

use std::time::Duration;

use ds5_native::Controller;
use ds5_native::haptics::effects;
use ds5_native::haptics::spatial::Spatial;
use ds5_native::haptics::{Clip, Envelope, SourceExt, synth};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pad = Controller::open_first()?;
    let haptics = pad.haptics();

    // 1. A custom "power-up": a rising sweep with a shimmer, then a solid landing thump.
    let power_up = synth::sweep(40.0, 220.0, 0.6)
        .envelope(Envelope::adsr(0.05, 0.0, 1.0, 0.5, 0.05))
        .mix(synth::triangle(180.0).tremolo(12.0, 1.0).gain(0.3).duration(0.6))
        .then(synth::ping(55.0, 0.25))
        .gain(0.9);
    haptics.play(power_up);
    std::thread::sleep(Duration::from_millis(1200));

    // 2. A recorded clip, if given.
    if let Some(path) = std::env::args().nth(1) {
        let clip = Clip::from_wav(&std::fs::read(path)?)?;
        println!("clip: {:.2} s at {} Hz", clip.duration(), clip.rate());
        haptics.play(clip.play());
        std::thread::sleep(Duration::from_secs_f32(clip.duration() + 0.2));
    }

    // 3. A continuous effect steered in real time: an engine revving up and down.
    let engine = haptics.play(effects::engine(800.0));
    for i in 0..200 {
        let t = i as f32 / 100.0;
        let throttle = (t * std::f32::consts::PI).sin().abs();
        engine.set_param(0, 800.0 + 5000.0 * throttle);
        engine.set_param(1, throttle);
        std::thread::sleep(Duration::from_millis(10));
    }
    engine.stop_with_fade(0.3);

    // 4. An explosion sweeping from left to right around the player.
    for deg in [-90.0f32, -30.0, 30.0, 90.0] {
        let v = haptics.play(effects::impact(0.8));
        Spatial::from_azimuth(deg.to_radians()).apply(&v);
        std::thread::sleep(Duration::from_millis(350));
    }
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}
