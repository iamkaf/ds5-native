//! The controller runtime: one reader thread, one writer thread, and a persistent handle that
//! survives disconnection.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::{self, AudioStatus, MicBuffer, MixerLease, MixerSlot, Speaker};
use crate::haptics::{Frame, Haptics};
use crate::hid::{self, DeviceInfo, HidDevice, Model, Transport};
use crate::protocol::bt_audio::{self, BufferDepth};
use crate::protocol::output::{self, EncodeOptions};
use crate::protocol::{
    Calibration, FirmwareInfo, InputState, MacAddress, OutputState, Rgb, Rumble, TriggerEffect,
    crc, feature, input,
};
use crate::util::Notify;

/// Something went wrong opening or talking to a controller.
#[derive(Debug)]
#[non_exhaustive]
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
#[non_exhaustive]
pub enum HapticsPath {
    /// Waveform haptics streamed in Bluetooth report `0x32` at 3 kHz, 8-bit.
    Bluetooth,
    /// Waveform haptics through the controller's USB audio interface at 48 kHz.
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

/// Tuning for a controller connection. Start from `Options::default()` and adjust with the
/// builder methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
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

impl Options {
    /// Sets [`bt_buffer_depth`](Self::bt_buffer_depth).
    pub fn bt_buffer_depth(mut self, depth: BufferDepth) -> Self {
        self.bt_buffer_depth = depth;
        self
    }

    /// Sets [`usb_audio`](Self::usb_audio).
    pub fn usb_audio(mut self, enabled: bool) -> Self {
        self.usb_audio = enabled;
        self
    }

    /// Sets [`haptics_tail`](Self::haptics_tail).
    pub fn haptics_tail(mut self, tail: Duration) -> Self {
        self.haptics_tail = tail;
        self
    }

    /// Sets [`grab_os_input`](Self::grab_os_input).
    pub fn grab_os_input(mut self, grab: bool) -> Self {
        self.grab_os_input = grab;
        self
    }
}

/// Counters for diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Input reports decoded.
    pub input_reports: u64,
    /// Input reports rejected (bad CRC, unknown ID).
    pub input_errors: u64,
    /// Output state reports written.
    pub output_reports: u64,
    /// Haptics blocks written over Bluetooth.
    pub haptic_blocks: u64,
    /// Haptics blocks that went out late enough to risk a gap.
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

fn bump(c: &AtomicU64) {
    c.fetch_add(1, Ordering::Relaxed);
}

impl AtomicStats {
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

/// Minimum spacing between main output reports. Coalesces rapid state changes (a lightbar
/// animated every frame, for example) so they cannot flood the link: over Bluetooth an
/// unthrottled stream of reports overflows BlueZ's queue and drops the device.
const OUTPUT_GAP: Duration = Duration::from_millis(10);

struct InputStore {
    latest: InputState,
    seq: u64,
    ring: Box<[(u64, InputState)]>,
}

impl InputStore {
    /// Whether a report newer than `seq` shows the sensor clock past the Bluetooth pairing
    /// animation (~3.4 s, 10.2 M ticks). Older reports, such as the last of a previous
    /// connection, say nothing about the current connection's clock.
    fn animation_over_since(&self, seq: u64) -> bool {
        self.seq > seq && self.latest.sensor_timestamp >= 10_200_000
    }
}

/// A position in the input history. See [`Controller::input_cursor`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCursor(u64);

impl InputCursor {
    /// The position as a number, for storing a cursor across a language boundary.
    pub const fn to_raw(self) -> u64 {
        self.0
    }

    /// A cursor from [`to_raw`](Self::to_raw).
    pub const fn from_raw(raw: u64) -> InputCursor {
        InputCursor(raw)
    }
}

/// State shared by the handle and the connection's threads. It never owns the threads, so
/// dropping the last handle always stops them.
struct Shared {
    options: Options,
    notify: Arc<Notify>,
    input: Mutex<InputStore>,
    input_notify: Notify,
    output: Mutex<OutputState>,
    haptics: Haptics,
    mixer: MixerSlot,
    speaker: Speaker,
    mic: Arc<MicBuffer>,
    info: Mutex<Option<ControllerInfo>>,
    haptics_path: Mutex<HapticsPath>,
    audio_status: Mutex<AudioStatus>,
    stats: AtomicStats,
}

/// Owns the connection; dropped when the last [`Controller`] handle goes away.
struct Owner {
    shared: Arc<Shared>,
    /// Held for the whole of a connect or disconnect, so they never interleave.
    conn: Mutex<Option<Connection>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        drop(lock(&self.conn).take());
    }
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
/// and input stays at its last value. Dropping the last handle closes the connection.
#[derive(Clone)]
pub struct Controller {
    owner: Arc<Owner>,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // One lock at a time: `attach` holds `conn` while it writes `info`.
        let info = self.info();
        let connected = self.is_connected();
        f.debug_struct("Controller").field("info", &info).field("connected", &connected).finish()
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

