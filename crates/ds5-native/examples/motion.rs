//! Gyro aiming: integrate every motion sample (not just the latest) into a yaw/pitch aim.
//! Hold the controller and turn it; press Cross to recentre, PS to quit.

use std::time::Duration;

use ds5_native::Controller;
use ds5_native::protocol::Buttons;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pad = Controller::open_first()?;
    let cal = pad.info().map(|i| i.calibration).unwrap_or_default();
    let mut cursor = pad.input_cursor();
    let mut samples = Vec::new();
    let (mut yaw, mut pitch) = (0.0f32, 0.0f32);
    let mut last_ts: Option<u32> = None;
    loop {
        pad.wait_input(Duration::from_millis(50));
        samples.clear();
        pad.read_inputs(&mut cursor, &mut samples);
        for s in &samples {
            // The sensor clock counts thirds of a microsecond and wraps around.
            let dt =
                last_ts.map_or(0.0, |p| s.sensor_timestamp.wrapping_sub(p) as f32 / 3_000_000.0);
            last_ts = Some(s.sensor_timestamp);
            let [p, y, _r] = cal.gyro(s.gyro);
            pitch += p * dt;
            yaw += y * dt;
            if s.buttons.contains(Buttons::CROSS) {
                yaw = 0.0;
                pitch = 0.0;
            }
            if s.buttons.contains(Buttons::PS) {
                return Ok(());
            }
        }
        print!("\ryaw {yaw:+7.1}°  pitch {pitch:+7.1}°   ");
        use std::io::Write;
        std::io::stdout().flush()?;
    }
}
