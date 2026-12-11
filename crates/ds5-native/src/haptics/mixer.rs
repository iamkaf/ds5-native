//! Voice management and mixing.
//!
//! Game threads talk to the mixer through [`Haptics`]: starting a voice pushes it onto a short
//! queue, and every later change goes through atomics in the voice's [`Voice`] handle. The
//! output thread owns the [`Mixer`]. It only ever *tries* to lock the queue, so a game thread
//! can never stall it, and it hands finished sources back to game threads to free.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{Frame, RenderContext, Source, Status};
use crate::util::Notify;

/// Most voices that play at once. Starting another stops the oldest.
pub const MAX_VOICES: usize = 64;
const BLOCK: usize = 256;

#[derive(Debug)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    const fn zero() -> AtomicF32 {
        AtomicF32(AtomicU32::new(0))
    }
    fn new(v: f32) -> AtomicF32 {
        AtomicF32(AtomicU32::new(v.to_bits()))
    }
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

#[derive(Debug)]
struct VoiceState {
    gain: AtomicF32,
    pan: AtomicF32,
    /// NaN until the game sets one; `set_param` never stores a NaN.
    params: [AtomicF32; 4],
    /// Fade-out time in seconds once stopped; NaN while playing.
    stop: AtomicF32,
    finished: AtomicBool,
}

/// Handle to a playing source. Cheap to clone; dropping it does not stop the voice.
#[derive(Clone, Debug)]
pub struct Voice {
    state: Arc<VoiceState>,
}

impl Voice {
    /// Sets the voice gain (linear, `1.0` = as authored). Changes are smoothed over one block.
    pub fn set_gain(&self, gain: f32) {
        self.state.gain.set(gain.max(0.0));
    }

    /// Sets the stereo position: `-1.0` left grip only, `0.0` both, `1.0` right grip only.
    pub fn set_pan(&self, pan: f32) {
        self.state.pan.set(pan.clamp(-1.0, 1.0));
    }

    /// Sets free parameter `index` (`0..4`), which the source reads from its
    /// [`RenderContext`]. Effects document their parameters.
    ///
    /// Until a parameter is first set, effects use the value they were made with; from then on
    /// it means exactly what was set, `0.0` included. A parameter cannot be unset again.
    ///
    /// Non-finite values and indices past 3 are ignored.
    pub fn set_param(&self, index: usize, value: f32) {
        if !value.is_finite() {
            return;
        }
        if let Some(p) = self.state.params.get(index) {
            p.set(value);
        }
    }

    /// Stops the voice with a short fade to avoid a click.
    pub fn stop(&self) {
        self.stop_with_fade(0.01);
    }

    /// Stops the voice, fading out over `seconds`.
    pub fn stop_with_fade(&self, seconds: f32) {
        self.state.stop.set(seconds.max(0.0));
    }

    /// Whether the voice is still queued or playing.
    pub fn is_playing(&self) -> bool {
        !self.state.finished.load(Ordering::Acquire)
    }
}

struct Pending {
    source: Box<dyn Source>,
    state: Arc<VoiceState>,
    epoch: u64,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Vec<Pending>>,
    /// Mirrors `pending.len()` so the output thread can check for work without locking.
    queued: AtomicUsize,
    graveyard: Mutex<Vec<Box<dyn Source>>>,
    master: AtomicF32,
    /// Incremented by `stop_all`; voices started under an older epoch are stopped.
    epoch: AtomicU64,
    active: AtomicUsize,
    notify: Arc<Notify>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Default for AtomicF32 {
    fn default() -> Self {
        AtomicF32::zero()
    }
}

/// Game-facing haptics API: starts voices and sets the master level.
///
/// Cheap to clone and safe to use from any thread. Voices started while no controller is
/// connected wait in the queue and play once one is.
#[derive(Clone)]
pub struct Haptics {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Haptics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Haptics")
            .field("master_gain", &self.master_gain())
            .field("active_voices", &self.active_voices())
            .finish()
    }
}

impl Haptics {
    /// Creates a haptics front end and the mixer that renders it.
    ///
    /// [`Controller`](crate::Controller) does this for you; use it directly to drive your own
    /// transport or to render offline.
    pub fn new() -> (Haptics, Mixer) {
        Haptics::with_notify(Arc::default())
    }

