//! Speaker, microphone and the USB audio interface.
//!
//! Over USB the controller is also a sound card with four 48 kHz playback channels (1-2 feed
//! the speaker and headphone jack, 3-4 drive the grip actuators) and a two-channel microphone.
//! A wired [`Controller`](crate::Controller) runs that device: it renders HD haptics and speaker audio into one stream and
//! captures the microphone.
//!
//! Over Bluetooth, speaker audio is Opus-encoded into the same reports as haptics, and the
//! microphone streams back as Opus inside input reports. Both need the system's libopus,
//! loaded at runtime; without it they report themselves unavailable.

pub(crate) mod dl;
pub(crate) mod opus;

#[cfg(target_os = "linux")]
mod alsa;
#[cfg(windows)]
mod wasapi;

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use crate::haptics::{Frame, Haptics, Mixer, Source, Voice};
use crate::hid::DeviceInfo;
use crate::protocol::bt_audio::{OPUS_FRAME_SIZE, SPEAKER_DAC_RATE, SpeakerTarget};
use crate::protocol::{AudioConfig, AudioOutput};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which audio features work on the current connection, and why not when they don't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioStatus {
    /// Speaker and headphone output is available.
    pub speaker: bool,
    /// Microphone capture is available.
    pub microphone: bool,
    /// The platform audio device used over USB, if any.
    pub device: Option<String>,
    /// Why something is unavailable.
    pub error: Option<String>,
}

pub(crate) fn bluetooth_status() -> AudioStatus {
    if opus::available() {
        AudioStatus { speaker: true, microphone: true, device: None, error: None }
    } else {
        AudioStatus {
            error: Some(
                "libopus not found: Bluetooth speaker and microphone are unavailable".into(),
            ),
            ..AudioStatus::default()
        }
    }
}

/// Routing to use when the game plays speaker audio without configuring audio itself.
pub(crate) fn auto_routing(headphones: bool) -> AudioConfig {
    AudioConfig {
        output: if headphones { AudioOutput::Headphones } else { AudioOutput::Speaker },
        ..AudioConfig::default()
    }
}

/// Plays audio through the controller's speaker or headphone jack.
///
/// The same [`Source`] building blocks used for haptics work here; [`Clip`](crate::haptics::Clip)
/// plays recorded sound at any sample rate. The speaker is mono and plays the right channel;
/// headphones get both.
pub struct Speaker {
    front: Haptics,
    mixer: MixerSlot,
    target: Mutex<SpeakerTarget>,
}

impl std::fmt::Debug for Speaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Speaker").field("active_voices", &self.front.active_voices()).finish()
    }
}

impl Speaker {
    pub(crate) fn new() -> Speaker {
        let (front, mixer) = Haptics::new();
        Speaker {
            front,
            mixer: Arc::new(Mutex::new(Some(mixer))),
            target: Mutex::new(SpeakerTarget::Speaker),
        }
    }

    /// Starts playing `source` as audio.
    pub fn play(&self, source: impl Source) -> Voice {
        self.front.play(source)
    }

    /// Stops all speaker audio.
    pub fn stop_all(&self) {
        self.front.stop_all();
    }

    /// Master volume (linear).
    pub fn set_volume(&self, gain: f32) {
        self.front.set_master_gain(gain);
    }

    /// Over Bluetooth, sends audio to the speaker or to the headphone jack. Over USB, routing
    /// is set with [`Controller::set_audio`](crate::Controller::set_audio).
    pub fn set_bluetooth_target(&self, target: SpeakerTarget) {
        *lock(&self.target) = target;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.front.active_voices() > 0
    }

    /// Renders and encodes the next Bluetooth speaker frame, if anything is playing.
    pub(crate) fn next_bt_frame(
        &self,
        state: &mut BtSpeakerState,
    ) -> Option<([u8; OPUS_FRAME_SIZE], SpeakerTarget)> {
        if !self.is_active() && state.drain == 0 {
            return None;
        }
        if state.encoder.is_none() {
            state.encoder = Some(opus::Encoder::new()?);
        }
        let mut guard = lock(&self.mixer);
        let mixer = guard.as_mut()?;
        // 480 frames at the controller's 45 kHz clock last exactly one 10⅔ ms report.
        let mut buf = [[0.0f32; 2]; 480];
        if mixer.render(&mut buf, SPEAKER_DAC_RATE as f32) {
            state.drain = 8;
        } else {
            state.drain = state.drain.saturating_sub(1);
        }
        drop(guard);
        let mut pcm = [0i16; 960];
        for (i, f) in buf.iter().enumerate() {
            pcm[2 * i] = to_i16(f[0]);
            pcm[2 * i + 1] = to_i16(f[1]);
        }
        let mut out = [0u8; OPUS_FRAME_SIZE];
        state.encoder.as_mut()?.encode(&pcm, &mut out)?;
        Some((out, *lock(&self.target)))
    }
}

