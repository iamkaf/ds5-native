//! Interactive tour of every feature, driven from the controller itself.
//!
//! Options and Create move between pages; PS quits. Each page lists its own buttons.

use std::fmt::Write as _;
use std::io::Write as _;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use ds5_native::haptics::effects::{self, Foot, Gun, Surface, triggers};
use ds5_native::haptics::spatial::Spatial;
use ds5_native::haptics::{Envelope, SourceExt, Voice, synth};
use ds5_native::protocol::input::{TOUCHPAD_HEIGHT, TOUCHPAD_WIDTH};
use ds5_native::protocol::{
    AudioConfig, AudioOutput, Buttons, InputState, MuteLed, PlayerLeds, Rgb, TriggerEffect,
};
use ds5_native::{Controller, Trigger};

const PAGES: [&str; 7] =
    ["Inputs", "Lights", "Adaptive triggers", "Haptic effects", "Weapons", "Rumble vs HD", "Audio"];

const TRIGGER_EFFECTS: [(&str, TriggerEffect); 9] = [
    ("off", TriggerEffect::Off),
    ("feedback from zone 3, strength 6", TriggerEffect::Feedback { start: 3, strength: 6 }),
    ("weapon 2..6, strength 8", TriggerEffect::Weapon { start: 2, end: 6, strength: 8 }),
    (
        "vibration 20 Hz from zone 2",
        TriggerEffect::Vibration { start: 2, amplitude: 6, frequency: 20 },
    ),
    ("slope 1 -> 8", TriggerEffect::Slope { start: 0, end: 9, start_strength: 1, end_strength: 8 }),
    ("bow", TriggerEffect::Bow { start: 1, end: 6, strength: 8, snap: 8 }),
    (
        "galloping",
        TriggerEffect::Galloping { start: 0, end: 9, first_foot: 2, second_foot: 5, frequency: 3 },
    ),
    (
        "machine",
        TriggerEffect::Machine {
            start: 1,
            end: 9,
            amplitude_a: 2,
            amplitude_b: 7,
            frequency: 8,
            period: 4,
        },
    ),
    ("multi-zone feedback", TriggerEffect::MultiFeedback([0, 0, 8, 8, 0, 0, 4, 4, 8, 8])),
];

const SURFACES: [Surface; 9] = [
    Surface::Concrete,
    Surface::Wood,
    Surface::Metal,
    Surface::Grass,
    Surface::Gravel,
    Surface::Sand,
    Surface::Snow,
    Surface::Water,
    Surface::Mud,
];

const GUNS: [Gun; 5] = [Gun::Pistol, Gun::Rifle, Gun::Shotgun, Gun::Smg, Gun::Sniper];

struct State {
    page: usize,
    prev: Buttons,
    log: Vec<String>,
    trigger_index: [usize; 2],
    surface: usize,
    foot: Foot,
    gun: usize,
    automatic: bool,
    fired: bool,
    rain: Option<Voice>,
    engine: Option<Voice>,
    heartbeat: Option<Voice>,
    wind: Option<Voice>,
    auto_fire: Option<Voice>,
    tone: Option<Voice>,
    mic_level: f32,
    speaker_route: bool,
    hue: f32,
    player: u8,
}

fn bar(v: f32, width: usize) -> String {
    let n = ((v.clamp(0.0, 1.0)) * width as f32).round() as usize;
    format!("[{}{}]", "#".repeat(n), ".".repeat(width - n))
}

