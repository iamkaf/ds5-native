//! The controller runtime: one reader thread, one writer thread, and a persistent handle that
//! survives disconnection.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::{self, AudioStatus, MicBuffer, MixerSlot, Speaker};
use crate::haptics::{Frame, Haptics, Mixer};
use crate::hid::{self, DeviceInfo, HidDevice, Model, Transport};
use crate::protocol::bt_audio::{self, BufferDepth};
use crate::protocol::output::{self, EncodeOptions};
use crate::protocol::{
    Calibration, FirmwareInfo, InputState, MacAddress, OutputState, Rgb, Rumble, TriggerEffect,
    feature, input,
};
use crate::util::Notify;

/// Something went wrong opening or talking to a controller.
#[derive(Debug)]
pub enum Error {
    /// No DualSense is connected.
    NotFound,
    /// The device exists but this process may not open it. On Linux, install the udev rule
    /// from the README.
    PermissionDenied(io::Error),
    /// Any other I/O failure.
    Io(io::Error),
    /// A trigger effect had out-of-range parameters.
    InvalidTriggerEffect(crate::protocol::trigger::InvalidTriggerEffect),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotFound => f.write_str("no DualSense controller found"),
            Error::PermissionDenied(e) => {
                write!(f, "permission denied opening the controller: {e}")
            }
            Error::Io(e) => write!(f, "controller I/O error: {e}"),
            Error::InvalidTriggerEffect(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::PermissionDenied(e) | Error::Io(e) => Some(e),
            Error::InvalidTriggerEffect(e) => Some(e),
            Error::NotFound => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::PermissionDenied {
            Error::PermissionDenied(e)
        } else {
            Error::Io(e)
        }
    }
}

impl From<crate::protocol::trigger::InvalidTriggerEffect> for Error {
    fn from(e: crate::protocol::trigger::InvalidTriggerEffect) -> Self {
        Error::InvalidTriggerEffect(e)
    }
}

/// How grip haptics reach the controller on the current connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HapticsPath {
    /// Waveform haptics streamed in Bluetooth report `0x32` at 3 kHz, 8-bit.
    Bluetooth,
    /// Waveform haptics through the controller's USB audio interface at 48 kHz, 16-bit.
    UsbAudio,
    /// No waveform path is available (for example, USB without access to the audio device).
    /// The mix is reduced to its envelope and played on the rumble emulation, which keeps
    /// effects perceptible but loses their texture.
    RumbleFallback,
    /// Not connected.
    None,
}

/// Static facts about the connected controller.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerInfo {
    /// USB or Bluetooth.
    pub transport: Transport,
    /// DualSense or DualSense Edge.
    pub model: Model,
    /// Bluetooth address, read from the controller. Identifies it across connections.
    pub mac: Option<MacAddress>,
    /// Firmware information.
    pub firmware: Option<FirmwareInfo>,
    /// IMU calibration (nominal values if the controller did not report any).
    pub calibration: Calibration,
    /// Platform device path.
    pub path: String,
}

/// Tuning for a controller connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Bluetooth haptics buffer depth: lower is snappier, higher tolerates a busier system.
    pub bt_buffer_depth: BufferDepth,
    /// Use the USB audio interface for haptics and the speaker when connected by cable.
    pub usb_audio: bool,
    /// Keep streaming silence this long after the last voice ends before going idle, so the
    /// controller's buffer drains cleanly.
    pub haptics_tail: Duration,
    /// Hide the controller from the desktop while connected (see [`hid::grab_os_input`]), so
    /// its touchpad does not move the mouse and its buttons reach only the game.
    pub grab_os_input: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            bt_buffer_depth: BufferDepth::Low,
            usb_audio: true,
            haptics_tail: Duration::from_millis(250),
            grab_os_input: false,
        }
    }
}

/// Counters for diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Input reports decoded.
    pub input_reports: u64,
    /// Input reports rejected (bad CRC, unknown ID).
    pub input_errors: u64,
    /// Output state reports written.
    pub output_reports: u64,
    /// Haptics blocks written over Bluetooth.
    pub haptic_blocks: u64,
    /// Haptics blocks that went out late enough to risk an audible or tactile gap.
    pub late_blocks: u64,
    /// Failed writes.
    pub write_errors: u64,
    /// Connections made (1 for a controller that never reconnected).
    pub connections: u64,
}