    /// Like [`new`](Self::new), waking `notify` whenever a voice is queued.
    pub(crate) fn with_notify(notify: Arc<Notify>) -> (Haptics, Mixer) {
        let shared = Arc::new(Shared {
            master: AtomicF32::new(1.0),
            graveyard: Mutex::new(Vec::with_capacity(MAX_VOICES * 2)),
            notify,
            ..Shared::default()
        });
        let mixer = Mixer {
            shared: shared.clone(),
            voices: Vec::with_capacity(MAX_VOICES),
            incoming: Vec::with_capacity(16),
            scratch: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
        };
        (Haptics { shared }, mixer)
    }

    /// Starts playing `source` and returns its handle.
    pub fn play(&self, source: impl Source) -> Voice {
        self.play_boxed(Box::new(source))
    }

    /// Starts playing a boxed source.
    pub fn play_boxed(&self, source: Box<dyn Source>) -> Voice {
        self.collect_garbage();
        let state = Arc::new(VoiceState {
            gain: AtomicF32::new(1.0),
            pan: AtomicF32::new(0.0),
            params: std::array::from_fn(|_| AtomicF32::new(f32::NAN)),
            stop: AtomicF32::new(f32::NAN),
            finished: AtomicBool::new(false),
        });
        let voice = Voice { state: state.clone() };
        let dropped = {
            let mut pending = lock(&self.shared.pending);
            // A burst queued while nothing renders (e.g. while disconnected) is capped like
            // the mixer itself: the oldest queued voices give way.
            let dropped = if pending.len() >= MAX_VOICES { Some(pending.remove(0)) } else { None };
            let epoch = self.shared.epoch.load(Ordering::Acquire);
            pending.push(Pending { source, state, epoch });
            self.shared.queued.store(pending.len(), Ordering::Release);
            dropped
        };
        if let Some(p) = dropped {
            p.state.finished.store(true, Ordering::Release);
        }
        self.shared.notify.notify();
        voice
    }

    /// Stops every voice playing or queued now. Voices started afterwards are not affected.
    pub fn stop_all(&self) {
        let drained: Vec<Pending> = {
            let mut pending = lock(&self.shared.pending);
            self.shared.epoch.fetch_add(1, Ordering::AcqRel);
            self.shared.queued.store(0, Ordering::Release);
            pending.drain(..).collect()
        };
        for p in drained {
            p.state.finished.store(true, Ordering::Release);
        }
        self.shared.notify.notify();
    }

    /// Sets the master gain applied after mixing (linear). Use it for a player-facing
    /// "vibration intensity" setting.
    pub fn set_master_gain(&self, gain: f32) {
        self.shared.master.set(gain.max(0.0));
    }

    /// The master gain.
    pub fn master_gain(&self) -> f32 {
        self.shared.master.get()
    }

    /// Voices currently playing (as of the last mixed block) plus voices queued.
    pub fn active_voices(&self) -> usize {
        self.shared.active.load(Ordering::Relaxed) + self.shared.queued.load(Ordering::Acquire)
    }

    fn collect_garbage(&self) {
        if let Ok(mut g) = self.shared.graveyard.try_lock() {
            g.clear();
        }
    }
}

struct Active {
    source: Box<dyn Source>,
    state: Arc<VoiceState>,
    epoch: u64,
    gain: f32,
    pan: f32,
    /// Remaining fade gain and its per-frame step once stopping.
    fade: Option<(f32, f32)>,
}

/// Renders the voices of one [`Haptics`] front end. Owned by the output thread.
pub struct Mixer {
    shared: Arc<Shared>,
    voices: Vec<Active>,
    incoming: Vec<Pending>,
    scratch: Box<[Frame]>,
}

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mixer").field("voices", &self.voices.len()).finish()
    }
}

#[inline]
fn pan_gains(pan: f32) -> (f32, f32) {
    // Balance law: the centre drives both grips fully, panning fades the far side.
    ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0))
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    const T: f32 = 0.8;
    let a = x.abs();
    if a <= T { x } else { x.signum() * (T + (1.0 - T) * ((a - T) / (1.0 - T)).tanh()) }
}

impl Mixer {
    /// Whether there is anything to render: playing or queued voices.
    pub fn is_active(&self) -> bool {
        !self.voices.is_empty() || self.shared.queued.load(Ordering::Acquire) > 0
    }

    fn bury(&self, v: Active) {
        v.state.finished.store(true, Ordering::Release);
        // Sources are freed by the next `play` on a game thread, not here.
        match self.shared.graveyard.try_lock() {
            Ok(mut g) if g.len() < g.capacity() => g.push(v.source),
            _ => drop(v.source),
        }
    }

