//! A game loop: hotplug through `Hub`, input edges, haptics tied to movement, and a weapon
//! whose trigger and haptics stay in sync.
//!
//! Walk with the left stick (footsteps alternate grips and speed up as you push further),
//! fire with R2, and unplug or re-pair the controller at any time. Press PS to quit.

use std::time::{Duration, Instant};

use ds5_native::haptics::effects::{self, Foot, Gun, Surface, triggers};
use ds5_native::protocol::{Buttons, PlayerLeds, Rgb};
use ds5_native::{Hub, HubEvent, Trigger};

fn main() {
    let hub = Hub::new();
    println!("waiting for a controller...");
    let mut prev = Buttons::NONE;
    let mut next_step = Instant::now();
    let mut foot = Foot::Left;
    let mut fired = false;
    loop {
        for event in hub.poll_events() {
            match event {
                HubEvent::Connected(pad) | HubEvent::Reconnected(pad) => {
                    println!("connected: {:?}", pad.info().map(|i| i.transport));
                    pad.set_lightbar(Rgb::new(0, 120, 255));
                    pad.set_player_leds(PlayerLeds::player(1));
                    let _ = pad.set_trigger(Trigger::Right, triggers::pistol());
                }
                HubEvent::Disconnected(_) => println!("disconnected; plug it back in"),
                HubEvent::OpenFailed { error, .. } => eprintln!("cannot open controller: {error}"),
                _ => {}
            }
        }
        let Some(pad) = hub.connected().into_iter().next() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let s = pad.input();
        let pressed = s.buttons.pressed_since(prev);
        prev = s.buttons;
        if pressed.contains(Buttons::PS) {
            break;
        }

        // Footsteps: cadence follows how far the stick is pushed.
        let (x, y) = s.left_stick.normalized();
        let speed = (x * x + y * y).sqrt();
        if speed > 0.25 && Instant::now() >= next_step {
            pad.haptics().play(effects::footstep(Surface::Gravel, foot, speed));
            foot = if foot == Foot::Left { Foot::Right } else { Foot::Left };
            next_step = Instant::now() + Duration::from_secs_f32(0.65 - 0.3 * speed);
        }

        // The pistol effect breaks around zone 6 of 10; fire the shot as the trigger crosses it.
        if s.r2 > 170 && !fired {
            pad.haptics().play(effects::gunshot(Gun::Pistol));
            fired = true;
        } else if s.r2 < 80 {
            fired = false;
        }

        std::thread::sleep(Duration::from_millis(8));
    }
}