#[derive(Default)]
struct AtomicStats {
    input_reports: AtomicU64,
    input_errors: AtomicU64,
    output_reports: AtomicU64,
    haptic_blocks: AtomicU64,
    late_blocks: AtomicU64,
    write_errors: AtomicU64,
    connections: AtomicU64,
}

impl AtomicStats {
    fn bump(c: &AtomicU64) {
        c.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> Stats {
        let l = |c: &AtomicU64| c.load(Ordering::Relaxed);
        Stats {
            input_reports: l(&self.input_reports),
            input_errors: l(&self.input_errors),
            output_reports: l(&self.output_reports),
            haptic_blocks: l(&self.haptic_blocks),
            late_blocks: l(&self.late_blocks),
            write_errors: l(&self.write_errors),
            connections: l(&self.connections),
        }
    }
}

const HISTORY: usize = 512;

struct InputStore {
    latest: InputState,
    seq: u64,
    ring: Box<[(u64, InputState)]>,
}

/// A position in the input history. See [`Controller::input_cursor`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCursor(u64);

/// State that outlives any single connection.
struct Shared {
    options: Options,
    input: Mutex<InputStore>,
    input_notify: Notify,
    output: Mutex<OutputState>,
    haptics: Haptics,
    mixer: MixerSlot,
    speaker: Speaker,
    mic: Arc<MicBuffer>,
    connection: Mutex<Option<Connection>>,
    info: Mutex<Option<ControllerInfo>>,
    haptics_path: Mutex<HapticsPath>,
    audio_status: Mutex<AudioStatus>,
    stats: AtomicStats,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A DualSense controller.
///
/// The handle is cheap to clone. It keeps the requested output state (lights, triggers,
/// rumble) and the haptics mixer, so that when a [`Hub`](crate::Hub) reconnects the same
/// controller (by Bluetooth address, also when switching between USB and Bluetooth) everything
/// is restored. While disconnected every method still works; output is applied on reconnect
/// and input stays at its last value.
#[derive(Clone)]
pub struct Controller {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("info", &*lock(&self.shared.info))
            .field("connected", &self.is_connected())
            .finish()
    }
}

impl Controller {
    /// Opens the first DualSense found.
    pub fn open_first() -> Result<Controller, Error> {
        let info = hid::enumerate()?.into_iter().next().ok_or(Error::NotFound)?;
        Controller::open(&info)
    }

    /// Opens a specific device from [`hid::enumerate`].
    pub fn open(info: &DeviceInfo) -> Result<Controller, Error> {
        Controller::open_with(info, Options::default())
    }

    /// Opens a device with custom options.
    pub fn open_with(info: &DeviceInfo, options: Options) -> Result<Controller, Error> {
        let c = Controller::detached(options);
        c.attach(info)?;
        Ok(c)
    }

    /// A handle with no connection yet. Attach one with [`attach`](Self::attach).
    pub(crate) fn detached(options: Options) -> Controller {
        let (haptics, mixer) = Haptics::new();
        Controller {
            shared: Arc::new(Shared {
                options,
                input: Mutex::new(InputStore {
                    latest: InputState::default(),
                    seq: 0,
                    ring: vec![(0, InputState::default()); HISTORY].into_boxed_slice(),
                }),
                input_notify: Notify::default(),
                output: Mutex::new(OutputState::default()),
                haptics,
                mixer: Arc::new(Mutex::new(Some(mixer))),
                speaker: Speaker::new(),
                mic: Arc::new(MicBuffer::new()),
                connection: Mutex::new(None),
                info: Mutex::new(None),
                haptics_path: Mutex::new(HapticsPath::None),
                audio_status: Mutex::new(AudioStatus::default()),
                stats: AtomicStats::default(),
            }),
        }
    }

    /// Opens `device` and makes it this controller's connection, replacing any previous one.
    pub(crate) fn attach(&self, device: &DeviceInfo) -> Result<(), Error> {
        self.detach();
        let conn = Connection::open(self.shared.clone(), device)?;
        *lock(&self.shared.connection) = Some(conn);
        AtomicStats::bump(&self.shared.stats.connections);
        Ok(())
    }

