//! Parity of the freestanding C layer (`freestanding/ds5p.c`) with this crate.
//!
//! Builds `freestanding/test/vectors.c` with the system's C compiler (`$CC`, else `cc`), asks it
//! and the crate the same questions (CRCs, input reports, trigger effects, output and haptics
//! reports, quantization, feature reports, and whole sessions with lights, rumble and haptics
//! streams), and requires the same bytes. Skipped, saying so, where there is no C compiler.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use ds5_native::haptics::{Frame, RenderContext, Source, Status};
use ds5_native::protocol::bt_audio::{self, BufferDepth};
use ds5_native::protocol::input::{self, InputError};
use ds5_native::protocol::output::{self, EncodeOptions};
use ds5_native::protocol::usb_audio::{self, Upsampler};
use ds5_native::protocol::{
    AudioConfig, AudioOutput, Calibration, ChargeState, FirmwareInfo, LedBrightness, MicInput,
    MuteLed, OutputState, PlayerLeds, PowerReduction, Rgb, Rumble, TriggerBlock, TriggerEffect,
    crc,
};
use ds5_native::session::{Poll, Session, SessionHaptics};
use ds5_native::{Model, Transport};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../freestanding")
}

fn build() -> Option<PathBuf> {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let exe = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ds5p-vectors");
    let status = Command::new(&cc)
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-o"])
        .arg(&exe)
        .arg(root().join("test/vectors.c"))
        .arg(root().join("ds5p.c"))
        .status();
    match status {
        Ok(s) if s.success() => Some(exe),
        Ok(s) => panic!("{cc} failed to build the C layer: {s}"),
        Err(e) => {
            eprintln!("skipped: no C compiler ({cc}: {e})");
            None
        }
    }
}

/// A small deterministic generator, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    fn byte(&mut self) -> u8 {
        self.next() as u8
    }
    fn chance(&mut self, one_in: u32) -> bool {
        self.below(one_in) == 0
    }
}