    fn shared(&self) -> &Shared {
        &self.owner.shared
    }

    /// A handle with no connection yet.
    pub(crate) fn detached(options: Options) -> Controller {
        let notify = Arc::new(Notify::default());
        let (haptics, mixer) = Haptics::with_notify(notify.clone());
        let shared = Arc::new(Shared {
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
            speaker: Speaker::new(notify.clone()),
            mic: Arc::new(MicBuffer::new()),
            info: Mutex::new(None),
            haptics_path: Mutex::new(HapticsPath::None),
            audio_status: Mutex::new(AudioStatus::default()),
            stats: AtomicStats::default(),
            notify,
        });
        Controller { owner: Arc::new(Owner { shared, conn: Mutex::new(None) }) }
    }

    /// Opens `device` and makes it this controller's connection, replacing any previous one.
    pub(crate) fn attach(&self, device: &DeviceInfo) -> Result<(), Error> {
        let mut conn = lock(&self.owner.conn);
        // Stop the old connection completely (threads joined, mixers returned) before the new
        // one starts.
        drop(conn.take());
        *lock(&self.shared().haptics_path) = HapticsPath::None;
        *conn = Some(Connection::open(self.owner.shared.clone(), device)?);
        bump(&self.shared().stats.connections);
        Ok(())
    }

    /// Stops and drops the current connection, if any.
    pub(crate) fn detach(&self) {
        let mut conn = lock(&self.owner.conn);
        drop(conn.take());
        *lock(&self.shared().haptics_path) = HapticsPath::None;
    }

    /// Whether the controller is currently connected and responding.
    pub fn is_connected(&self) -> bool {
        lock(&self.owner.conn).as_ref().is_some_and(|c| c.alive.load(Ordering::Acquire))
    }

    /// Static information about the current (or last) connection.
    pub fn info(&self) -> Option<ControllerInfo> {
        lock(&self.shared().info).clone()
    }

    /// The controller's Bluetooth address, its stable identity.
    pub fn mac(&self) -> Option<MacAddress> {
        lock(&self.shared().info).as_ref().and_then(|i| i.mac)
    }

    /// Latest input state.
    pub fn input(&self) -> InputState {
        lock(&self.shared().input).latest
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
        InputCursor(lock(&self.shared().input).seq)
    }

    /// Appends every input report received since `cursor` to `out` and advances the cursor.
    ///
    /// Controllers report at 250 Hz (USB) to about 800 Hz (Bluetooth); use this for motion
    /// sensing, which needs every sample. The last 512 reports are kept; returns how many
    /// were skipped because the cursor fell further behind.
    pub fn read_inputs(&self, cursor: &mut InputCursor, out: &mut Vec<InputState>) -> u64 {
        let store = lock(&self.shared().input);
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
        let n = &self.shared().input_notify;
        let g = n.generation();
        n.wait(g, timeout) != g
    }

    fn update_output(&self, f: impl FnOnce(&mut OutputState)) {
        f(&mut lock(&self.shared().output));
        self.shared().notify.notify();
    }

    /// The output state as requested so far.
    pub fn output_state(&self) -> OutputState {
        *lock(&self.shared().output)
    }

    /// Replaces the whole output state.
    pub fn set_output_state(&self, state: OutputState) {
        self.update_output(|s| *s = state);
    }

    /// Sets the lightbar colour.
    ///
    /// Like every output setter this is cheap to call every frame: changes are coalesced and
    /// sent at most every 10 ms.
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

    /// Sets conventional rumble. While non-zero, the controller silences HD haptics; setting
    /// it back to zero restores them. Prefer [`haptics`](Self::haptics) where available.
    pub fn set_rumble(&self, low: u8, high: u8) {
        self.update_output(|s| s.rumble = Rumble { low, high });
    }