    /// Stops and drops the current connection, if any.
    pub(crate) fn detach(&self) {
        let conn = lock(&self.shared.connection).take();
        drop(conn);
        *lock(&self.shared.haptics_path) = HapticsPath::None;
    }

    /// Whether the controller is currently connected and responding.
    pub fn is_connected(&self) -> bool {
        lock(&self.shared.connection).as_ref().is_some_and(|c| c.alive.load(Ordering::Acquire))
    }

    /// Static information about the current (or last) connection.
    pub fn info(&self) -> Option<ControllerInfo> {
        lock(&self.shared.info).clone()
    }

    /// The controller's Bluetooth address, its stable identity.
    pub fn mac(&self) -> Option<MacAddress> {
        lock(&self.shared.info).as_ref().and_then(|i| i.mac)
    }

    /// Latest input state.
    pub fn input(&self) -> InputState {
        lock(&self.shared.input).latest
    }

    /// Latest motion sample in physical units: angular velocity in degrees per second
    /// (pitch, yaw, roll) and acceleration in g (x, y, z).
    pub fn motion(&self) -> ([f32; 3], [f32; 3]) {
        let s = self.input();
        let cal = self.info().map(|i| i.calibration).unwrap_or_default();
        (cal.gyro(s.gyro), cal.accel(s.accel))
    }

    /// A cursor positioned at the newest input; pass it to [`read_inputs`](Self::read_inputs)
    /// to receive every report from then on.
    pub fn input_cursor(&self) -> InputCursor {
        InputCursor(lock(&self.shared.input).seq)
    }

    /// Appends every input report received since `cursor` to `out` and advances the cursor.
    ///
    /// Controllers report at 250 Hz (USB) to about 800 Hz (Bluetooth); use this for motion
    /// sensing, which needs every sample. Up to the last 512 reports are kept; returns how many
    /// were skipped because the cursor fell further behind.
    pub fn read_inputs(&self, cursor: &mut InputCursor, out: &mut Vec<InputState>) -> u64 {
        let store = lock(&self.shared.input);
        let oldest = store.seq.saturating_sub(HISTORY as u64);
        let skipped = oldest.saturating_sub(cursor.0);
        let start = cursor.0.max(oldest);
        for seq in start + 1..=store.seq {
            out.push(store.ring[(seq % HISTORY as u64) as usize].1);
        }
        cursor.0 = store.seq;
        skipped
    }

    /// Blocks until a new input report arrives or `timeout` passes. Returns whether one did.
    pub fn wait_input(&self, timeout: Duration) -> bool {
        let g = self.shared.input_notify.generation();
        self.shared.input_notify.wait(g, timeout) != g
    }

    fn update_output(&self, f: impl FnOnce(&mut OutputState)) {
        f(&mut lock(&self.shared.output));
        self.shared.haptics.notifier().notify();
    }

    /// The output state as requested so far.
    pub fn output_state(&self) -> OutputState {
        *lock(&self.shared.output)
    }

    /// Replaces the whole output state.
    pub fn set_output_state(&self, state: OutputState) {
        self.update_output(|s| *s = state);
    }

    /// Sets the lightbar colour.
    pub fn set_lightbar(&self, color: Rgb) {
        self.update_output(|s| s.lightbar = Some(color));
    }

    /// Sets the player indicator LEDs.
    pub fn set_player_leds(&self, leds: crate::protocol::PlayerLeds) {
        self.update_output(|s| s.player_leds = Some(leds));
    }

    /// Sets the microphone mute LED.
    pub fn set_mute_led(&self, led: crate::protocol::MuteLed) {
        self.update_output(|s| s.mute_led = Some(led));
    }

    /// Sets an adaptive trigger effect.
    pub fn set_trigger(&self, trigger: Trigger, effect: TriggerEffect) -> Result<(), Error> {
        let block = effect.try_into()?;
        self.update_output(|s| match trigger {
            Trigger::Left => s.left_trigger = block,
            Trigger::Right => s.right_trigger = block,
        });
        Ok(())
    }

