//! `ds5-diag`: find, inspect, test and demonstrate DualSense controllers.

mod demo;
mod selftest;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use ds5_native::hid;
use ds5_native::protocol::input::{TOUCHPAD_HEIGHT, TOUCHPAD_WIDTH};
use ds5_native::{Controller, Hub, HubEvent};

const USAGE: &str = "\
ds5-diag: DualSense hardware diagnostics

USAGE:
    ds5-diag <command> [options]

COMMANDS:
    list                 List connected controllers
    info                 Show firmware, calibration, battery and audio status
    monitor [SECONDS]    Print live input (default 10 s)
    selftest [--json]    Measure haptics, rumble, sensors and audio with the controller itself.
                         Put the controller on a table and keep it still.
    demo                 Interactive tour of every feature, driven from the controller
    latency [RUNS]       Measure haptics onset latency with the accelerometer (default 10 runs)
    hotplug [SECONDS]    Watch controllers connect and disconnect (default 30 s)
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let secs = |default: u64| args.get(1).and_then(|s| s.parse().ok()).unwrap_or(default);
    let result = match cmd {
        "list" => list(),
        "info" => with_pad(info),
        "monitor" => with_pad(|p| monitor(p, secs(10))),
        "selftest" => with_pad(|p| selftest(p, args.iter().any(|a| a == "--json"))),
        "demo" => with_pad(demo::run),
        "hotplug" => hotplug(secs(30)),
        "latency" => with_pad(|p| latency(p, secs(10))),
        _ => {
            print!("{USAGE}");
            return if cmd == "help" || cmd == "--help" || cmd == "-h" {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn with_pad(f: impl FnOnce(&Controller) -> Result<ExitCode>) -> Result<ExitCode> {
    // Keep the desktop from reacting to the controller while it vibrates or is used for the
    // demo (where the OS exposes its input devices to this user).
    let info =
        ds5_native::hid::enumerate()?.into_iter().next().ok_or(ds5_native::Error::NotFound)?;
    let options = ds5_native::Options::default().grab_os_input(true);
    let pad = Controller::open_with(&info, options)?;
    // Give the input thread a moment to receive the first full report.
    pad.wait_input(Duration::from_millis(500));
    f(&pad)
}

fn list() -> Result<ExitCode> {
    let devices = hid::enumerate()?;
    if devices.is_empty() {
        println!("no DualSense found");
        return Ok(ExitCode::FAILURE);
    }
    for d in devices {
        println!(
            "{:?} {:?}  {}  {}",
            d.model,
            d.transport,
            d.serial.as_deref().unwrap_or("-"),
            d.path
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn info(pad: &Controller) -> Result<ExitCode> {
    let info = pad.info().ok_or("not connected")?;
    let s = pad.input();
    println!("model        {:?}", info.model);
    println!("transport    {:?}", info.transport);
    println!("address      {}", info.mac.map_or("unknown".into(), |m| m.to_string()));
    if let Some(fw) = &info.firmware {
        println!("firmware     {} (built {})", fw.version_string(), fw.build);
        println!(
            "hardware     0x{:08X}, firmware word 0x{:08X}",
            fw.hardware_version, fw.firmware_version
        );
    }
    println!("battery      {}% {:?}", s.battery.percent, s.battery.state);
    println!(
        "headphones   {}, external mic {}, mic muted {}",
        s.headphones, s.external_mic, s.mic_muted
    );
    println!("haptics      {:?}", pad.haptics_path());
    let audio = pad.audio_status();
    println!(
        "audio        speaker {}, microphone {}{}{}",
        audio.speaker,
        audio.microphone,
        audio.device.map(|d| format!(", device {d}")).unwrap_or_default(),
        audio.error.map(|e| format!(" ({e})")).unwrap_or_default()
    );
    let c = info.calibration;
    println!(
        "gyro scale   {:.5} {:.5} {:.5} °/s per unit",
        c.gyro_scale[0], c.gyro_scale[1], c.gyro_scale[2]
    );
    println!("accel bias   {:.0} {:.0} {:.0}", c.accel_bias[0], c.accel_bias[1], c.accel_bias[2]);
    println!("path         {}", info.path);
    Ok(ExitCode::SUCCESS)
}

fn monitor(pad: &Controller, seconds: u64) -> Result<ExitCode> {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        let s = pad.input();
        let (gyro, accel) = pad.motion();
        let touch: Vec<String> = s
            .touches
            .iter()
            .filter(|t| t.active)
            .map(|t| {
                format!(
                    "#{} {:.2},{:.2}",
                    t.id,
                    t.x as f32 / TOUCHPAD_WIDTH as f32,
                    t.y as f32 / TOUCHPAD_HEIGHT as f32
                )
            })
            .collect();
        println!(
            "L({:3},{:3}) R({:3},{:3}) L2 {:3} R2 {:3} gyro {:7.1} {:7.1} {:7.1} acc {:5.2} {:5.2} {:5.2} touch [{}] {:?}",
            s.left_stick.x,
            s.left_stick.y,
            s.right_stick.x,
            s.right_stick.y,
            s.l2,
            s.r2,
            gyro[0],
            gyro[1],
            gyro[2],
            accel[0],
            accel[1],
            accel[2],
            touch.join(" "),
            s.buttons
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(ExitCode::SUCCESS)
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn selftest(pad: &Controller, json: bool) -> Result<ExitCode> {
    if !json {
        println!("Self-test: keep the controller on a table and do not touch it.\n");
    }
    let checks = selftest::run(pad);
    let failed = checks.iter().filter(|c| c.outcome == selftest::Outcome::Fail).count();
    if json {
        let items: Vec<String> = checks
            .iter()
            .map(|c| {
                format!(
                    "{{\"name\":{},\"outcome\":{},\"detail\":{}}}",
                    json_str(c.name),
                    json_str(&format!("{:?}", c.outcome).to_lowercase()),
                    json_str(&c.detail)
                )
            })
            .collect();
        println!("{{\"failed\":{failed},\"checks\":[{}]}}", items.join(","));
    } else {
        for c in &checks {
            let tag = match c.outcome {
                selftest::Outcome::Pass => "PASS",
                selftest::Outcome::Fail => "FAIL",
                selftest::Outcome::Skip => "SKIP",
            };
            println!("{tag}  {:<26} {}", c.name, c.detail);
        }
        println!("\n{} checks, {failed} failed", checks.len());
    }
    Ok(if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn latency(pad: &Controller, runs: u64) -> Result<ExitCode> {
    let rest = selftest::tremor_mg(
        pad,
        &selftest::collect(pad, Duration::from_millis(200), Duration::from_millis(500)),
    );
    println!("haptics via {:?}, rest {rest:.1} mg", pad.haptics_path());
    let mut times = Vec::new();
    for _ in 0..runs {
        match selftest::onset_ms(pad, rest) {
            Some(ms) => times.push(ms),
            None => println!("no onset detected"),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    if times.is_empty() {
        return Ok(ExitCode::FAILURE);
    }
    times.sort_by(f32::total_cmp);
    println!(
        "onset over {} runs: min {:.0} ms, median {:.0} ms, max {:.0} ms",
        times.len(),
        times[0],
        times[times.len() / 2],
        times[times.len() - 1]
    );
    Ok(ExitCode::SUCCESS)
}

fn hotplug(seconds: u64) -> Result<ExitCode> {
    let hub = Hub::new();
    let end = Instant::now() + Duration::from_secs(seconds);
    println!("watching for {seconds} s: plug, unplug, pair or switch controllers");
    while Instant::now() < end {
        for event in hub.wait_events(Duration::from_millis(200)) {
            let describe = |c: &Controller| {
                let i = c.info();
                format!(
                    "{} via {:?}",
                    c.mac().map_or("?".into(), |m| m.to_string()),
                    i.map(|i| i.transport)
                )
            };
            match event {
                HubEvent::Connected(c) => println!("connected     {}", describe(&c)),
                HubEvent::Reconnected(c) => println!("reconnected   {}", describe(&c)),
                HubEvent::Disconnected(c) => println!("disconnected  {}", describe(&c)),
                HubEvent::OpenFailed { device, error, .. } => {
                    println!("open failed   {}: {error}", device.path)
                }
                _ => {}
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
