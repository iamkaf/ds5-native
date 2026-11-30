//! Connects to the first controller, prints what it reports, and plays a few effects.

use std::time::Duration;

use ds5_native::haptics::effects::{self, Foot, Surface};
use ds5_native::protocol::{PlayerLeds, Rgb, TriggerEffect};
use ds5_native::{Controller, Trigger};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pad = Controller::open_first()?;
    println!("{:#?}", pad.info());
    println!("haptics path: {:?}", pad.haptics_path());

    pad.set_lightbar(Rgb::new(255, 80, 0));
    pad.set_player_leds(PlayerLeds::player(1));
    pad.set_trigger(Trigger::Right, TriggerEffect::Weapon { start: 4, end: 6, strength: 6 })?;

    let haptics = pad.haptics();
    for i in 0..6 {
        let foot = if i % 2 == 0 { Foot::Left } else { Foot::Right };
        haptics.play(effects::footstep(Surface::Gravel, foot, 0.8));
        std::thread::sleep(Duration::from_millis(450));
    }
    haptics.play(effects::explosion(1.0));
    std::thread::sleep(Duration::from_secs(2));

    let s = pad.input();
    println!("battery {:?}, buttons {:?}", s.battery, s.buttons);
    println!("{:?}", pad.stats());
    Ok(())
}