    /// Sets conventional rumble. While non-zero, HD haptics are silenced by the controller;
    /// prefer [`haptics`](Self::haptics) where available.
    pub fn set_rumble(&self, low: u8, high: u8) {
        self.update_output(|s| s.rumble = Rumble { low, high });
    }

    /// Sets audio routing and volumes. Until called, the operating system's routing is kept.
    pub fn set_audio(&self, audio: crate::protocol::AudioConfig) {
        self.update_output(|s| s.audio = Some(audio));
    }

    /// The haptics front end. Clone it freely; it stays valid across reconnections.
    pub fn haptics(&self) -> &Haptics {
        &self.shared.haptics
    }

    /// How haptics currently reach the controller.
    pub fn haptics_path(&self) -> HapticsPath {
        *lock(&self.shared.haptics_path)
    }

    /// The speaker front end: plays sources as audio on the controller.
    pub fn speaker(&self) -> &Speaker {
        &self.shared.speaker
    }

    /// Microphone samples (mono, 48 kHz) captured from the controller, when available.
    pub fn microphone(&self) -> &MicBuffer {
        &self.shared.mic
    }

    /// State of the audio paths (speaker, microphone, USB audio device).
    pub fn audio_status(&self) -> AudioStatus {
        lock(&self.shared.audio_status).clone()
    }

    /// Diagnostic counters.
    pub fn stats(&self) -> Stats {
        self.shared.stats.snapshot()
    }

    /// Whether two handles refer to the same controller.
    pub fn same_as(&self, other: &Controller) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    /// Stops the connection's threads. Other handles to this controller see it as
    /// disconnected.
    pub fn close(&self) {
        self.detach();
    }
}

/// Which adaptive trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// L2.
    Left,
    /// R2.
    Right,
}

/// One open connection and its threads.
struct Connection {
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    device: Arc<HidDevice>,
    threads: Vec<JoinHandle<()>>,
    audio: Option<audio::UsbAudio>,
    _grab: Option<hid::InputGrab>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        drop(self.audio.take());
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        self.alive.store(false, Ordering::Release);
        let _ = &self.device;
    }
}

