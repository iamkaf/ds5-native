//! A controller driver without I/O, for hosts that bring their own HID layer.
//!
//! [`Controller`](crate::Controller) owns threads and talks to the operating system. Sometimes
//! the host already has HID access: a browser through WebHID, a game engine's input layer, a
//! console-style platform layer. [`Session`] does everything else. It decodes input, tracks the
//! requested output state, encodes output reports only when something changed, renders HD
//! haptics, and builds the Bluetooth haptics reports. The host just moves bytes and calls it on
//! a timer.
//!
//! ```
//! use ds5_native::session::{Poll, Session};
//! use ds5_native::Transport;
//!
//! let mut s = Session::new(Transport::Bluetooth);
//! s.haptics().play(ds5_native::haptics::effects::ui_tick());
//! // Every 10⅔ ms (`Session::HAPTICS_PERIOD`):
//! let mut buf = [0u8; 547];
//! while let Poll::Report(n) = s.poll(&mut buf) {
//!     // hid_write(&buf[..n]);
//! #   let _ = n;
//! }
//! ```

use std::time::Duration;

use crate::haptics::{Frame, Haptics, Mixer};
use crate::hid::{Model, Transport};
use crate::protocol::bt_audio::{self, BufferDepth};
use crate::protocol::input::{self, InputError};
use crate::protocol::output::{self, EncodeOptions};
use crate::protocol::{
    Calibration, FirmwareInfo, InputState, MacAddress, OutputState, Rumble, feature,
};

/// What [`Session::poll`] produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poll {
    /// A report of this many bytes (report ID first) was written to the buffer. Send it and
    /// poll again.
    Report(usize),
    /// Nothing more to send until the next haptics tick.
    Idle,
}

/// Where HD haptics go on this connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SessionHaptics {
    /// Bluetooth report `0x32`, produced by [`Session::poll`].
    BluetoothReports,
    /// The host renders haptics itself with [`Session::render_haptics`] (for example into the
    /// controller's USB audio device).
    External,
    /// The mix's envelope is sent as classic rumble by [`Session::poll`].
    RumbleFallback,
}

/// A sans-I/O DualSense driver. See the [module documentation](self).
pub struct Session {
    transport: Transport,
    model: Model,
    mode: SessionHaptics,
    depth: BufferDepth,
    encode: EncodeOptions,
    calibration: Calibration,
    firmware: Option<FirmwareInfo>,
    mac: Option<MacAddress>,
    input: InputState,
    /// The sensor clock of the last input since the session began or `resend_all`, else 0.
    clock: u32,
    output: OutputState,
    sent: Option<OutputState>,
    leds_released: bool,
    haptics: Haptics,
    mixer: Mixer,
    seq: u8,
    counter: u8,
    streaming: bool,
    silent_blocks: u32,
    tail_blocks: u32,
    fallback_rumble: Rumble,
    block: [Frame; bt_audio::FRAMES_PER_BLOCK],
    pending_haptics: bool,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("transport", &self.transport)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// How often to call [`poll`](Self::poll) while haptics play: one 32-frame block at 3 kHz.
    pub const HAPTICS_PERIOD: Duration = Duration::from_micros(10_667);

    /// A session for a DualSense on `transport`. Bluetooth sessions produce haptics reports;
    /// USB sessions fall back to rumble until [`set_haptics_mode`](Self::set_haptics_mode)
    /// selects external rendering.
    pub fn new(transport: Transport) -> Session {
        let (haptics, mixer) = Haptics::new();
        Session {
            transport,
            model: Model::DualSense,
            mode: match transport {
                Transport::Bluetooth => SessionHaptics::BluetoothReports,
                Transport::Usb => SessionHaptics::RumbleFallback,
            },
            depth: BufferDepth::Low,
            encode: EncodeOptions { vibration_v2: true, release_leds: false },
            calibration: Calibration::default(),
            firmware: None,
            mac: None,
            input: InputState::default(),
            clock: 0,
            output: OutputState::default(),
            sent: None,
            leds_released: transport == Transport::Usb,
            haptics,
            mixer,
            seq: 0,
            counter: 0,
            streaming: false,
            silent_blocks: 0,
            tail_blocks: 24,
            fallback_rumble: Rumble::default(),
            block: [[0.0; 2]; bt_audio::FRAMES_PER_BLOCK],
            pending_haptics: false,
        }
    }

    /// Declares the model (affects the USB output report size).
    pub fn set_model(&mut self, model: Model) {
        self.model = model;
    }

    /// Chooses where HD haptics go.
    pub fn set_haptics_mode(&mut self, mode: SessionHaptics) {
        self.mode = mode;
    }