/// Per-connection Bluetooth speaker encoder state.
#[derive(Default)]
pub(crate) struct BtSpeakerState {
    encoder: Option<opus::Encoder>,
    /// Silent frames still to send after the last voice ends.
    drain: u8,
}

#[inline]
fn to_i16(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Microphone samples from the controller: mono, 48 kHz, `-1.0..=1.0`.
///
/// Capture runs only between [`start`](Self::start) and [`stop`](Self::stop). Samples are
/// kept for one second; read them regularly.
pub struct MicBuffer {
    enabled: AtomicBool,
    buf: Mutex<VecDeque<f32>>,
    decoder: Mutex<Option<opus::Decoder>>,
}

impl std::fmt::Debug for MicBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MicBuffer").field("enabled", &self.enabled.load(Ordering::Relaxed)).finish()
    }
}

const MIC_CAPACITY: usize = 48_000;

impl MicBuffer {
    pub(crate) fn new() -> MicBuffer {
        MicBuffer {
            enabled: AtomicBool::new(false),
            buf: Mutex::new(VecDeque::with_capacity(MIC_CAPACITY)),
            decoder: Mutex::new(None),
        }
    }

    /// Starts capturing. Over Bluetooth this also starts the audio stream to the controller.
    pub fn start(&self) {
        self.enabled.store(true, Ordering::Release);
    }

    /// Stops capturing and discards buffered samples.
    pub fn stop(&self) {
        self.enabled.store(false, Ordering::Release);
        lock(&self.buf).clear();
    }

    /// Whether capture is on.
    pub fn is_capturing(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Sample rate of the captured audio.
    pub const fn sample_rate(&self) -> u32 {
        48_000
    }

    /// Moves up to `out.len()` samples into `out`; returns how many.
    pub fn read(&self, out: &mut [f32]) -> usize {
        let mut b = lock(&self.buf);
        let n = out.len().min(b.len());
        for (o, s) in out.iter_mut().zip(b.drain(..n)) {
            *o = s;
        }
        n
    }

    /// Samples waiting to be read.
    pub fn available(&self) -> usize {
        lock(&self.buf).len()
    }

    pub(crate) fn wants_bt_stream(&self) -> bool {
        self.is_capturing()
    }

    pub(crate) fn push(&self, samples: impl IntoIterator<Item = f32>) {
        if !self.is_capturing() {
            return;
        }
        let mut b = lock(&self.buf);
        for s in samples {
            if b.len() == MIC_CAPACITY {
                b.pop_front();
            }
            b.push_back(s);
        }
    }

    pub(crate) fn push_opus(&self, packet: &[u8]) {
        if !self.is_capturing() {
            return;
        }
        let mut dec = lock(&self.decoder);
        if dec.is_none() {
            *dec = opus::Decoder::new();
        }
        let Some(d) = dec.as_mut() else { return };
        let mut pcm = [0i16; 960];
        if let Some(n) = d.decode(packet, &mut pcm) {
            self.push(pcm[..n].iter().map(|&s| s as f32 / 32768.0));
        }
    }
}

/// Mixer storage shared between a controller and whichever thread renders it.
pub(crate) type MixerSlot = Arc<Mutex<Option<Mixer>>>;

/// A platform playback stream for the 4-channel USB device.
pub(crate) trait Playback: Send {
    /// Renders and writes about one period, blocking until the device accepts it.
    fn run_block(&mut self, renderer: &mut UsbRenderer) -> io::Result<()>;
}

/// A platform capture stream for the USB microphone.
pub(crate) trait Capture: Send {
    /// Blocks for about one period and appends mono samples to `out`.
    fn read(&mut self, out: &mut Vec<f32>) -> io::Result<()>;
}

/// The opened platform streams.
pub(crate) struct UsbDevice {
    pub(crate) playback: Box<dyn Playback>,
    pub(crate) capture: Option<Box<dyn Capture>>,
    pub(crate) name: String,
    pub(crate) capture_error: Option<String>,
}

/// The USB audio interface of a wired controller.
pub(crate) struct UsbAudio {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    status: AudioStatus,
}

impl std::fmt::Debug for UsbAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsbAudio").field("status", &self.status).finish()
    }
}