fn read_feature<const N: usize>(dev: &HidDevice, id: u8) -> Option<[u8; N]> {
    for _ in 0..3 {
        let mut buf = [0u8; N];
        buf[0] = id;
        if let Ok(n) = dev.get_feature(&mut buf) {
            if n > 1 && buf[0] == id {
                return Some(buf);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

impl Connection {
    fn open(shared: Arc<Shared>, device: &DeviceInfo) -> Result<Connection, Error> {
        let dev = Arc::new(HidDevice::open(device)?);
        // Reading the calibration report also switches a Bluetooth controller from its reduced
        // input report to the full one.
        let calibration = read_feature::<{ feature::CALIBRATION_SIZE }>(&dev, feature::CALIBRATION)
            .and_then(|r| Calibration::parse(&r))
            .unwrap_or_default();
        let firmware =
            read_feature::<{ feature::FIRMWARE_INFO_SIZE }>(&dev, feature::FIRMWARE_INFO)
                .and_then(|r| FirmwareInfo::parse(&r));
        let mac = read_feature::<{ feature::PAIRING_INFO_SIZE }>(&dev, feature::PAIRING_INFO)
            .and_then(|r| MacAddress::parse_pairing_info(&r))
            .or_else(|| device.serial.as_deref().and_then(MacAddress::parse_str));
        let info = ControllerInfo {
            transport: device.transport,
            model: device.model,
            mac,
            firmware,
            calibration,
            path: device.path.clone(),
        };
        *lock(&shared.info) = Some(info.clone());

        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let mut audio = None;
        let mut path = match device.transport {
            Transport::Bluetooth => HapticsPath::Bluetooth,
            Transport::Usb => HapticsPath::RumbleFallback,
        };
        let mut status = AudioStatus::default();
        if device.transport == Transport::Usb && shared.options.usb_audio {
            match audio::UsbAudio::start(device, &shared.mixer, &shared.speaker, &shared.mic) {
                Ok(a) => {
                    status = a.status();
                    path = HapticsPath::UsbAudio;
                    audio = Some(a);
                }
                Err(e) => status.error = Some(e.to_string()),
            }
        }
        if device.transport == Transport::Bluetooth {
            status = audio::bluetooth_status();
        }
        *lock(&shared.audio_status) = status;
        *lock(&shared.haptics_path) = path;

        let reader = {
            let (shared, dev, stop, alive) =
                (shared.clone(), dev.clone(), stop.clone(), alive.clone());
            std::thread::Builder::new()
                .name("ds5-input".into())
                .spawn(move || read_loop(&shared, &dev, &stop, &alive))
                .map_err(Error::Io)?
        };
        let writer = {
            let (shared, dev, stop, alive) =
                (shared.clone(), dev.clone(), stop.clone(), alive.clone());
            let vibration_v2 = info.firmware.as_ref().is_none_or(FirmwareInfo::vibration_v2);
            let transport = device.transport;
            std::thread::Builder::new()
                .name("ds5-output".into())
                .spawn(move || {
                    raise_priority();
                    let mut w = Writer::new(&shared, &dev, transport, vibration_v2, path);
                    w.run(&stop, &alive);
                })
                .map_err(Error::Io)?
        };
        let grab = shared.options.grab_os_input.then(|| hid::grab_os_input(device));
        Ok(Connection {
            stop,
            alive,
            device: dev,
            threads: vec![reader, writer],
            audio,
            _grab: grab,
        })
    }
}

fn read_loop(shared: &Shared, dev: &HidDevice, stop: &AtomicBool, alive: &AtomicBool) {
    let mut buf = [0u8; 128];
    while !stop.load(Ordering::Acquire) {
        match dev.read(&mut buf, Duration::from_millis(100)) {
            Ok(0) => continue,
            Ok(n) => {
                let report = &buf[..n];
                if let Some(opus) = bt_audio::mic_payload(report) {
                    shared.mic.push_opus(opus);
                    continue;
                }
                match input::parse(report) {
                    Ok(state) => {
                        let mut store = lock(&shared.input);
                        store.seq += 1;
                        let seq = store.seq;
                        store.latest = state;
                        store.ring[(seq % HISTORY as u64) as usize] = (seq, state);
                        drop(store);
                        AtomicStats::bump(&shared.stats.input_reports);
                        shared.input_notify.notify();
                    }
                    Err(_) => AtomicStats::bump(&shared.stats.input_errors),
                }
            }
            Err(e) => {
                if hid::is_disconnect(&e) || !matches!(e.kind(), io::ErrorKind::Interrupted) {
                    alive.store(false, Ordering::Release);
                    shared.input_notify.notify();
                    shared.haptics.notifier().notify();
                    return;
                }
            }
        }
    }
}

/// Raises the calling thread's scheduling priority where that is allowed without privileges.
fn raise_priority() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: changes only this thread's priority.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
    }
    #[cfg(unix)]
    {
        // A negative nice value needs privileges; failure is harmless.
        // SAFETY: setpriority on the calling thread.
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, -10) };
    }
}

struct Writer<'a> {
    shared: &'a Shared,
    dev: &'a HidDevice,
    transport: Transport,
    options: EncodeOptions,
    path: HapticsPath,
    seq: u8,
    counter: u8,
    sent: Option<OutputState>,
    leds_released: bool,
    mixer: Option<Mixer>,
    block: [Frame; bt_audio::FRAMES_PER_BLOCK],
    speaker_state: audio::BtSpeakerState,
}

impl<'a> Writer<'a> {
    fn new(
        shared: &'a Shared,
        dev: &'a HidDevice,
        transport: Transport,
        vibration_v2: bool,
        path: HapticsPath,
    ) -> Self {
        let mixer = match path {
            HapticsPath::Bluetooth | HapticsPath::RumbleFallback => lock(&shared.mixer).take(),
            _ => None,
        };
        Writer {
            shared,
            dev,
            transport,
            options: EncodeOptions { vibration_v2, release_leds: false },
            path,
            seq: 0,
            counter: 0,
            sent: None,
            // Over USB, and on Linux where the kernel driver has already set up the LEDs, there
            // is no connection animation to wait for.
            leds_released: transport == Transport::Usb,
            mixer,
            block: [[0.0; 2]; bt_audio::FRAMES_PER_BLOCK],
            speaker_state: audio::BtSpeakerState::default(),
        }
    }