    /// The haptics routing in effect.
    pub fn haptics_mode(&self) -> SessionHaptics {
        self.mode
    }

    /// Bluetooth haptics buffer depth.
    pub fn set_buffer_depth(&mut self, depth: BufferDepth) {
        self.depth = depth;
    }

    /// The transport this session was made for.
    pub fn transport(&self) -> Transport {
        self.transport
    }

    /// Feature reports to read (and pass to [`handle_feature`](Self::handle_feature)) right
    /// after opening, with their full sizes. Reading the calibration report also switches a
    /// Bluetooth controller to full input reports.
    pub const FEATURE_REPORTS: [(u8, usize); 3] = [
        (feature::CALIBRATION, feature::CALIBRATION_SIZE),
        (feature::FIRMWARE_INFO, feature::FIRMWARE_INFO_SIZE),
        (feature::PAIRING_INFO, feature::PAIRING_INFO_SIZE),
    ];

    /// Takes a feature report read from the device (report ID first).
    pub fn handle_feature(&mut self, report: &[u8]) {
        match report.first() {
            Some(&feature::CALIBRATION) => {
                if let Some(c) = Calibration::parse(report) {
                    self.calibration = c;
                }
            }
            Some(&feature::FIRMWARE_INFO) => {
                if let Some(fw) = FirmwareInfo::parse(report) {
                    self.encode.vibration_v2 = fw.vibration_v2();
                    self.firmware = Some(fw);
                }
            }
            Some(&feature::PAIRING_INFO) => {
                self.mac = MacAddress::parse_pairing_info(report).or(self.mac);
            }
            _ => {}
        }
    }