    /// Sets audio routing and volumes. Until called, the operating system's routing is kept.
    pub fn set_audio(&self, audio: crate::protocol::AudioConfig) {
        self.update_output(|s| s.audio = Some(audio));
    }

    /// The haptics front end. Clone it freely; it stays valid across reconnections.
    pub fn haptics(&self) -> &Haptics {
        &self.shared().haptics
    }

    /// How haptics currently reach the controller.
    pub fn haptics_path(&self) -> HapticsPath {
        *lock(&self.shared().haptics_path)
    }

    /// The speaker front end: plays sources as audio on the controller.
    pub fn speaker(&self) -> &Speaker {
        &self.shared().speaker
    }

    /// Microphone samples (mono, 48 kHz) captured from the controller, when available.
    pub fn microphone(&self) -> &MicBuffer {
        &self.shared().mic
    }

    /// State of the audio paths (speaker, microphone, USB audio device).
    pub fn audio_status(&self) -> AudioStatus {
        lock(&self.shared().audio_status).clone()
    }

    /// Diagnostic counters.
    pub fn stats(&self) -> Stats {
        self.shared().stats.snapshot()
    }

    /// Whether two handles refer to the same controller.
    pub fn same_as(&self, other: &Controller) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
    }

    /// Closes the connection now rather than when the last handle is dropped. Other handles
    /// see the controller as disconnected.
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

/// One open connection. Dropping it stops and joins every thread it started.
struct Connection {
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    notify: Arc<Notify>,
    threads: Vec<JoinHandle<()>>,
    audio: Option<audio::UsbAudio>,
    _grab: Option<hid::InputGrab>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.notify.notify();
        drop(self.audio.take());
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        self.alive.store(false, Ordering::Release);
    }
}

/// Reads feature report `id`, checking its length (and CRC over Bluetooth).
fn read_feature<const N: usize>(dev: &HidDevice, id: u8, bluetooth: bool) -> Option<[u8; N]> {
    for _ in 0..3 {
        let mut buf = [0u8; N];
        buf[0] = id;
        if let Ok(n) = dev.get_feature(&mut buf) {
            if n >= N && buf[0] == id && (!bluetooth || crc::verify(crc::SEED_FEATURE, &buf)) {
                return Some(buf);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Reads a controller's address without starting a connection. Used by the hub to recognise
/// a controller before deciding what to do with it.
pub(crate) fn probe_mac(device: &DeviceInfo) -> Result<Option<MacAddress>, Error> {
    let dev = HidDevice::open(device)?;
    let bt = device.transport == Transport::Bluetooth;
    Ok(read_feature::<{ feature::PAIRING_INFO_SIZE }>(&dev, feature::PAIRING_INFO, bt)
        .and_then(|r| MacAddress::parse_pairing_info(&r))
        .or_else(|| device.serial.as_deref().and_then(MacAddress::parse_str)))
}

impl Connection {
    fn open(shared: Arc<Shared>, device: &DeviceInfo) -> Result<Connection, Error> {
        let dev = Arc::new(HidDevice::open(device)?);
        let bt = device.transport == Transport::Bluetooth;
        // Reading the calibration report also switches a Bluetooth controller from its reduced
        // input report to the full one.
        let calibration =
            read_feature::<{ feature::CALIBRATION_SIZE }>(&dev, feature::CALIBRATION, bt)
                .and_then(|r| Calibration::parse(&r))
                .unwrap_or_default();
        let firmware =
            read_feature::<{ feature::FIRMWARE_INFO_SIZE }>(&dev, feature::FIRMWARE_INFO, bt)
                .and_then(|r| FirmwareInfo::parse(&r));
        let mac = read_feature::<{ feature::PAIRING_INFO_SIZE }>(&dev, feature::PAIRING_INFO, bt)
            .and_then(|r| MacAddress::parse_pairing_info(&r))
            .or_else(|| device.serial.as_deref().and_then(MacAddress::parse_str));
        let vibration_v2 = firmware.as_ref().is_none_or(FirmwareInfo::vibration_v2);
        *lock(&shared.info) = Some(ControllerInfo {
            transport: device.transport,
            model: device.model,
            mac,
            firmware,
            calibration,
            path: device.path.clone(),
        });

        // From here on, an early return drops `conn`, which stops whatever already started.
        let mut conn = Connection {
            stop: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
            notify: shared.notify.clone(),
            threads: Vec::new(),
            audio: None,
            _grab: shared.options.grab_os_input.then(|| hid::grab_os_input(device)),
        };
        let mut path = if bt { HapticsPath::Bluetooth } else { HapticsPath::RumbleFallback };
        let mut status = AudioStatus::default();
        if !bt && shared.options.usb_audio {
            match audio::UsbAudio::start(
                device,
                &shared.mixer,
                &shared.speaker,
                &shared.mic,
                &shared.notify,
            ) {
                Ok(a) => {
                    status = a.status();
                    path = HapticsPath::UsbAudio;
                    conn.audio = Some(a);
                }
                Err(e) => status.error = Some(e.to_string()),
            }
        }
        if bt {
            status = audio::bluetooth_status();
        }
        *lock(&shared.audio_status) = status;
        *lock(&shared.haptics_path) = path;

        let audio_failed = conn.audio.as_ref().map(audio::UsbAudio::failed_flag);
        let (s, d, stop, alive) =
            (shared.clone(), dev.clone(), conn.stop.clone(), conn.alive.clone());
        conn.threads.push(
            std::thread::Builder::new()
                .name("ds5-input".into())
                .spawn(move || read_loop(&s, &d, &stop, &alive))
                .map_err(Error::Io)?,
        );
        let (s, d, stop, alive) =
            (shared.clone(), dev.clone(), conn.stop.clone(), conn.alive.clone());
        let transport = device.transport;
        let model = device.model;
        conn.threads.push(
            std::thread::Builder::new()
                .name("ds5-output".into())
                .spawn(move || {
                    raise_priority();
                    let mut w =
                        Writer::new(&s, &d, transport, model, vibration_v2, path, audio_failed);
                    w.run(&stop, &alive);
                })
                .map_err(Error::Io)?,
        );
        Ok(conn)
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
                    if crc::verify(crc::SEED_INPUT, &report[..input::BT_SIZE]) {
                        shared.mic.push_opus(opus);
                    } else {
                        bump(&shared.stats.input_errors);
                    }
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
                        bump(&shared.stats.input_reports);
                        shared.input_notify.notify();
                    }
                    Err(_) => bump(&shared.stats.input_errors),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if !stop.load(Ordering::Acquire) {
        // The device went away (or failed): mark the connection dead and wake everyone.
        alive.store(false, Ordering::Release);
        shared.input_notify.notify();
        shared.notify.notify();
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

/// Outcome of one write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// Written.
    Ok,
    /// Nothing needed sending.
    Unchanged,
    /// The write failed; try again later.
    Failed,
    /// The device is gone.
    Gone,
}

struct Writer<'a> {
    shared: &'a Shared,
    dev: &'a HidDevice,
    transport: Transport,
    model: Model,
    options: EncodeOptions,
    path: HapticsPath,
    audio_failed: Option<Arc<AtomicBool>>,
    seq: u8,
    counter: u8,
    sent: Option<OutputState>,
    last_output: Option<Instant>,
    leds_released: bool,
    /// The input sequence when this writer started: until a report arrives after it, the
    /// latest input is the previous connection's.
    input_seq: u64,
    mixer: Option<MixerLease>,
    block: [Frame; bt_audio::FRAMES_PER_BLOCK],
    speaker_state: audio::BtSpeakerState,
}

impl<'a> Writer<'a> {
    fn new(
        shared: &'a Shared,
        dev: &'a HidDevice,
        transport: Transport,
        model: Model,
        vibration_v2: bool,
        path: HapticsPath,
        audio_failed: Option<Arc<AtomicBool>>,
    ) -> Self {
        let mixer = matches!(path, HapticsPath::Bluetooth | HapticsPath::RumbleFallback)
            .then(|| MixerLease::take(&shared.mixer));
        Writer {
            shared,
            dev,
            transport,
            model,
            options: EncodeOptions { vibration_v2, release_leds: false },
            path,
            audio_failed,
            seq: 0,
            counter: 0,
            sent: None,
            last_output: None,
            // Over USB there is no pairing animation to wait for.
            leds_released: transport == Transport::Usb,
            // The reader may already have counted a report of this connection; waiting for
            // the next one costs one report's time.
            input_seq: lock(&shared.input).seq,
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

    fn write(&self, report: &[u8]) -> Sent {
        match self.dev.write(report) {
            Ok(()) => Sent::Ok,
            Err(e) => {
                bump(&self.shared.stats.write_errors);
                if hid::is_disconnect(&e) { Sent::Gone } else { Sent::Failed }
            }
        }
    }

    fn send_common(&mut self, c: &[u8; output::COMMON_SIZE]) -> Sent {
        let r = match self.transport {
            Transport::Usb => match self.model {
                Model::DualSenseEdge => self.write(&output::usb_report_edge(c)),
                Model::DualSense => self.write(&output::usb_report(c)),
            },
            Transport::Bluetooth => {
                let seq = self.next_seq();
                self.write(&output::bt_report(c, seq))
            }
        };
        if r == Sent::Ok {
            bump(&self.shared.stats.output_reports);
        }
        r
    }

    /// The state to send now, after LED and routing adjustments.
    fn desired(&mut self, fallback_rumble: Option<Rumble>) -> OutputState {
        let mut desired = *lock(&self.shared.output);
        if let Some(r) = fallback_rumble {
            if desired.rumble == Rumble::default() {
                desired.rumble = r;
            }
        }
        if !self.leds_released {
            // Over Bluetooth the firmware owns the LEDs during its pairing animation. Our LED
            // fields are held back until it ends (see `flush_output`).
            let prev = self.sent.unwrap_or_default();
            desired.lightbar = prev.lightbar;
            desired.player_leds = prev.player_leds;
            desired.led_brightness = prev.led_brightness;
        }
        if desired.audio.is_none() && self.shared.speaker.is_active() {
            let s = lock(&self.shared.input).latest;
            desired.audio = Some(audio::auto_routing(s.headphones, s.mic_muted));
        }
        desired
    }

    /// Sends the output state if it changed. The cached state only advances on success, so a
    /// failed write is retried.
    fn flush_output(&mut self, fallback_rumble: Option<Rumble>) -> Sent {
        let state = *lock(&self.shared.output);
        let wants_leds = state.lightbar.is_some()
            || state.player_leds.is_some()
            || state.led_brightness.is_some();
        if !self.leds_released && wants_leds {
            // Release the LEDs once this connection's sensor clock passes ~3.4 s.
            if lock(&self.shared.input).animation_over_since(self.input_seq) {
                let base = self.sent.unwrap_or_default();
                let mut c = [0u8; output::COMMON_SIZE];
                base.encode_common(
                    Some(&base),
                    EncodeOptions { release_leds: true, ..self.options },
                    &mut c,
                );
                let r = self.send_common(&c);
                if r != Sent::Ok {
                    return r;
                }
                self.leds_released = true;
                if let Some(sent) = &mut self.sent {
                    sent.lightbar = None;
                    sent.player_leds = None;
                    sent.led_brightness = None;
                }
            }
        }
        let desired = self.desired(fallback_rumble);
        if self.sent == Some(desired) {
            return Sent::Unchanged;
        }
        let mut c = [0u8; output::COMMON_SIZE];
        desired.encode_common(self.sent.as_ref(), self.options, &mut c);
        let r = self.send_common(&c);
        if r == Sent::Ok {
            self.sent = Some(desired);
        }
        r
    }

    fn render_block(&mut self, rate: f32) -> bool {
        match self.mixer.as_mut().and_then(MixerLease::get) {
            Some(m) => m.render(&mut self.block, rate),
            None => {
                self.block = [[0.0; 2]; bt_audio::FRAMES_PER_BLOCK];
                false
            }
        }
    }

    fn send_haptics_block(&mut self) -> Sent {
        let mut frames = [[0i8; 2]; bt_audio::FRAMES_PER_BLOCK];
        for (o, f) in frames.iter_mut().zip(self.block.iter()) {
            *o = [bt_audio::quantize(f[0]), bt_audio::quantize(f[1])];
        }
        let seq = self.next_seq();
        let counter = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let depth = self.shared.options.bt_buffer_depth;
        let mic = self.shared.mic.wants_bt_stream();
        let r = match self.shared.speaker.next_bt_frame(&mut self.speaker_state) {
            Some((opus, target)) => self
                .write(&bt_audio::speaker_report(&opus, target, &frames, seq, counter, depth, mic)),
            None => self.write(&bt_audio::haptics_report(&frames, seq, counter, depth, mic)),
        };
        if r == Sent::Ok {
            bump(&self.shared.stats.haptic_blocks);
        }
        r
    }

    /// Switches to rumble emulation when the USB audio device stops working.
    fn check_audio(&mut self) {
        if self.path == HapticsPath::UsbAudio
            && self.audio_failed.as_ref().is_some_and(|f| f.load(Ordering::Acquire))
        {
            self.path = HapticsPath::RumbleFallback;
            self.mixer = Some(MixerLease::take(&self.shared.mixer));
            *lock(&self.shared.haptics_path) = HapticsPath::RumbleFallback;
            let mut status = lock(&self.shared.audio_status);
            status.speaker = false;
            status.microphone = false;
            status.error = Some("the USB audio device stopped working".into());
        }
    }

    fn run(&mut self, stop: &AtomicBool, alive: &AtomicBool) {
        let period = Duration::from_secs_f64(
            bt_audio::FRAMES_PER_BLOCK as f64 / bt_audio::HAPTICS_RATE as f64,
        );
        let tail_blocks =
            (self.shared.options.haptics_tail.as_secs_f64() / period.as_secs_f64()).ceil() as u32;
        let notify = &self.shared.notify;
        let mut next: Option<Instant> = None;
        let mut silent_blocks = 0u32;
        let mut fallback_rumble = Rumble::default();
        while !stop.load(Ordering::Acquire) && alive.load(Ordering::Acquire) {
            let generation = notify.generation();
            self.check_audio();

            // Main output, at most once per OUTPUT_GAP.
            let now = Instant::now();
            let output_due = self.last_output.map_or(now, |t| t + OUTPUT_GAP);
            let mut output_waiting = false;
            if now >= output_due {
                let rumble = (self.path == HapticsPath::RumbleFallback).then_some(fallback_rumble);
                match self.flush_output(rumble) {
                    Sent::Gone => break,
                    Sent::Ok | Sent::Failed => self.last_output = Some(now),
                    Sent::Unchanged => {}
                }
            } else {
                output_waiting = true;
            }

            let streaming = match self.path {
                HapticsPath::Bluetooth => {
                    let active = self.mixer.as_ref().is_some_and(MixerLease::is_active)
                        || self.shared.speaker.is_active()
                        || self.shared.mic.wants_bt_stream();
                    if active {
                        silent_blocks = 0;
                    }
                    active || (next.is_some() && silent_blocks < tail_blocks)
                }
                HapticsPath::RumbleFallback => {
                    self.mixer.as_ref().is_some_and(MixerLease::is_active)
                        || fallback_rumble != Rumble::default()
                }
                _ => false,
            };
            if !streaming {
                next = None;
                let wait = if output_waiting {
                    output_due.saturating_duration_since(Instant::now())
                } else {
                    Duration::from_millis(100)
                };
                notify.wait(generation, wait);
                continue;
            }
            let now = Instant::now();
            let due = *next.get_or_insert(now);
            if now < due {
                std::thread::sleep(due - now);
            }
            match self.path {
                HapticsPath::Bluetooth => {
                    if !self.render_block(bt_audio::HAPTICS_RATE as f32) {
                        silent_blocks += 1;
                    }
                    if self.send_haptics_block() == Sent::Gone {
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
                bump(&self.shared.stats.late_blocks);
                n = after;
            }
            next = Some(n);
        }
        if !stop.load(Ordering::Acquire) {
            alive.store(false, Ordering::Release);
            self.shared.input_notify.notify();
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
    fn disconnected_controllers_have_distinct_identities() {
        let a = Controller::detached(Options::default());
        let b = Controller::detached(Options::default());
        let event = b.clone();
        assert!(!a.same_as(&event));
        assert!(b.same_as(&event));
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
        c.close();
    }

    #[test]
    fn leds_wait_for_input_from_the_new_connection() {
        // The previous connection's last report, still the latest when a new writer starts.
        let latest = InputState { sensor_timestamp: 11_000_000, ..InputState::default() };
        let mut store = InputStore { latest, seq: 7, ring: Box::new([]) };
        assert!(!store.animation_over_since(7));
        store.seq = 8;
        assert!(store.animation_over_since(7));
        store.latest.sensor_timestamp = 2_000_000;
        assert!(!store.animation_over_since(7));
    }

    #[test]
    fn options_builder() {
        let o = Options::default().grab_os_input(true).usb_audio(false);
        assert!(o.grab_os_input && !o.usb_audio);
    }
}