    fn next_seq(&mut self) -> u8 {
        let s = self.seq;
        self.seq = (self.seq + 1) & 0x0F;
        s
    }

    fn write(&self, report: &[u8]) -> bool {
        match self.dev.write(report) {
            Ok(()) => true,
            Err(e) => {
                AtomicStats::bump(&self.shared.stats.write_errors);
                !hid::is_disconnect(&e)
            }
        }
    }

    /// Sends the output state if it changed. Returns false if the device is gone.
    fn flush_output(&mut self, extra_rumble: Option<Rumble>) -> bool {
        let mut desired = *lock(&self.shared.output);
        if let Some(r) = extra_rumble {
            if desired.rumble == Rumble::default() {
                desired.rumble = r;
            }
        }
        let wants_leds = desired.lightbar.is_some()
            || desired.player_leds.is_some()
            || desired.led_brightness.is_some();
        if !self.leds_released && wants_leds {
            // Over Bluetooth the firmware owns the LEDs during its pairing animation. Wait for
            // the sensor clock to pass ~3.4 s, then release them once and resend our colours.
            let ts = lock(&self.shared.input).latest.sensor_timestamp;
            if ts >= 10_200_000 {
                self.leds_released = true;
                let base = self.sent.unwrap_or_default();
                let mut c = [0u8; output::COMMON_SIZE];
                let opts = EncodeOptions { release_leds: true, ..self.options };
                base.encode_common(Some(&base), opts, &mut c);
                if !self.send_common(&c) {
                    return false;
                }
                if let Some(sent) = &mut self.sent {
                    sent.lightbar = None;
                    sent.player_leds = None;
                    sent.led_brightness = None;
                }
            } else {
                let prev = self.sent.unwrap_or_default();
                desired.lightbar = prev.lightbar;
                desired.player_leds = prev.player_leds;
                desired.led_brightness = prev.led_brightness;
            }
        }
        if desired.audio.is_none() && self.shared.speaker.is_active() {
            desired.audio = Some(audio::auto_routing(lock(&self.shared.input).latest.headphones));
        }
        if self.sent == Some(desired) {
            return true;
        }
        let mut c = [0u8; output::COMMON_SIZE];
        desired.encode_common(self.sent.as_ref(), self.options, &mut c);
        if !self.send_common(&c) {
            return false;
        }
        self.sent = Some(desired);
        true
    }

    fn send_common(&mut self, c: &[u8; output::COMMON_SIZE]) -> bool {
        let ok = match self.transport {
            Transport::Usb => self.write(&output::usb_report(c)),
            Transport::Bluetooth => {
                let seq = self.next_seq();
                self.write(&output::bt_report(c, seq))
            }
        };
        if ok {
            AtomicStats::bump(&self.shared.stats.output_reports);
        }
        ok
    }

    fn render_block(&mut self, rate: f32) -> bool {
        match &mut self.mixer {
            Some(m) => m.render(&mut self.block, rate),
            None => {
                self.block = [[0.0; 2]; bt_audio::FRAMES_PER_BLOCK];
                false
            }
        }
    }

    fn send_haptics_block(&mut self) -> bool {
        let mut frames = [[0i8; 2]; bt_audio::FRAMES_PER_BLOCK];
        for (o, f) in frames.iter_mut().zip(self.block.iter()) {
            *o = [bt_audio::quantize(f[0]), bt_audio::quantize(f[1])];
        }
        let seq = self.next_seq();
        let counter = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let depth = self.shared.options.bt_buffer_depth;
        let ok = match self.shared.speaker.next_bt_frame(&mut self.speaker_state) {
            Some((opus, target)) => self.write(&bt_audio::speaker_report(
                &opus,
                target,
                &frames,
                seq,
                counter,
                depth,
                self.shared.mic.wants_bt_stream(),
            )),
            None => self.write(&bt_audio::haptics_report(&frames, seq, counter, depth)),
        };
        if ok {
            AtomicStats::bump(&self.shared.stats.haptic_blocks);
        }
        ok
    }