fn hex(b: &[u8]) -> String {
    if b.is_empty() {
        return "-".into();
    }
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// What the C side must answer: the exact line, or numbers within a tolerance.
enum Want {
    Exact(String),
    Near(Vec<i64>, i64),
}

#[derive(Default)]
struct Cases {
    ask: Vec<String>,
    want: Vec<Want>,
}

impl Cases {
    fn exact(&mut self, ask: String, want: String) {
        self.ask.push(ask);
        self.want.push(Want::Exact(want));
    }
}

// ---- states, as the C side reads them ----

struct State(OutputState);

impl State {
    fn random(r: &mut Rng) -> State {
        let mut o = OutputState::default();
        if r.chance(2) {
            o.rumble = Rumble { low: r.byte(), high: if r.chance(3) { 0 } else { r.byte() } };
        }
        if r.chance(2) {
            o.left_trigger = TriggerBlock(random_block(r));
        }
        if r.chance(2) {
            o.right_trigger = TriggerBlock(random_block(r));
        }
        if r.chance(2) {
            o.lightbar = Some(Rgb::new(r.byte(), r.byte(), r.byte()));
        }
        if r.chance(2) {
            o.player_leds = Some(PlayerLeds { mask: r.byte(), instant: r.chance(2) });
        }
        if r.chance(3) {
            o.led_brightness = Some(
                [LedBrightness::High, LedBrightness::Medium, LedBrightness::Low]
                    [r.below(3) as usize],
            );
        }
        if r.chance(3) {
            o.mute_led = Some([MuteLed::Off, MuteLed::On, MuteLed::Pulse][r.below(3) as usize]);
        }
        if r.chance(3) {
            o.audio = Some(AudioConfig {
                output: [
                    AudioOutput::Headphones,
                    AudioOutput::HeadphonesMonoLeft,
                    AudioOutput::HeadphonesAndSpeaker,
                    AudioOutput::Speaker,
                ][r.below(4) as usize],
                mic_input: [MicInput::Auto, MicInput::Internal, MicInput::External]
                    [r.below(3) as usize],
                headphone_volume: r.byte(),
                speaker_volume: r.byte(),
                mic_volume: r.byte(),
                speaker_preamp: r.byte(),
                mic_muted: r.chance(2),
            });
        }
        if r.chance(3) {
            o.power_reduction = Some(PowerReduction { grips: r.byte(), triggers: r.byte() });
        }
        State(o)
    }

    /// A state one group away from `self`, as a game changes it from tick to tick.
    fn nudge(&self, r: &mut Rng) -> State {
        let mut o = self.0;
        let other = State::random(r).0;
        match r.below(9) {
            0 => o.rumble = other.rumble,
            1 => o.left_trigger = other.left_trigger,
            2 => o.right_trigger = other.right_trigger,
            3 => o.lightbar = other.lightbar,
            4 => o.player_leds = other.player_leds,
            5 => o.led_brightness = other.led_brightness,
            6 => o.mute_led = other.mute_led,
            7 => o.audio = other.audio,
            _ => o.power_reduction = other.power_reduction,
        }
        State(o)
    }

    fn line(&self) -> String {
        let o = &self.0;
        let mut own = 0;
        let (mut rgb, mut leds, mut bright, mut mute) = ([0u8; 3], (0, 0), 0, 0);
        let mut audio = [0u8; 7];
        let mut power = (0, 0);
        if let Some(c) = o.lightbar {
            own |= 1;
            rgb = [c.r, c.g, c.b];
        }
        if let Some(l) = o.player_leds {
            own |= 2;
            leds = (l.mask, l.instant as u8);
        }
        if let Some(b) = o.led_brightness {
            own |= 4;
            bright = b as u8;
        }
        if let Some(m) = o.mute_led {
            own |= 8;
            mute = m as u8;
        }
        if let Some(a) = o.audio {
            own |= 16;
            audio = [
                a.output as u8,
                a.mic_input as u8,
                a.headphone_volume,
                a.speaker_volume,
                a.mic_volume,
                a.speaker_preamp,
                a.mic_muted as u8,
            ];
        }
        if let Some(p) = o.power_reduction {
            own |= 32;
            power = (p.grips, p.triggers);
        }
        let mut s = format!(
            "{} {} {} {} {own} {} {} {} {} {} {bright} {mute}",
            o.rumble.low,
            o.rumble.high,
            hex(&o.left_trigger.0),
            hex(&o.right_trigger.0),
            rgb[0],
            rgb[1],
            rgb[2],
            leds.0,
            leds.1
        );
        for a in audio {
            let _ = write!(s, " {a}");
        }
        let _ = write!(s, " {} {}", power.0, power.1);
        s
    }
}

fn random_block(r: &mut Rng) -> [u8; 11] {
    if r.chance(3) {
        return core::array::from_fn(|_| r.byte());
    }
    let e = match r.below(4) {
        0 => TriggerEffect::Feedback { start: r.below(10) as u8, strength: r.below(9) as u8 },
        1 => TriggerEffect::Weapon { start: 2 + r.below(6) as u8, end: 8, strength: 8 },
        2 => TriggerEffect::Vibration { start: 0, amplitude: 4, frequency: r.byte() },
        _ => TriggerEffect::Off,
    };
    e.encode().unwrap()
}

// ---- the questions ----

fn crcs(c: &mut Cases, r: &mut Rng) {
    for n in 0..200 {
        let data: Vec<u8> = (0..n).map(|_| r.byte()).collect();
        let seed = [crc::SEED_INPUT, crc::SEED_OUTPUT, crc::SEED_FEATURE][r.below(3) as usize];
        c.exact(format!("crc {seed} {}", hex(&data)), format!("{:08x}", crc::crc32(seed, &data)));
    }
}

fn input_line(s: &ds5_native::protocol::InputState) -> String {
    let mut l = format!(
        "ok {} {} {} {} {} {} {} {} {}",
        s.left_stick.x,
        s.left_stick.y,
        s.right_stick.x,
        s.right_stick.y,
        s.l2,
        s.r2,
        s.counter,
        s.full as u8,
        s.buttons.bits()
    );
    for v in s.gyro.iter().chain(s.accel.iter()) {
        let _ = write!(l, " {v}");
    }
    let _ = write!(l, " {}", s.sensor_timestamp);
    for t in s.touches {
        let _ = write!(l, " {} {} {} {}", t.active as u8, t.id, t.x, t.y);
    }
    let (charge, raw) = match s.battery.state {
        ChargeState::Discharging => (0, 0),
        ChargeState::Charging => (1, 0),
        ChargeState::Full => (2, 0),
        ChargeState::Error => (3, 0),
        ChargeState::Unknown(n) => (4, n),
    };
    let _ = write!(
        l,
        " {} {} {} {charge} {raw} {} {} {}",
        s.trigger_status[0].0,
        s.trigger_status[1].0,
        s.battery.percent,
        s.headphones as u8,
        s.external_mic as u8,
        s.mic_muted as u8
    );
    l
}

fn parses(c: &mut Cases, r: &mut Rng) {
    for _ in 0..4000 {
        let report: Vec<u8> = match r.below(6) {
            0 | 1 => {
                let mut v: Vec<u8> = (0..64).map(|_| r.byte()).collect();
                v[0] = 0x01;
                v
            }
            2 | 3 => {
                let mut v: Vec<u8> = (0..78).map(|_| r.byte()).collect();
                v[0] = 0x31;
                if r.chance(2) {
                    v[1] &= !0x02;
                }
                if !r.chance(8) {
                    crc::seal(crc::SEED_INPUT, &mut v);
                }
                v
            }
            4 => {
                let n = r.below(80) as usize;
                let mut v: Vec<u8> = (0..n).map(|_| r.byte()).collect();
                if n > 0 && r.chance(2) {
                    v[0] = [0x01, 0x31][r.below(2) as usize];
                }
                v
            }
            _ => {
                let mut v: Vec<u8> = (0..10 + r.below(54)).map(|_| r.byte()).collect();
                v[0] = 0x01;
                v
            }
        };
        let want = match input::parse(&report) {
            Ok(s) => input_line(&s),
            Err(InputError::UnknownReport(_)) => "err -1".into(),
            Err(InputError::Truncated) => "err -2".into(),
            Err(InputError::BadCrc) => "err -3".into(),
            Err(InputError::MicAudio) => "err -4".into(),
        };
        c.exact(format!("parse {}", hex(&report)), want);
    }
}

fn trigger(c: &mut Cases, name: &str, args: &[u8], e: TriggerEffect) {
    let ask = args.iter().fold(format!("trig {name}"), |mut s, a| {
        let _ = write!(s, " {a}");
        s
    });
    let want = e.encode().map_or_else(|_| "err".to_string(), |b| hex(&b));
    c.exact(ask, want);
}

fn triggers(c: &mut Cases, r: &mut Rng) {
    use TriggerEffect::*;
    trigger(c, "off", &[], Off);
    for start in 0..=10 {
        for strength in 0..=9 {
            trigger(c, "feedback", &[start, strength], Feedback { start, strength });
        }
    }
    for start in 0..=9 {
        for end in 0..=9 {
            for strength in 0..=9 {
                trigger(c, "weapon", &[start, end, strength], Weapon { start, end, strength });
            }
        }
    }
    for start in 0..=10 {
        for amplitude in 0..=9 {
            for frequency in [0, 1, 30, 255] {
                let e = Vibration { start, amplitude, frequency };
                trigger(c, "vibration", &[start, amplitude, frequency], e);
            }
        }
    }
    for start in 0..=9 {
        for end in 0..=10 {
            for start_strength in 0..=9 {
                for end_strength in 0..=9 {
                    let e = Slope { start, end, start_strength, end_strength };
                    trigger(c, "slope", &[start, end, start_strength, end_strength], e);
                }
            }
        }
    }
    for start in 0..=8 {
        for end in 0..=9 {
            for strength in 0..=9 {
                for snap in 0..=9 {
                    trigger(
                        c,
                        "bow",
                        &[start, end, strength, snap],
                        Bow { start, end, strength, snap },
                    );
                }
            }
        }
    }
    for start in 0..=9 {
        for end in 0..=10 {
            for first_foot in 0..=7 {
                for second_foot in 0..=8 {
                    for frequency in [0, 3] {
                        let e = Galloping { start, end, first_foot, second_foot, frequency };
                        let a = [start, end, first_foot, second_foot, frequency];
                        trigger(c, "galloping", &a, e);
                    }
                }
            }
        }
    }
    for start in 0..=9 {
        for end in 0..=10 {
            for amplitude_a in 0..=8 {
                for amplitude_b in [0, 3, 7, 8] {
                    for frequency in [0, 5] {
                        let e =
                            Machine { start, end, amplitude_a, amplitude_b, frequency, period: 3 };
                        let a = [start, end, amplitude_a, amplitude_b, frequency, 3];
                        trigger(c, "machine", &a, e);
                    }
                }
            }
        }
    }
    for _ in 0..3000 {
        let top = if r.chance(4) { 10 } else { 9 };
        let z: [u8; 10] = core::array::from_fn(|_| r.below(top) as u8);
        trigger(c, "multi_feedback", &z, MultiFeedback(z));
        let frequency = if r.chance(5) { 0 } else { r.byte() };
        let mut a = vec![frequency];
        a.extend_from_slice(&z);
        trigger(c, "multi_vibration", &a, MultiVibration { frequency, amplitude: z });
    }
}

fn encodes(c: &mut Cases, r: &mut Rng) {
    for _ in 0..6000 {
        let now = State::random(r);
        let prev = if r.chance(4) {
            None
        } else if r.chance(2) {
            Some(now.nudge(r))
        } else {
            Some(State::random(r))
        };
        let options = EncodeOptions { vibration_v2: r.chance(2), release_leds: r.chance(4) };
        let mut block = [0u8; output::COMMON_SIZE];
        now.0.encode_common(prev.as_ref().map(|p| &p.0), options, &mut block);
        let p = prev.as_ref().map_or("-".to_string(), State::line);
        let ask = format!(
            "enc {} {} {} {p}",
            options.vibration_v2 as u8,
            options.release_leds as u8,
            now.line()
        );
        c.exact(ask, hex(&block));
        let edge = r.chance(2);
        let usb = if edge {
            output::usb_report_edge(&block).to_vec()
        } else {
            output::usb_report(&block).to_vec()
        };
        c.exact(format!("usb {} {}", edge as u8, hex(&block)), hex(&usb));
        let seq = r.byte();
        c.exact(format!("bt {seq} {}", hex(&block)), hex(&output::bt_report(&block, seq)));
    }
}

fn haptics(c: &mut Cases, r: &mut Rng) {
    for _ in 0..2000 {
        let frames: [[i8; 2]; 32] = core::array::from_fn(|_| [r.byte() as i8, r.byte() as i8]);
        let flat: Vec<u8> = frames.iter().flat_map(|f| [f[0] as u8, f[1] as u8]).collect();
        let (seq, counter, depth, mic) = (r.byte(), r.byte(), r.byte(), r.chance(2));
        let report = bt_audio::haptics_report(&frames, seq, counter, BufferDepth::Raw(depth), mic);
        let ask = format!("hap {seq} {counter} {depth} {} {}", mic as u8, hex(&flat));
        c.exact(ask, hex(&report));
    }
    for s in i16::MIN..=i16::MAX {
        c.exact(format!("q {s}"), bt_audio::quantize(s as f32 / 32768.0).to_string());
    }
}

fn upsamples(c: &mut Cases, r: &mut Rng) {
    for rate in [usb_audio::RATE, 44_100, 96_000, 8_000, 3_000, 1_000, 47_999, 0, 200_000] {
        let mut u = Upsampler::new(rate);
        c.exact(format!("unew {rate}"), ".".into());
        for _ in 0..60 {
            let n = r.below(80) as usize;
            let silent = r.chance(5);
            let peak = [32767, 3000, 300][r.below(3) as usize];
            let frames: Vec<[i16; 2]> = (0..n)
                .map(|_| {
                    let mut v = || (r.below(2 * peak + 1) as i32 - peak as i32) as i16;
                    if silent { [0, 0] } else { [v(), v()] }
                })
                .collect();
            let mut out = Vec::new();
            u.push(&frames, |f| out.extend(f.iter().flat_map(|s| s.to_le_bytes())));
            let bytes: Vec<u8> = frames.iter().flatten().flat_map(|s| s.to_le_bytes()).collect();
            let ask = if silent { format!("up {n} -") } else { format!("up {n} {}", hex(&bytes)) };
            c.exact(ask, hex(&out));
        }
    }
}

fn features(c: &mut Cases, r: &mut Rng) {
    for _ in 0..2000 {
        let mut f: Vec<u8> = (0..41).map(|_| r.byte()).collect();
        f[0] = 0x05;
        let put = |f: &mut Vec<u8>, i: usize, v: i16| f[i..i + 2].copy_from_slice(&v.to_le_bytes());
        if r.chance(2) {
            // Plausible numbers, like a real controller's, else random bytes.
            for a in 0..3 {
                let bias = r.below(41) as i16 - 20;
                put(&mut f, 1 + 2 * a, bias);
                put(&mut f, 7 + 4 * a, bias + 8000 + r.below(800) as i16);
                put(&mut f, 9 + 4 * a, bias - 8000 - r.below(800) as i16);
                put(&mut f, 23 + 4 * a, 8192 + r.below(200) as i16);
                put(&mut f, 25 + 4 * a, -8192 - r.below(200) as i16);
            }
            put(&mut f, 19, 540);
            put(&mut f, 21, 540);
        }
        if r.chance(10) {
            f[19..23].fill(0);
        }
        if r.chance(20) {
            f.truncate(r.below(41) as usize);
        }
        let raw = r.next() as i16;
        let ask = format!("cal {} {raw}", hex(&f));
        c.ask.push(ask);
        match Calibration::parse(&f) {
            None => c.want.push(Want::Exact("err".into())),
            Some(cal) => {
                let clamp = |v: f32| (v as f64).clamp(-32768.0, 32767.0).trunc() as i64;
                let g = cal.gyro([raw; 3]);
                let a = cal.accel([raw; 3]);
                let mut v: Vec<i64> = g.iter().map(|x| clamp(x * 16.0)).collect();
                v.extend(a.iter().map(|x| clamp(x * 8192.0)));
                c.want.push(Want::Near(v, 1));
            }
        }
    }
    for _ in 0..500 {
        let mut f: Vec<u8> = (0..64).map(|_| r.byte()).collect();
        f[0] = if r.chance(8) { 0x21 } else { 0x20 };
        if r.chance(10) {
            f.truncate(r.below(64) as usize);
        }
        let want = FirmwareInfo::parse(&f).map_or(-1, |fw| fw.update_version as i32);
        c.exact(format!("fw {}", hex(&f)), want.to_string());
    }
}

// ---- sessions ----

/// A haptics source fed block by block, as a game's waveform arrives.
#[derive(Default)]
struct Feed {
    frames: VecDeque<Frame>,
    finish: bool,
}

struct FeedSource(Arc<Mutex<Feed>>);

impl Source for FeedSource {
    fn render(&mut self, out: &mut [Frame], _: &RenderContext) -> Status {
        let mut f = self.0.lock().unwrap();
        for o in out.iter_mut() {
            *o = f.frames.pop_front().unwrap_or([0.0; 2]);
        }
        if f.finish { Status::Finished(out.len()) } else { Status::Playing }
    }
}

fn drain(s: &mut Session) -> String {
    let mut buf = [0u8; 547];
    let mut out = Vec::new();
    while let Poll::Report(n) = s.poll(&mut buf) {
        out.push(hex(&buf[..n]));
    }
    if out.is_empty() { "-".into() } else { out.join(" ") }
}

fn usb_input(timestamp: u32) -> [u8; input::USB_SIZE] {
    let mut r = [0u8; input::USB_SIZE];
    r[0] = input::REPORT_ID_USB;
    r[1 + 27..1 + 31].copy_from_slice(&timestamp.to_le_bytes());
    r
}

fn firmware(update: u16) -> [u8; 64] {
    let mut f = [0u8; 64];
    f[0] = 0x20;
    f[44..46].copy_from_slice(&update.to_le_bytes());
    f
}

fn session(c: &mut Cases, r: &mut Rng, bt: bool) {
    let edge = r.chance(3);
    let transport = if bt { Transport::Bluetooth } else { Transport::Usb };
    let mut s = Session::new(transport);
    if edge {
        s.set_model(Model::DualSenseEdge);
    }
    c.exact(format!("snew {} {}", bt as u8, edge as u8), ".".into());
    if !bt && r.chance(3) {
        // The host plays the haptics on the USB audio device itself.
        s.set_haptics_mode(SessionHaptics::External);
        c.exact("sext 1".into(), ".".into());
    }
    if r.chance(2) {
        let d = [0x10u8, 0x20, 0x40][r.below(3) as usize];
        s.set_buffer_depth(BufferDepth::Raw(d));
        c.exact(format!("sdepth {d}"), ".".into());
    }
    let mut state = State::random(r);
    let mut timestamp = r.below(9_000_000);
    let mut voice: Option<Arc<Mutex<Feed>>> = None;
    for _ in 0..400 {
        match r.below(12) {
            0..=2 => {
                state = if r.chance(5) { State::random(r) } else { state.nudge(r) };
                *s.output_mut() = state.0;
                c.exact(format!("sout {}", state.line()), ".".into());
            }
            3 => {
                timestamp = timestamp.wrapping_add(r.below(2_000_000));
                s.handle_input(&usb_input(timestamp)).unwrap();
                c.exact(format!("sin {timestamp}"), ".".into());
            }
            4 if r.chance(4) => {
                let update = [0x0200u16, 0x0215, 0x0630][r.below(3) as usize];
                let f = firmware(update);
                s.handle_feature(&f);
                c.exact(format!("sfw {}", hex(&f)), ".".into());
            }
            5 if r.chance(8) => {
                s.resend_all();
                c.exact("sresend".into(), ".".into());
                if r.chance(2) {
                    // The controller was off: its clock starts again.
                    timestamp = r.below(9_000_000);
                }
            }
            _ => {
                // One block's time: a voice may start, play these frames, and finish.
                if voice.is_none() && r.chance(3) {
                    let feed = Arc::new(Mutex::new(Feed::default()));
                    s.haptics().play(FeedSource(feed.clone()));
                    voice = Some(feed);
                }
                let active = voice.is_some();
                let finish = active && r.chance(6);
                let mut ask = String::new();
                if let Some(feed) = &voice {
                    let peak = [26214, 3000, 300][r.below(3) as usize];
                    let frames: Vec<i16> = (0..64)
                        .map(|_| (r.below(2 * peak + 1) as i32 - peak as i32) as i16)
                        .collect();
                    let mut f = feed.lock().unwrap();
                    for p in frames.chunks(2) {
                        f.frames.push_back([p[0] as f32 / 32768.0, p[1] as f32 / 32768.0]);
                    }
                    f.finish = finish;
                    let bytes: Vec<u8> = frames.iter().flat_map(|v| v.to_le_bytes()).collect();
                    ask = format!("stick 1 {} {}", !finish as u8, hex(&bytes));
                }
                if !active {
                    ask = "stick 0 0 -".into();
                }
                let t = s.tick();
                c.exact(ask, format!("t {}", t as u8));
                if finish {
                    voice = None;
                }
            }
        }
        c.exact("sdrain".into(), drain(&mut s));
    }
}

/// Lights released, then reconnections after and without a power cycle, polled before and
/// after fresh input: the generated sessions reach this only by chance.
fn reconnection(c: &mut Cases, bt: bool) {
    let mut s = Session::new(if bt { Transport::Bluetooth } else { Transport::Usb });
    c.exact(format!("snew {} 0", bt as u8), ".".into());
    let lights = OutputState {
        lightbar: Some(Rgb::new(1, 2, 3)),
        player_leds: Some(PlayerLeds { mask: 5, instant: false }),
        ..OutputState::default()
    };
    *s.output_mut() = lights;
    c.exact(format!("sout {}", State(lights).line()), ".".into());
    c.exact("sdrain".into(), drain(&mut s));
    for input in [Some(11_000_000), None, Some(2_000_000), Some(11_000_000), None, Some(12_000_000)]
    {
        match input {
            Some(t) => {
                s.handle_input(&usb_input(t)).unwrap();
                c.exact(format!("sin {t}"), ".".into());
            }
            None => {
                s.resend_all();
                c.exact("sresend".into(), ".".into());
            }
        }
        c.exact("sdrain".into(), drain(&mut s));
    }
}

#[test]
fn freestanding_matches_the_crate() {
    let Some(exe) = build() else { return };
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut c = Cases::default();
    crcs(&mut c, &mut r);
    parses(&mut c, &mut r);
    triggers(&mut c, &mut r);
    encodes(&mut c, &mut r);
    haptics(&mut c, &mut r);
    features(&mut c, &mut r);
    upsamples(&mut c, &mut r);
    for k in 0..60 {
        session(&mut c, &mut r, k % 2 == 0);
    }
    reconnection(&mut c, true);
    reconnection(&mut c, false);

    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run the C layer's vectors");
    let mut stdin = child.stdin.take().unwrap();
    let asked = c.ask.join("\n") + "\n";
    if let Ok(p) = std::env::var("DS5P_DUMP") {
        std::fs::write(p, &asked).unwrap();
    }
    let writer = std::thread::spawn(move || stdin.write_all(asked.as_bytes()));
    let lines: Vec<String> =
        BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap).collect();
    writer.join().unwrap().unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(lines.len(), c.ask.len(), "the C side answered a different number of questions");

    let mut wrong = 0;
    for ((ask, want), got) in c.ask.iter().zip(&c.want).zip(&lines) {
        let ok = match want {
            Want::Exact(w) => w == got,
            Want::Near(w, tol) => {
                let g: Vec<i64> = got.split(' ').filter_map(|v| v.parse().ok()).collect();
                g.len() == w.len() && g.iter().zip(w).all(|(a, b)| (a - b).abs() <= *tol)
            }
        };
        if !ok {
            wrong += 1;
            if wrong <= 10 {
                let w = match want {
                    Want::Exact(w) => w.clone(),
                    Want::Near(w, tol) => format!("{w:?} within {tol}"),
                };
                eprintln!("asked: {}\n  Rust: {w}\n     C: {got}", &ask[..ask.len().min(300)]);
            }
        }
    }
    assert_eq!(wrong, 0, "{wrong} of {} answers differ", c.ask.len());
    eprintln!("{} answers, all the same", c.ask.len());
}