fn hsv(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    Rgb::new((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn toggle(slot: &mut Option<Voice>, start: impl FnOnce() -> Voice) -> bool {
    match slot.take() {
        Some(v) => {
            v.stop_with_fade(0.3);
            false
        }
        None => {
            *slot = Some(start());
            true
        }
    }
}

impl State {
    fn say(&mut self, msg: impl Into<String>) {
        self.log.push(msg.into());
        if self.log.len() > 6 {
            self.log.remove(0);
        }
    }

    fn stop_page(&mut self, pad: &Controller) {
        for v in [
            &mut self.rain,
            &mut self.engine,
            &mut self.heartbeat,
            &mut self.wind,
            &mut self.auto_fire,
            &mut self.tone,
        ] {
            if let Some(v) = v.take() {
                v.stop();
            }
        }
        pad.set_rumble(0, 0);
        let _ = pad.set_trigger(Trigger::Left, TriggerEffect::Off);
        let _ = pad.set_trigger(Trigger::Right, TriggerEffect::Off);
        pad.microphone().stop();
        self.fired = false;
    }
}

pub fn run(pad: &Controller) -> std::result::Result<ExitCode, Box<dyn std::error::Error>> {
    let mut st = State {
        page: 0,
        prev: pad.input().buttons,
        log: Vec::new(),
        trigger_index: [0, 0],
        surface: 0,
        foot: Foot::Left,
        gun: 0,
        automatic: false,
        fired: false,
        rain: None,
        engine: None,
        heartbeat: None,
        wind: None,
        auto_fire: None,
        tone: None,
        mic_level: 0.0,
        speaker_route: true,
        hue: 0.0,
        player: 1,
    };
    pad.set_player_leds(PlayerLeds::player(1));
    pad.set_lightbar(Rgb::new(0, 40, 255));
    let mut out = String::new();
    let mut last_frame = Instant::now();
    print!("\x1b[?25l");
    loop {
        pad.wait_input(Duration::from_millis(20));
        let s = pad.input();
        let pressed = s.buttons.pressed_since(st.prev);
        st.prev = s.buttons;
        if pressed.contains(Buttons::PS) {
            break;
        }
        if pressed.intersects(Buttons::OPTIONS | Buttons::CREATE) {
            st.stop_page(pad);
            st.page = if pressed.contains(Buttons::OPTIONS) {
                (st.page + 1) % PAGES.len()
            } else {
                (st.page + PAGES.len() - 1) % PAGES.len()
            };
            st.say(format!("page: {}", PAGES[st.page]));
            pad.haptics().play(effects::ui_tick());
        }
        let mut help = String::new();
        match st.page {
            0 => page_inputs(pad, &s, &mut help),
            1 => page_lights(pad, &mut st, &s, pressed, &mut help),
            2 => page_triggers(pad, &mut st, &s, pressed, &mut help),
            3 => page_effects(pad, &mut st, &s, pressed, &mut help),
            4 => page_weapons(pad, &mut st, &s, pressed, &mut help),
            5 => page_rumble(pad, &s, &mut help),
            _ => page_audio(pad, &mut st, pressed, &mut help),
        }
        if last_frame.elapsed() >= Duration::from_millis(50) {
            last_frame = Instant::now();
            out.clear();
            out.push_str("\x1b[H\x1b[2J");
            let _ = writeln!(
                out,
                "ds5-diag demo  —  page {}/{}: {}",
                st.page + 1,
                PAGES.len(),
                PAGES[st.page]
            );
            let _ = writeln!(out, "Options: next page   Create: previous page   PS: quit\n");
            out.push_str(&help);
            let _ = writeln!(
                out,
                "\nhaptics {:?}, {} voices",
                pad.haptics_path(),
                pad.haptics().active_voices()
            );
            for l in &st.log {
                let _ = writeln!(out, "  {l}");
            }
            print!("{out}");
            let _ = std::io::stdout().flush();
        }
        if !pad.is_connected() {
            println!("\ncontroller disconnected");
            break;
        }
    }
    st.stop_page(pad);
    print!("\x1b[?25h");
    Ok(ExitCode::SUCCESS)
}

fn page_inputs(pad: &Controller, s: &InputState, h: &mut String) {
    let (gyro, accel) = pad.motion();
    let (lx, ly) = s.left_stick.normalized();
    let (rx, ry) = s.right_stick.normalized();
    let _ = writeln!(h, "left stick  {lx:+.2} {ly:+.2}    right stick {rx:+.2} {ry:+.2}");
    let _ = writeln!(
        h,
        "L2 {} {:3}   R2 {} {:3}",
        bar(s.l2 as f32 / 255.0, 20),
        s.l2,
        bar(s.r2 as f32 / 255.0, 20),
        s.r2
    );
    let _ = writeln!(h, "buttons     {:?}", s.buttons);
    let _ = writeln!(h, "gyro °/s    {:+8.1} {:+8.1} {:+8.1}", gyro[0], gyro[1], gyro[2]);
    let _ = writeln!(h, "accel g     {:+6.2} {:+6.2} {:+6.2}", accel[0], accel[1], accel[2]);
    for t in &s.touches {
        if t.active {
            let _ = writeln!(
                h,
                "touch #{:<3}  x {:.2}  y {:.2}",
                t.id,
                t.x as f32 / TOUCHPAD_WIDTH as f32,
                t.y as f32 / TOUCHPAD_HEIGHT as f32
            );
        }
    }
    let _ = writeln!(
        h,
        "battery     {}% {:?}   headphones {}  mic {}  muted {}",
        s.battery.percent, s.battery.state, s.headphones, s.external_mic, s.mic_muted
    );
    let _ = writeln!(h, "\nTilt the controller: the lightbar follows gravity.");
    let c = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 127.5) as u8;
    pad.set_lightbar(Rgb::new(c(accel[0]), c(accel[1]), c(accel[2])));
}

fn page_lights(pad: &Controller, st: &mut State, s: &InputState, p: Buttons, h: &mut String) {
    let _ = writeln!(h, "Touchpad x: lightbar hue   Cross: next player LEDs   Circle: mute LED");
    if let Some(t) = s.touches.iter().find(|t| t.active) {
        st.hue = t.x as f32 / TOUCHPAD_WIDTH as f32;
        pad.set_lightbar(hsv(st.hue));
    }
    if p.contains(Buttons::CROSS) {
        st.player = st.player % 4 + 1;
        pad.set_player_leds(PlayerLeds::player(st.player));
        st.say(format!("player {}", st.player));
    }
    if p.contains(Buttons::CIRCLE) {
        let next = match pad.output_state().mute_led {
            Some(MuteLed::On) => MuteLed::Pulse,
            Some(MuteLed::Pulse) => MuteLed::Off,
            _ => MuteLed::On,
        };
        pad.set_mute_led(next);
        st.say(format!("mute LED {next:?}"));
    }
    let _ = writeln!(
        h,
        "\nhue {:.2}  lightbar {:?}  player {}",
        st.hue,
        pad.output_state().lightbar,
        st.player
    );
}

fn page_triggers(pad: &Controller, st: &mut State, s: &InputState, p: Buttons, h: &mut String) {
    let _ = writeln!(h, "L1: next L2 effect   R1: next R2 effect   then press the triggers\n");
    for (i, (button, trigger)) in
        [(Buttons::L1, Trigger::Left), (Buttons::R1, Trigger::Right)].into_iter().enumerate()
    {
        if p.contains(button) {
            st.trigger_index[i] = (st.trigger_index[i] + 1) % TRIGGER_EFFECTS.len();
            let (name, effect) = TRIGGER_EFFECTS[st.trigger_index[i]];
            let _ = pad.set_trigger(trigger, effect);
            st.say(format!("{trigger:?}: {name}"));
        }
    }
    let _ = writeln!(
        h,
        "L2 {:<36} {} status {:02X}",
        TRIGGER_EFFECTS[st.trigger_index[0]].0,
        bar(s.l2 as f32 / 255.0, 16),
        s.trigger_status[1].0
    );
    let _ = writeln!(
        h,
        "R2 {:<36} {} status {:02X}",
        TRIGGER_EFFECTS[st.trigger_index[1]].0,
        bar(s.r2 as f32 / 255.0, 16),
        s.trigger_status[0].0
    );
}

fn page_effects(pad: &Controller, st: &mut State, s: &InputState, p: Buttons, h: &mut String) {
    let hp = pad.haptics();
    let _ = writeln!(h, "Cross: footstep ({:?})   D-pad up/down: surface", SURFACES[st.surface]);
    let _ =
        writeln!(h, "Circle: impact   Square: thunder   Triangle: explosion (right stick aims it)");
    let _ = writeln!(h, "L1: rain (L2 = intensity)   R1: engine (R2 = throttle)");
    let _ = writeln!(h, "D-pad left: heartbeat   D-pad right: wind   Touchpad click: UI confirm");
    if p.contains(Buttons::DOWN) {
        st.surface = (st.surface + 1) % SURFACES.len();
        st.say(format!("surface {:?}", SURFACES[st.surface]));
    }
    if p.contains(Buttons::UP) {
        st.surface = (st.surface + SURFACES.len() - 1) % SURFACES.len();
        st.say(format!("surface {:?}", SURFACES[st.surface]));
    }
    if p.contains(Buttons::CROSS) {
        hp.play(effects::footstep(SURFACES[st.surface], st.foot, 0.8));
        st.foot = if st.foot == Foot::Left { Foot::Right } else { Foot::Left };
    }
    if p.contains(Buttons::CIRCLE) {
        hp.play(effects::impact(0.9));
    }
    if p.contains(Buttons::SQUARE) {
        hp.play(effects::thunder());
    }
    if p.contains(Buttons::TRIANGLE) {
        let (x, y) = s.right_stick.normalized();
        let azimuth = x.atan2(-y);
        let v = hp.play(effects::explosion(1.0));
        Spatial::from_azimuth(azimuth).apply(&v);
        st.say(format!("explosion at {:.0}°", azimuth.to_degrees()));
    }
    if p.contains(Buttons::TOUCHPAD) {
        hp.play(effects::ui_confirm());
    }
    if p.contains(Buttons::L1) {
        let on = toggle(&mut st.rain, || hp.play(effects::rain(1.0)));
        st.say(format!("rain {}", if on { "on" } else { "off" }));
    }
    if p.contains(Buttons::R1) {
        let on = toggle(&mut st.engine, || hp.play(effects::engine(900.0)));
        st.say(format!("engine {}", if on { "on" } else { "off" }));
    }
    if p.contains(Buttons::LEFT) {
        let on = toggle(&mut st.heartbeat, || hp.play(effects::heartbeat(70.0)));
        st.say(format!("heartbeat {}", if on { "on" } else { "off" }));
    }
    if p.contains(Buttons::RIGHT) {
        let on = toggle(&mut st.wind, || hp.play(effects::wind(0.8)));
        st.say(format!("wind {}", if on { "on" } else { "off" }));
    }
    if let Some(v) = &st.rain {
        v.set_param(0, 0.05 + s.l2 as f32 / 255.0);
    }
    if let Some(v) = &st.engine {
        let throttle = s.r2 as f32 / 255.0;
        v.set_param(0, 900.0 + throttle * 6000.0);
        v.set_param(1, throttle);
    }
}

fn page_weapons(pad: &Controller, st: &mut State, s: &InputState, p: Buttons, h: &mut String) {
    let gun = GUNS[st.gun];
    let _ = writeln!(
        h,
        "R2: fire {gun:?} ({})",
        if st.automatic { "automatic" } else { "semi-automatic" }
    );
    let _ = writeln!(h, "R1: next gun   L1: toggle automatic   Square: reload   Cross: dry fire");
    if p.contains(Buttons::R1) {
        st.gun = (st.gun + 1) % GUNS.len();
        st.say(format!("gun {:?}", GUNS[st.gun]));
    }
    if p.contains(Buttons::L1) {
        st.automatic = !st.automatic;
        if let Some(v) = st.auto_fire.take() {
            v.stop();
        }
    }
    let effect = if st.automatic { triggers::automatic(900.0) } else { triggers::pistol() };
    if pad.output_state().right_trigger.0 != effect.encode().unwrap_or_default() {
        let _ = pad.set_trigger(Trigger::Right, effect);
    }
    // Fire when the trigger passes the weapon effect's break point (zone 6 of 10).
    let pulled = s.r2 > 170;
    if st.automatic {
        match (pulled, st.auto_fire.is_some()) {
            (true, false) => {
                st.auto_fire = Some(pad.haptics().play(effects::automatic_fire(Gun::Smg, 900.0)))
            }
            (false, true) => {
                if let Some(v) = st.auto_fire.take() {
                    v.stop();
                }
            }
            _ => {}
        }
    } else if pulled && !st.fired {
        pad.haptics().play(effects::gunshot(GUNS[st.gun]));
        st.fired = true;
    } else if s.r2 < 80 {
        st.fired = false;
    }
    if p.contains(Buttons::SQUARE) {
        pad.haptics().play(effects::reload());
    }
    if p.contains(Buttons::CROSS) {
        pad.haptics().play(effects::dry_fire());
    }
    let _ = writeln!(h, "\nR2 {}", bar(s.r2 as f32 / 255.0, 30));
}

fn page_rumble(pad: &Controller, s: &InputState, h: &mut String) {
    let _ = writeln!(h, "L2/R2: classic rumble motors (low/high)");
    let _ = writeln!(h, "Cross: the same as an HD sweep 30 -> 300 Hz   Circle: HD 60 Hz pulse");
    pad.set_rumble(s.l2, s.r2);
    let p = s.buttons;
    if p.contains(Buttons::CROSS) && pad.haptics().active_voices() == 0 {
        pad.haptics().play(synth::sweep(30.0, 300.0, 1.2).gain(0.8));
    }
    if p.contains(Buttons::CIRCLE) && pad.haptics().active_voices() == 0 {
        pad.haptics()
            .play(synth::sine(60.0).envelope(Envelope::percussive(0.005, 0.25)).repeat(3, 0.1));
    }
    let _ = writeln!(
        h,
        "\nlow {}  high {}",
        bar(s.l2 as f32 / 255.0, 20),
        bar(s.r2 as f32 / 255.0, 20)
    );
    let _ = writeln!(h, "Rumble silences HD haptics while held; release the triggers to compare.");
}

fn page_audio(pad: &Controller, st: &mut State, p: Buttons, h: &mut String) {
    let status = pad.audio_status();
    let _ = writeln!(h, "Cross: chime   Circle: 440 Hz tone on/off   Square: microphone on/off");
    let _ = writeln!(
        h,
        "Triangle: route to {}",
        if st.speaker_route { "headphones" } else { "speaker" }
    );
    let _ = writeln!(
        h,
        "speaker {}  microphone {}  {}",
        status.speaker,
        status.microphone,
        status.error.unwrap_or_default()
    );
    let sp = pad.speaker();
    if p.contains(Buttons::CROSS) {
        sp.play(
            synth::sine(880.0)
                .envelope(Envelope::percussive(0.005, 0.6))
                .mix(
                    synth::sine(1320.0)
                        .envelope(Envelope::percussive(0.005, 0.4))
                        .gain(0.5)
                        .delay(0.12),
                )
                .gain(0.5),
        );
    }
    if p.contains(Buttons::CIRCLE) {
        let on = toggle(&mut st.tone, || sp.play(synth::sine(440.0).gain(0.3)));
        st.say(format!("tone {}", if on { "on" } else { "off" }));
    }
    if p.contains(Buttons::TRIANGLE) {
        st.speaker_route = !st.speaker_route;
        pad.set_audio(AudioConfig {
            output: if st.speaker_route { AudioOutput::Speaker } else { AudioOutput::Headphones },
            ..AudioConfig::default()
        });
        st.say(format!("routing: {}", if st.speaker_route { "speaker" } else { "headphones" }));
    }
    let mic = pad.microphone();
    if p.contains(Buttons::SQUARE) {
        if mic.is_capturing() {
            mic.stop();
        } else {
            mic.start();
        }
    }
    if mic.is_capturing() {
        let mut buf = [0.0f32; 4800];
        let n = mic.read(&mut buf);
        if n > 0 {
            let peak = buf[..n].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            st.mic_level = st.mic_level * 0.7 + peak * 0.3;
        }
        let _ = writeln!(h, "\nmic {}", bar(st.mic_level * 4.0, 30));
    }
}