    fn run(&mut self, stop: &AtomicBool, alive: &AtomicBool) {
        let period = Duration::from_secs_f64(
            bt_audio::FRAMES_PER_BLOCK as f64 / bt_audio::HAPTICS_RATE as f64,
        );
        let tail_blocks =
            (self.shared.options.haptics_tail.as_secs_f64() / period.as_secs_f64()).ceil() as u32;
        let notify = self.shared.haptics.notifier();
        let mut next: Option<Instant> = None;
        let mut silent_blocks = 0u32;
        let mut fallback_rumble = Rumble::default();
        while !stop.load(Ordering::Acquire) && alive.load(Ordering::Acquire) {
            let generation = notify.generation();
            let rumble = (self.path == HapticsPath::RumbleFallback).then_some(fallback_rumble);
            if !self.flush_output(rumble) {
                break;
            }
            let streaming = match self.path {
                HapticsPath::Bluetooth => {
                    let active = self.mixer.as_ref().is_some_and(Mixer::is_active)
                        || self.shared.speaker.is_active()
                        || self.shared.mic.wants_bt_stream();
                    if active {
                        silent_blocks = 0;
                    }
                    active || (next.is_some() && silent_blocks < tail_blocks)
                }
                HapticsPath::RumbleFallback => {
                    self.mixer.as_ref().is_some_and(Mixer::is_active)
                        || fallback_rumble != Rumble::default()
                }
                _ => false,
            };
            if !streaming {
                next = None;
                notify.wait(generation, Duration::from_millis(100));
                continue;
            }
            let now = Instant::now();
            let due = *next.get_or_insert(now);
            if now < due {
                std::thread::sleep(due - now);
            }
            match self.path {
                HapticsPath::Bluetooth => {
                    let audible = self.render_block(bt_audio::HAPTICS_RATE as f32);
                    if !audible {
                        silent_blocks += 1;
                    }
                    if !self.send_haptics_block() {
                        break;
                    }
                }
                _ => {
                    // 32 frames at 3 kHz per tick, reduced to one rumble level per side.
                    self.render_block(bt_audio::HAPTICS_RATE as f32);
                    fallback_rumble = envelope_to_rumble(&self.block);
                }
            }
            let after = Instant::now();
            let mut n = due + period;
            if after > n + period * 3 {
                AtomicStats::bump(&self.shared.stats.late_blocks);
                n = after;
            }
            next = Some(n);
        }
        if let Some(m) = self.mixer.take() {
            *lock(&self.shared.mixer) = Some(m);
        }
    }
}

/// Maps a block's peak level per side to rumble motor speeds.
fn envelope_to_rumble(block: &[Frame]) -> Rumble {
    let peak = |c: usize| block.iter().fold(0.0f32, |m, f| m.max(f[c].abs()));
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    Rumble { low: to_u8(peak(0)), high: to_u8(peak(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rumble_fallback_follows_the_envelope() {
        let mut block = [[0.0f32; 2]; 32];
        block[3] = [0.5, -1.0];
        assert_eq!(envelope_to_rumble(&block), Rumble { low: 127, high: 255 });
        assert_eq!(envelope_to_rumble(&[[0.0; 2]; 32]), Rumble::default());
    }

    #[test]
    fn detached_controller_buffers_requests() {
        let c = Controller::detached(Options::default());
        assert!(!c.is_connected());
        c.set_lightbar(Rgb::new(1, 2, 3));
        c.set_trigger(Trigger::Right, TriggerEffect::Feedback { start: 2, strength: 5 }).unwrap();
        assert!(
            c.set_trigger(Trigger::Left, TriggerEffect::Feedback { start: 20, strength: 5 })
                .is_err()
        );
        let s = c.output_state();
        assert_eq!(s.lightbar, Some(Rgb::new(1, 2, 3)));
        assert_eq!(s.right_trigger.0[0], 0x21);
        assert_eq!(c.haptics_path(), HapticsPath::None);
        let mut cur = c.input_cursor();
        let mut v = Vec::new();
        assert_eq!(c.read_inputs(&mut cur, &mut v), 0);
        assert!(v.is_empty());
    }
}