impl Drop for UsbAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// Mixes one block for the 4-channel USB stream: speaker in channels 1-2, haptics in 3-4.
pub(crate) struct UsbRenderer {
    haptics: Option<Mixer>,
    speaker: Option<Mixer>,
    hbuf: Vec<Frame>,
    sbuf: Vec<Frame>,
}

impl UsbRenderer {
    /// Renders `frames` frames at `rate`, handing each 4-channel frame to `write`.
    pub(crate) fn render(
        &mut self,
        frames: usize,
        rate: f32,
        mut write: impl FnMut(usize, [f32; 4]),
    ) {
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(self.hbuf.len());
            let (h, s) = (&mut self.hbuf[..n], &mut self.sbuf[..n]);
            match &mut self.haptics {
                Some(m) => {
                    m.render(h, rate);
                }
                None => h.fill([0.0; 2]),
            }
            match &mut self.speaker {
                Some(m) => {
                    m.render(s, rate);
                }
                None => s.fill([0.0; 2]),
            }
            for i in 0..n {
                write(done + i, [s[i][0], s[i][1], h[i][0], h[i][1]]);
            }
            done += n;
        }
    }
}

#[cfg(target_os = "linux")]
use alsa::open as open_platform;
#[cfg(windows)]
use wasapi::open as open_platform;

#[cfg(not(any(target_os = "linux", windows)))]
fn open_platform(_device: &DeviceInfo) -> io::Result<UsbDevice> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "USB audio is not implemented on this platform"))
}

impl UsbAudio {
    /// Opens the audio device belonging to `device` and starts streaming. Takes the haptics and
    /// speaker mixers for as long as it runs and puts them back when stopped.
    pub(crate) fn start(
        device: &DeviceInfo,
        haptics: &MixerSlot,
        speaker: &Speaker,
        mic: &Arc<MicBuffer>,
    ) -> io::Result<UsbAudio> {
        let dev = open_platform(device)?;
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let status = AudioStatus {
            speaker: true,
            microphone: dev.capture.is_some(),
            device: Some(dev.name.clone()),
            error: dev.capture_error.clone(),
        };
        let mut playback = dev.playback;
        {
            let stop = stop.clone();
            let (hslot, sslot) = (haptics.clone(), speaker.mixer.clone());
            threads.push(std::thread::Builder::new().name("ds5-usb-audio".into()).spawn(
                move || {
                    let mut r = UsbRenderer {
                        haptics: lock(&hslot).take(),
                        speaker: lock(&sslot).take(),
                        hbuf: vec![[0.0; 2]; 1024],
                        sbuf: vec![[0.0; 2]; 1024],
                    };
                    let mut failures = 0;
                    while !stop.load(Ordering::Acquire) {
                        match playback.run_block(&mut r) {
                            Ok(()) => failures = 0,
                            Err(_) => {
                                failures += 1;
                                if failures > 50 {
                                    break;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(10));
                            }
                        }
                    }
                    drop(playback);
                    *lock(&hslot) = r.haptics.take();
                    *lock(&sslot) = r.speaker.take();
                },
            )?);
        }
        if let Some(mut capture) = dev.capture {
            let stop = stop.clone();
            let mic = mic.clone();
            threads.push(std::thread::Builder::new().name("ds5-usb-mic".into()).spawn(
                move || {
                    let mut buf = Vec::with_capacity(4096);
                    while !stop.load(Ordering::Acquire) {
                        buf.clear();
                        if capture.read(&mut buf).is_err() {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                            continue;
                        }
                        mic.push(buf.iter().copied());
                    }
                },
            )?);
        }
        Ok(UsbAudio { stop, threads, status })
    }

    pub(crate) fn status(&self) -> AudioStatus {
        self.status.clone()
    }
}