    /// Takes an input report (report ID first). Microphone audio reports are ignored.
    pub fn handle_input(&mut self, report: &[u8]) -> Result<(), InputError> {
        match input::parse(report) {
            Ok(s) => {
                self.input = s;
                self.clock = s.sensor_timestamp;
                Ok(())
            }
            Err(InputError::MicAudio) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Latest input.
    pub fn input(&self) -> &InputState {
        &self.input
    }

    /// Latest motion in degrees per second and g, using the controller's calibration.
    pub fn motion(&self) -> ([f32; 3], [f32; 3]) {
        (self.calibration.gyro(self.input.gyro), self.calibration.accel(self.input.accel))
    }

    /// IMU calibration in use.
    pub fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    /// Firmware information, once its feature report was handled.
    pub fn firmware(&self) -> Option<&FirmwareInfo> {
        self.firmware.as_ref()
    }

    /// The controller's address, once the pairing report was handled.
    pub fn mac(&self) -> Option<MacAddress> {
        self.mac
    }

    /// The requested output state. Change it freely; [`poll`](Self::poll) sends only what
    /// changed.
    pub fn output_mut(&mut self) -> &mut OutputState {
        &mut self.output
    }

    /// The requested output state.
    pub fn output(&self) -> &OutputState {
        &self.output
    }

    /// The haptics front end.
    pub fn haptics(&self) -> &Haptics {
        &self.haptics
    }

    /// Forgets what was sent, so the next poll resends every owned field. Call it after a
    /// reconnection.
    ///
    /// Over Bluetooth the lights are then held back again, as on a new session: the controller
    /// plays its pairing animation on every connection, so they wait for an input report,
    /// handled after this call, that shows the animation over.
    pub fn resend_all(&mut self) {
        self.sent = None;
        self.leds_released = self.transport == Transport::Usb;
        self.clock = 0;
    }

    /// The last 32 haptics frames rendered by [`tick`](Self::tick) (left, right), for
    /// visualizing what the grips are playing. Silent while nothing plays.
    pub fn last_block(&self) -> &[Frame] {
        &self.block
    }

    /// Renders haptics into `out` at `rate` Hz for hosts that output them themselves
    /// ([`SessionHaptics::External`]). Returns whether anything is playing.
    pub fn render_haptics(&mut self, out: &mut [Frame], rate: f32) -> bool {
        self.mixer.render(out, rate)
    }

    /// Advances haptics by one period. Call this every [`HAPTICS_PERIOD`](Self::HAPTICS_PERIOD),
    /// then drain [`poll`](Self::poll). Returns whether haptics are streaming, i.e. whether the
    /// host needs to keep ticking at that rate.
    pub fn tick(&mut self) -> bool {
        match self.mode {
            SessionHaptics::BluetoothReports => {
                let active = self.mixer.is_active();
                if active {
                    self.silent_blocks = 0;
                    self.streaming = true;
                }
                if !self.streaming {
                    self.block = [[0.0; 2]; bt_audio::FRAMES_PER_BLOCK];
                    return false;
                }
                if !self.mixer.render(&mut self.block, bt_audio::HAPTICS_RATE as f32) {
                    self.silent_blocks += 1;
                }
                self.pending_haptics = true;
                if self.silent_blocks >= self.tail_blocks {
                    self.streaming = false;
                }
                true
            }
            SessionHaptics::RumbleFallback => {
                let active = self.mixer.is_active();
                self.mixer.render(&mut self.block, bt_audio::HAPTICS_RATE as f32);
                let peak = |c: usize| self.block.iter().fold(0.0f32, |m, f| m.max(f[c].abs()));
                let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
                self.fallback_rumble = Rumble { low: to_u8(peak(0)), high: to_u8(peak(1)) };
                active || self.fallback_rumble != Rumble::default()
            }
            SessionHaptics::External => false,
        }
    }

    /// Whether the host should call [`tick`](Self::tick) on its haptics timer now.
    pub fn wants_tick(&self) -> bool {
        match self.mode {
            SessionHaptics::BluetoothReports => self.streaming || self.mixer.is_active(),
            SessionHaptics::RumbleFallback => {
                self.mixer.is_active() || self.fallback_rumble != Rumble::default()
            }
            SessionHaptics::External => false,
        }
    }

    fn next_seq(&mut self) -> u8 {
        let s = self.seq;
        self.seq = (self.seq + 1) & 0x0F;
        s
    }

    fn wrap(&mut self, c: &[u8; output::COMMON_SIZE], out: &mut [u8]) -> usize {
        let report: &[u8] = match (self.transport, self.model) {
            (Transport::Bluetooth, _) => &output::bt_report(c, self.next_seq()),
            (Transport::Usb, Model::DualSenseEdge) => &output::usb_report_edge(c),
            (Transport::Usb, Model::DualSense) => &output::usb_report(c),
        };
        out[..report.len()].copy_from_slice(report);
        report.len()
    }

    /// Writes the next report to send into `out` (at least 547 bytes), if any: a haptics block
    /// prepared by [`tick`](Self::tick), or an output report when the requested state changed.
    ///
    /// Output reports are produced whenever polled; hosts should poll at most every 10 ms (for
    /// example once per tick), which coalesces rapid changes.
    pub fn poll(&mut self, out: &mut [u8]) -> Poll {
        assert!(out.len() >= 547, "poll needs a 547-byte buffer");
        if self.pending_haptics {
            self.pending_haptics = false;
            let mut frames = [[0i8; 2]; bt_audio::FRAMES_PER_BLOCK];
            for (o, f) in frames.iter_mut().zip(self.block.iter()) {
                *o = [bt_audio::quantize(f[0]), bt_audio::quantize(f[1])];
            }
            let seq = self.next_seq();
            let counter = self.counter;
            self.counter = self.counter.wrapping_add(1);
            let r = bt_audio::haptics_report(&frames, seq, counter, self.depth, false);
            out[..r.len()].copy_from_slice(&r);
            return Poll::Report(r.len());
        }
        let wants_leds = self.output.lightbar.is_some()
            || self.output.player_leds.is_some()
            || self.output.led_brightness.is_some();
        if !self.leds_released && wants_leds && self.clock >= 10_200_000 {
            self.leds_released = true;
            let base = self.sent.unwrap_or_default();
            let mut c = [0u8; output::COMMON_SIZE];
            base.encode_common(
                Some(&base),
                EncodeOptions { release_leds: true, ..self.encode },
                &mut c,
            );
            if let Some(sent) = &mut self.sent {
                sent.lightbar = None;
                sent.player_leds = None;
                sent.led_brightness = None;
            }
            return Poll::Report(self.wrap(&c, out));
        }
        let mut desired = self.output;
        if self.mode == SessionHaptics::RumbleFallback && desired.rumble == Rumble::default() {
            desired.rumble = self.fallback_rumble;
        }
        if !self.leds_released {
            let prev = self.sent.unwrap_or_default();
            desired.lightbar = prev.lightbar;
            desired.player_leds = prev.player_leds;
            desired.led_brightness = prev.led_brightness;
        }
        if self.sent == Some(desired) {
            return Poll::Idle;
        }
        let mut c = [0u8; output::COMMON_SIZE];
        desired.encode_common(self.sent.as_ref(), self.encode, &mut c);
        self.sent = Some(desired);
        Poll::Report(self.wrap(&c, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::{SourceExt, synth};
    use crate::protocol::{Rgb, crc};

    fn drain(s: &mut Session) -> Vec<Vec<u8>> {
        let mut buf = [0u8; 547];
        let mut v = Vec::new();
        while let Poll::Report(n) = s.poll(&mut buf) {
            v.push(buf[..n].to_vec());
        }
        v
    }

    #[test]
    fn first_poll_sends_owned_state_then_idles() {
        let mut s = Session::new(Transport::Usb);
        let r = drain(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0][0], 0x02);
        assert_eq!(r[0].len(), 48);
        assert!(drain(&mut s).is_empty());
        s.output_mut().lightbar = Some(Rgb::new(1, 2, 3));
        let r = drain(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!(&r[0][45..48], &[1, 2, 3]);
    }

    #[test]
    fn bluetooth_haptics_stream_and_stop() {
        let mut s = Session::new(Transport::Bluetooth);
        drain(&mut s);
        assert!(!s.tick());
        s.haptics().play(synth::sine(60.0).duration(0.05));
        assert!(s.wants_tick());
        let mut blocks = 0;
        let mut ticks = 0;
        while s.tick() {
            ticks += 1;
            for r in drain(&mut s) {
                assert_eq!(r[0], 0x32);
                assert_eq!(r.len(), 142);
                assert!(crc::verify(crc::SEED_OUTPUT, &r));
                blocks += 1;
            }
            assert!(ticks < 100, "never stopped");
        }
        // 50 ms of signal plus the silent tail.
        assert!((4 + 24..=6 + 24).contains(&blocks), "{blocks}");
        assert!(!s.wants_tick());
    }

    /// A Bluetooth input report with the sensor clock at `timestamp`.
    fn bt_input(timestamp: u32) -> [u8; input::BT_SIZE] {
        let mut report = [0u8; input::BT_SIZE];
        report[0] = 0x31;
        report[2 + 27..2 + 31].copy_from_slice(&timestamp.to_le_bytes());
        report[2 + 52] = 0x05;
        crc::seal(crc::SEED_INPUT, &mut report);
        report
    }

    /// The light flags of the common block's second byte: lightbar, release, player LEDs.
    const LIGHTS: u8 = 0x04 | 0x08 | 0x10;

    #[test]
    fn leds_wait_for_the_pairing_animation_over_bluetooth() {
        let mut s = Session::new(Transport::Bluetooth);
        s.output_mut().lightbar = Some(Rgb::new(9, 9, 9));
        let r = drain(&mut s);
        // Triggers only; the lightbar is held back.
        assert_eq!(r.len(), 1);
        assert_eq!(r[0][3 + 1] & 0x04, 0);
        // Sensor clock past 3.4 s: release, then the colour.
        s.handle_input(&bt_input(11_000_000)).unwrap();
        let r = drain(&mut s);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0][3 + 1] & 0x08, 0x08);
        assert_eq!(r[1][3 + 1] & 0x04, 0x04);
    }

    #[test]
    fn leds_wait_again_after_a_bluetooth_reconnection() {
        let mut s = Session::new(Transport::Bluetooth);
        s.output_mut().lightbar = Some(Rgb::new(9, 9, 9));
        s.handle_input(&bt_input(11_000_000)).unwrap();
        assert_eq!(drain(&mut s).len(), 2);
        s.resend_all();
        // The last clock seen was the old connection's: everything but the lights, no release.
        let r = drain(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0][3 + 1] & LIGHTS, 0);
        // The new connection's animation is still playing.
        s.handle_input(&bt_input(2_000_000)).unwrap();
        assert!(drain(&mut s).is_empty());
        s.handle_input(&bt_input(11_000_000)).unwrap();
        let r = drain(&mut s);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0][3 + 1] & LIGHTS, 0x08);
        assert_eq!(r[1][3 + 1] & LIGHTS, 0x04);
        assert_eq!(&r[1][3 + 44..3 + 47], &[9, 9, 9]);
    }

    #[test]
    fn usb_resends_the_lights_at_once() {
        let mut s = Session::new(Transport::Usb);
        s.output_mut().lightbar = Some(Rgb::new(1, 2, 3));
        assert_eq!(drain(&mut s).len(), 1);
        s.resend_all();
        let r = drain(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0][1 + 1] & LIGHTS, 0x04);
        assert_eq!(&r[0][45..48], &[1, 2, 3]);
    }

    #[test]
    fn usb_rumble_fallback_follows_haptics() {
        let mut s = Session::new(Transport::Usb);
        drain(&mut s);
        s.haptics().play(synth::constant(0.5).duration(0.1));
        assert!(s.tick());
        let r = drain(&mut s);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0][3], r[0][4]), (127, 127));
    }
}