    fn retire(&mut self, index: usize) {
        // Keeps `voices` in start order, so `admit` steals the oldest.
        let v = self.voices.remove(index);
        self.bury(v);
    }

    fn admit(&mut self) {
        if let Ok(mut pending) = self.shared.pending.try_lock() {
            std::mem::swap(&mut *pending, &mut self.incoming);
            self.shared.queued.store(0, Ordering::Release);
        }
        let mut incoming = std::mem::take(&mut self.incoming);
        for p in incoming.drain(..) {
            if self.voices.len() == MAX_VOICES {
                let v = self.voices.remove(0);
                self.bury(v);
            }
            let gain = p.state.gain.get();
            let pan = p.state.pan.get();
            self.voices.push(Active {
                source: p.source,
                state: p.state,
                epoch: p.epoch,
                gain,
                pan,
                fade: None,
            });
        }
        self.incoming = incoming;
    }

    /// Mixes the next `out.len()` frames at `rate` Hz into `out` (overwriting it).
    ///
    /// Returns whether any voice is still playing afterwards.
    pub fn render(&mut self, out: &mut [Frame], rate: f32) -> bool {
        out.fill([0.0; 2]);
        self.admit();
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        for v in &mut self.voices {
            if v.epoch < epoch && v.state.stop.get().is_nan() {
                v.state.stop.set(0.01);
            }
        }
        let master = self.shared.master.get();
        let mut ctx = RenderContext::new(rate);
        let mut i = 0;
        while i < self.voices.len() {
            let v = &mut self.voices[i];
            let stop = v.state.stop.get();
            if !stop.is_nan() && v.fade.is_none() {
                let frames = (stop * rate).max(1.0);
                v.fade = Some((1.0, 1.0 / frames));
            }
            for (k, p) in v.state.params.iter().enumerate() {
                let x = p.get();
                ctx.param_set[k] = !x.is_nan();
                ctx.params[k] = if x.is_nan() { 0.0 } else { x };
            }
            let target_gain = v.state.gain.get();
            let target_pan = v.state.pan.get();
            let mut finished = false;
            let mut done = 0;
            while done < out.len() {
                let n = (out.len() - done).min(self.scratch.len());
                let buf = &mut self.scratch[..n];
                if let Status::Finished(_) = v.source.render(buf, &ctx) {
                    finished = true;
                }
                // Ramp gain and pan linearly across the chunk to avoid zipper noise.
                let step = 1.0 / n as f32;
                let (g0, p0) = (v.gain, v.pan);
                for (j, (o, s)) in out[done..done + n].iter_mut().zip(buf.iter()).enumerate() {
                    let t = (j + 1) as f32 * step;
                    let g = g0 + (target_gain - g0) * t;
                    let (pl, pr) = pan_gains(p0 + (target_pan - p0) * t);
                    let mut f = g;
                    if let Some((level, dec)) = &mut v.fade {
                        f *= *level;
                        *level = (*level - *dec).max(0.0);
                    }
                    // Keep the other voices if this source or its gain makes a channel overflow.
                    for (channel, pan) in [pl, pr].into_iter().enumerate() {
                        let sum = o[channel] + s[channel] * f * pan;
                        if sum.is_finite() {
                            o[channel] = sum;
                        }
                    }
                }
                v.gain = target_gain;
                v.pan = target_pan;
                done += n;
                if finished || v.fade.is_some_and(|(l, _)| l <= 0.0) {
                    finished = true;
                    break;
                }
            }
            if finished {
                self.retire(i);
            } else {
                i += 1;
            }
        }
        for o in out.iter_mut() {
            o[0] = soft_clip(o[0] * master);
            o[1] = soft_clip(o[1] * master);
        }
        self.shared.active.store(self.voices.len(), Ordering::Relaxed);
        !self.voices.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::{SourceExt, rms, synth};

    fn render(m: &mut Mixer, frames: usize) -> Vec<Frame> {
        let mut out = vec![[0.0; 2]; frames];
        m.render(&mut out, 3000.0);
        out
    }

    #[test]
    fn plays_and_finishes() {
        let (h, mut m) = Haptics::new();
        let v = h.play(synth::constant(0.5).duration(0.01));
        assert!(v.is_playing());
        let out = render(&mut m, 64);
        assert!((out[0][0] - 0.5).abs() < 1e-6);
        assert_eq!(out[40], [0.0, 0.0]);
        assert!(!v.is_playing());
        assert_eq!(h.active_voices(), 0);
        assert!(!m.is_active());
    }

    #[test]
    fn pans_and_mixes() {
        let (h, mut m) = Haptics::new();
        let a = h.play(synth::constant(0.3));
        a.set_pan(1.0);
        h.play(synth::constant(0.2));
        let out = render(&mut m, 32);
        // Pan is applied from the voice's first block.
        assert!((out[31][0] - 0.2).abs() < 1e-5, "{:?}", out[31]);
        assert!((out[31][1] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn non_finite_voice_samples_leave_other_voices_intact() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.25));
        h.play(crate::haptics::from_fn(|_, _| Some([f32::NAN, f32::INFINITY])));
        h.play(synth::constant(f32::MAX)).set_gain(2.0);
        h.play(synth::constant(0.125));
        assert_eq!(render(&mut m, 4), [[0.375; 2]; 4]);
    }

    #[test]
    fn gain_ramps_and_stop_fades() {
        let (h, mut m) = Haptics::new();
        let v = h.play(synth::constant(0.5));
        render(&mut m, 32);
        v.set_gain(0.0);
        let out = render(&mut m, 32);
        assert!(out[0][0] > 0.4 && out[31][0].abs() < 1e-6);
        v.set_gain(1.0);
        v.stop_with_fade(0.01);
        let out = render(&mut m, 64);
        assert!(out[0][0] > 0.0);
        assert_eq!(out[63], [0.0, 0.0]);
        assert!(!v.is_playing());
    }

    #[test]
    fn master_gain_and_limiter() {
        let (h, mut m) = Haptics::new();
        for _ in 0..10 {
            h.play(synth::constant(0.5));
        }
        let out = render(&mut m, 8);
        assert!(out[7][0] <= 1.0 && out[7][0] > 0.95);
        h.set_master_gain(0.0);
        let out = render(&mut m, 8);
        assert!(rms(&out)[0] < 1e-6);
    }

    #[test]
    fn voice_cap_steals_oldest() {
        let (h, mut m) = Haptics::new();
        let first = h.play(synth::constant(0.0));
        for _ in 0..MAX_VOICES {
            h.play(synth::constant(0.0));
        }
        render(&mut m, 4);
        assert!(!first.is_playing());
        assert_eq!(h.active_voices(), MAX_VOICES);
        h.stop_all();
        render(&mut m, 64);
        assert_eq!(h.active_voices(), 0);
    }

    #[test]
    fn voice_cap_steals_oldest_after_a_voice_finishes() {
        let (h, mut m) = Haptics::new();
        let short = h.play(synth::constant(0.0).duration(0.001));
        let long: Vec<Voice> = (1..MAX_VOICES).map(|_| h.play(synth::constant(0.0))).collect();
        render(&mut m, 8);
        assert!(!short.is_playing());
        // The first new voice takes the free slot; the second steals the oldest voice.
        let new = [h.play(synth::constant(0.0)), h.play(synth::constant(0.0))];
        render(&mut m, 8);
        assert!(!long[0].is_playing());
        assert!(long[1..].iter().all(Voice::is_playing));
        assert!(new.iter().all(Voice::is_playing));
    }

    #[test]
    fn stop_all_spares_later_voices() {
        let (h, mut m) = Haptics::new();
        let old = h.play(synth::constant(0.5));
        h.stop_all();
        assert!(!old.is_playing());
        // The mixer was idle when stop_all ran; a voice started afterwards must still play.
        let new = h.play(synth::constant(0.5));
        let out = render(&mut m, 64);
        assert!(new.is_playing());
        assert!((out[63][0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn params_reach_the_source() {
        let (h, mut m) = Haptics::new();
        let v =
            h.play(crate::haptics::from_fn(|_, ctx| Some([ctx.params[2], ctx.param_or(1, 0.75)])));
        // Unset parameters read zero directly, and the default through `param_or`.
        assert_eq!(render(&mut m, 4)[3], [0.0, 0.75]);
        v.set_param(2, 0.25);
        v.set_param(1, 0.0);
        assert_eq!(render(&mut m, 4)[3], [0.25, 0.0]);
        // Non-finite values and bad indices are ignored.
        v.set_param(1, f32::NAN);
        v.set_param(2, f32::INFINITY);
        v.set_param(4, 1.0);
        assert_eq!(render(&mut m, 4)[3], [0.25, 0.0]);
    }
}
