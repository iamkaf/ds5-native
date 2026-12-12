//! Voice management and mixing.
//!
//! Game threads talk to the mixer through [`Haptics`]: starting a voice pushes it onto a short
//! queue. Scalar controls use atomics and ducking settings travel together in one snapshot.
//! The output thread owns the [`Mixer`]. It only ever *tries* to take locks, so a game
//! thread can never stall it. It hands finished sources back to game threads to free.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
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

#[derive(Clone, Copy, Debug, Default)]
struct Ducking {
    amount: f32,
    attack: f32,
    release: f32,
}

impl Ducking {
    fn new(amount: f32, attack: f32, release: f32) -> Option<Self> {
        (amount.is_finite() && attack.is_finite() && release.is_finite()).then(|| Self {
            amount: amount.clamp(0.0, 1.0),
            attack: attack.max(0.0),
            release: release.max(0.0),
        })
    }
}

#[derive(Debug)]
struct VoiceState {
    gain: AtomicF32,
    pan: AtomicF32,
    priority: AtomicI32,
    ducking: Mutex<Ducking>,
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

    /// Sets the ducking priority (default 0). Higher priorities can duck lower ones.
    /// This does not change which voice is stolen when the mixer is full.
    pub fn set_priority(&self, priority: i32) {
        self.state.priority.store(priority, Ordering::Relaxed);
    }

    /// While this voice produces a signal, turn down lower-priority voices by `amount`
    /// (0 disables ducking, the default; 1 silences them). Attack and release are
    /// linear ramp times in seconds. Zero is immediate. Non-finite settings are ignored.
    /// Overlapping kicks use the largest reduction, without stacking.
    pub fn set_ducking(&self, amount: f32, attack: f32, release: f32) {
        if let Some(settings) = Ducking::new(amount, attack, release) {
            *lock(&self.state.ducking) = settings;
        }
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
    initial_ducking: Ducking,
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
    priority: i32,
    ducking: Ducking,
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
            releases: Vec::with_capacity(MAX_VOICES),
            epoch: 0,
            scratch: vec![[0.0; 2]; BLOCK].into_boxed_slice(),
        };
        (Haptics { shared, priority: 0, ducking: Ducking::default() }, mixer)
    }

    /// Returns a handle to this mixer that sets priority and ducking before queuing
    /// each voice, including boxed sources. The original handle stays unchanged.
    /// See [`Voice::set_ducking`] for the ramp settings. Non-finite settings leave
    /// ducking off. Use an amount of zero to set priority alone.
    #[must_use]
    pub fn with_ducking(&self, priority: i32, amount: f32, attack: f32, release: f32) -> Self {
        Self {
            shared: self.shared.clone(),
            priority,
            ducking: Ducking::new(amount, attack, release).unwrap_or_default(),
        }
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
            priority: AtomicI32::new(self.priority),
            ducking: Mutex::new(self.ducking),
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
            pending.push(Pending { source, state, epoch, initial_ducking: self.ducking });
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
    // Seconds of activity left across brief gaps in the waveform.
    hold: f32,
    priority: i32,
    settings: Ducking,
    duck: Reduction,
}

#[derive(Clone, Copy, Default)]
struct Reduction {
    // A single frame of a long USB ramp can be smaller than one f32 step.
    level: f64,
    release_per_second: f64,
}

impl Reduction {
    fn release(&mut self, dt: f64) {
        self.level = (self.level - self.release_per_second * dt).max(0.0);
    }

    fn release_into(&mut self, next: &mut [f32], rate: f32) {
        let dt = 1.0 / f64::from(rate);
        for reduction in next {
            self.release(dt);
            if self.level == 0.0 {
                break;
            }
            *reduction = reduction.max(self.level as f32);
        }
    }
}

#[inline]
fn mix_frame(o: &mut Frame, s: Frame, gain: f32, pl: f32, pr: f32) -> bool {
    let mut audible = false;
    for (channel, pan) in [pl, pr].into_iter().enumerate() {
        let sample = s[channel] * gain * pan;
        let sum = o[channel] + sample;
        if sum.is_finite() {
            o[channel] = sum;
            audible |= sample.abs() > super::SILENCE;
        }
    }
    audible
}

impl Active {
    /// Mix one block, following only higher priorities and contributing to the next group.
    fn mix(
        &mut self,
        out: &mut [Frame],
        buf: &mut [Frame],
        rate: f32,
        higher: &[f32],
        next: &mut [f32],
    ) -> bool {
        let mut ctx = RenderContext::new(rate);
        for (k, p) in self.state.params.iter().enumerate() {
            let x = p.get();
            ctx.param_set[k] = !x.is_nan();
            ctx.params[k] = if x.is_nan() { 0.0 } else { x };
        }
        let target_gain = self.state.gain.get();
        let target_pan = self.state.pan.get();
        // If an update is in progress, keep the previous complete snapshot for this block.
        if let Ok(settings) = self.state.ducking.try_lock() {
            self.settings = *settings;
        }
        let status = self.source.render(buf, &ctx);

        // Steady voices can still be ducked, but neither request nor release a
        // reduction. Keep the sample * gain * pan order even for constant gains.
        if self.settings.amount == 0.0
            && self.duck.level == 0.0
            && self.fade.is_none()
            && self.gain == target_gain
            && self.pan == target_pan
        {
            self.hold = 0.0;
            let (pl, pr) = pan_gains(self.pan);
            for ((o, &s), &reduction) in out.iter_mut().zip(buf.iter()).zip(higher) {
                mix_frame(o, s, self.gain * (1.0 - reduction), pl, pr);
            }
            return matches!(status, Status::Finished(_));
        }

        let dt = 1.0 / f64::from(rate);
        let amount = f64::from(self.settings.amount);
        let attack_step = amount * dt / f64::from(self.settings.attack).max(dt);
        let release = self.settings.release;
        let release_per_second =
            if release > 0.0 { amount / f64::from(release) } else { f64::INFINITY };
        let end = match status {
            Status::Playing => buf.len(),
            Status::Finished(n) => n,
        };
        // Ramp gain and pan linearly across the chunk to avoid zipper noise.
        let step = 1.0 / out.len() as f32;
        for (j, (o, s)) in out.iter_mut().zip(buf.iter()).enumerate() {
            let t = (j + 1) as f32 * step;
            let mut gain = self.gain + (target_gain - self.gain) * t;
            let (pl, pr) = pan_gains(self.pan + (target_pan - self.pan) * t);
            if let Some((level, dec)) = &mut self.fade {
                gain *= *level;
                *level = (*level - *dec).max(0.0);
            }
            gain *= 1.0 - higher[j];
            let audible = mix_frame(o, *s, gain, pl, pr);
            // Bridge zero crossings for 1 ms, but never extend a source or a mute.
            if j >= end || gain <= 0.0 || amount == 0.0 {
                self.hold = 0.0;
            } else if audible {
                self.hold = 0.001;
            } else {
                self.hold = (self.hold - ctx.dt()).max(0.0);
            }
            let target = if self.hold > 0.0 { amount } else { 0.0 };
            if target >= self.duck.level {
                self.duck.level = (self.duck.level + attack_step).min(target);
                self.duck.release_per_second = release_per_second;
            } else {
                self.duck.release(dt);
                self.duck.level = self.duck.level.max(target);
            }
            next[j] = next[j].max(self.duck.level as f32);
        }
        self.gain = target_gain;
        self.pan = target_pan;
        matches!(status, Status::Finished(_)) || self.fade.is_some_and(|(l, _)| l <= 0.0)
    }
}

/// Renders the voices of one [`Haptics`] front end. Owned by the output thread.
pub struct Mixer {
    shared: Arc<Shared>,
    voices: Vec<Active>,
    incoming: Vec<Pending>,
    scratch: Box<[Frame]>,
    // Retiring a kick frees its voice slot immediately. Its release still participates
    // at the same priority until it reaches zero.
    releases: Vec<(i32, Reduction)>,
    epoch: u64,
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
fn limit(frame: Frame, master: f32) -> Frame {
    // Limit the louder grip and preserve the pan, including during overload.
    const T: f32 = 0.8;
    let peak = frame[0].abs().max(frame[1].abs());
    let level = peak * master;
    if level <= T {
        return frame.map(|x| x * master);
    }
    let limited = T + (1.0 - T) * ((level - T) / (1.0 - T)).tanh();
    frame.map(|x| x / peak * limited)
}

impl Mixer {
    /// Whether there is anything to render: playing or queued voices.
    pub fn is_active(&self) -> bool {
        !self.voices.is_empty() || self.shared.queued.load(Ordering::Acquire) > 0
    }

    fn bury(&self, state: &VoiceState, source: Box<dyn Source>) {
        state.finished.store(true, Ordering::Release);
        // Sources are freed by the next `play` on a game thread, not here.
        match self.shared.graveyard.try_lock() {
            Ok(mut g) if g.len() < g.capacity() => g.push(source),
            _ => drop(source),
        }
    }

    fn retire(&mut self, index: usize) {
        // Keeps `voices` in start order, so `admit` steals the oldest.
        let v = self.voices.remove(index);
        if v.epoch == self.epoch && v.duck.level > 0.0 && v.duck.release_per_second.is_finite() {
            // Bound release storage just like voice storage, replacing the oldest first.
            if self.releases.len() == MAX_VOICES {
                self.releases.remove(0);
            }
            self.releases.push((v.priority, v.duck));
        }
        self.bury(&v.state, v.source);
    }

    fn admit(&mut self) {
        if let Ok(mut pending) = self.shared.pending.try_lock() {
            std::mem::swap(&mut *pending, &mut self.incoming);
            self.shared.queued.store(0, Ordering::Release);
        }
        let mut incoming = std::mem::take(&mut self.incoming);
        for p in incoming.drain(..) {
            if p.state.stop.get() == 0.0 {
                self.bury(&p.state, p.source);
                continue;
            }
            if self.voices.len() == MAX_VOICES {
                self.retire(0);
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
                hold: 0.0,
                priority: 0,
                settings: p.initial_ducking,
                duck: Reduction::default(),
            });
        }
        self.incoming = incoming;
    }

    /// Mixes the next `out.len()` frames at `rate` Hz into `out` (overwriting it).
    ///
    /// Returns whether any voice is still playing afterwards.
    pub fn render(&mut self, out: &mut [Frame], rate: f32) -> bool {
        out.fill([0.0; 2]);
        for i in (0..self.voices.len()).rev() {
            if self.voices[i].state.stop.get() == 0.0 {
                self.retire(i);
            }
        }
        self.admit();
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        if epoch != self.epoch {
            self.releases.clear();
            self.epoch = epoch;
        }
        // Sort indices, not the voices: admission must still steal in start order.
        #[derive(Clone, Copy)]
        enum Track {
            Voice(usize),
            Release(usize),
        }
        let mut order = [(0, Track::Voice(0)); 2 * MAX_VOICES];
        let order = &mut order[..self.voices.len() + self.releases.len()];
        for (i, v) in self.voices.iter_mut().enumerate() {
            let mut stop = v.state.stop.get();
            v.priority = v.state.priority.load(Ordering::Relaxed);
            if v.epoch != epoch {
                // Let old voices fade, but below every priority they can no longer duck.
                v.priority = i32::MIN;
                if stop.is_nan() {
                    stop = 0.01;
                }
            }
            order[i] = (v.priority, Track::Voice(i));
            if !stop.is_nan() && v.fade.is_none() {
                let frames = (stop * rate).max(1.0);
                v.fade = Some((1.0, 1.0 / frames));
            }
        }
        for (i, &(priority, _)) in self.releases.iter().enumerate() {
            order[self.voices.len() + i] = (priority, Track::Release(i));
        }
        // Stable insertion keeps peers in summation order. The list has at
        // most 128 entries, usually all at the same priority. Move each
        // out-of-order entry with one copy, no scratch space or allocation.
        for i in 1..order.len() {
            let entry = order[i];
            if entry.0 > order[i - 1].0 {
                let pos = order[..i].partition_point(|t| t.0 >= entry.0);
                order.copy_within(pos..i, pos + 1);
                order[pos] = entry;
            }
        }
        let master = self.shared.master.get();
        let mut finished = [false; MAX_VOICES];
        for block in out.chunks_mut(BLOCK) {
            let buf = &mut self.scratch[..block.len()];
            let mut next = [0.0; BLOCK];
            // Publish a priority's requests only once all its peers have rendered.
            for group in order.chunk_by(|a, b| a.0 == b.0) {
                let higher = next;
                for &(_, track) in group {
                    let next = &mut next[..block.len()];
                    match track {
                        Track::Voice(i) if !finished[i] => {
                            finished[i] = self.voices[i].mix(block, buf, rate, &higher, next);
                        }
                        Track::Voice(i) => self.voices[i].duck.release_into(next, rate),
                        Track::Release(i) => self.releases[i].1.release_into(next, rate),
                    }
                }
            }
        }
        self.releases.retain(|(_, duck)| duck.level > 0.0);
        for i in (0..self.voices.len()).rev() {
            if finished[i] {
                self.retire(i);
            }
        }
        if self.voices.is_empty() {
            self.releases.clear();
        }
        for o in out.iter_mut() {
            *o = limit(*o, master);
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
    fn one_frame_kick_is_configured_before_the_renderer_can_take_it() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.5).pan(-1.0));
        let kicks = h.with_ducking(1, 0.5, 0.0, 0.0);
        let kick = kicks.play(crate::haptics::from_fn(|t, _| (t == 0.0).then_some([0.0, 0.25])));
        // A setter can be writing by the time the renderer first sees the voice.
        let _updating = lock(&kick.state.ducking);
        let out = std::thread::scope(|scope| scope.spawn(|| render(&mut m, 2)).join().unwrap());
        assert_eq!(out, [[0.25, 0.25], [0.5, 0.0]]);
        assert!(!kick.is_playing());
    }

    #[test]
    fn concurrent_ducking_updates_cannot_invent_an_instant_attack() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.5).pan(-1.0));
        let kick = h.play(synth::constant(0.25).pan(1.0));
        kick.set_priority(1);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    kick.set_ducking(1.0, 1.0, 0.0);
                    kick.set_ducking(0.0, 0.0, 0.0);
                }
            });
            let mut out = [[0.0; 2]];
            // Less than a second in total, even if every frame sees the attack.
            let valid = (0..20000).all(|_| {
                m.render(&mut out, 48000.0);
                out[0][0] > 0.28
            });
            done.store(true, Ordering::Relaxed);
            assert!(valid, "{out:?}");
        });
    }

    #[test]
    fn immediate_stop_never_renders_or_ducks() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.5).pan(-1.0));
        let kick = h.play(synth::constant(0.25).pan(1.0));
        kick.set_priority(1);
        kick.set_ducking(1.0, 0.0, 0.15);
        kick.stop_with_fade(0.0);
        assert_eq!(render(&mut m, 2), [[0.5, 0.0]; 2]);
        assert!(!kick.is_playing());
    }

    #[test]
    fn stop_all_cancels_ducking_from_playing_and_retired_kicks() {
        for retire in [false, true] {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.125).pan(1.0));
            let kick = h.play(crate::haptics::from_fn(move |t, _| {
                (!retire || t == 0.0).then_some([0.0, 0.25])
            }));
            kick.set_priority(1);
            kick.set_ducking(1.0, 0.0, 0.15);
            render(&mut m, 2);
            assert_eq!(kick.is_playing(), !retire);
            h.stop_all();
            h.play(synth::constant(0.5).pan(-1.0));
            for _ in 0..4 {
                assert!(render(&mut m, 128).iter().all(|f| f[0] == 0.5));
            }
        }
    }

    #[test]
    fn release_time_survives_rate_changes_and_long_ramps() {
        for (start, rate, seconds) in
            [(3000, 48000, 0.15), (48000, 48000, 900.0), (48000, 3000, 0.15)]
        {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.5).pan(-1.0));
            let kick = h.play(crate::haptics::from_fn(|t, _| (t == 0.0).then_some([0.0, 0.25])));
            kick.set_priority(1);
            kick.set_ducking(1.0, 0.0, seconds);
            m.render(&mut [[0.0; 2]; 2], start as f32);
            assert!(!kick.is_playing());
            let mut out = vec![[0.0; 2]; rate / 5];
            m.render(&mut out, rate as f32);
            for ms in [75, 150, 200] {
                let expected = 0.5 * ((1.0 / start as f32 + ms as f32 / 1000.0) / seconds).min(1.0);
                let actual = out[rate * ms / 1000 - 1][0];
                assert!(
                    (actual - expected).abs() < 1e-6,
                    "{start} -> {rate}, {seconds}s: {actual} vs {expected}"
                );
            }
        }
    }

    #[test]
    fn overlapping_kicks_use_the_largest_current_reduction() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.5).pan(-1.0));
        for (amount, attack) in [(0.6, 0.0), (1.0, 0.1)] {
            let kick = h.play(synth::constant(0.125).pan(1.0));
            kick.set_priority(1);
            kick.set_ducking(amount, attack, 0.0);
        }
        let out = render(&mut m, 300);
        assert!((out[29][0] - 0.2).abs() < 1e-5, "{:?}", out[29]);
        assert!((out[239][0] - 0.1).abs() < 1e-5);
    }

    #[test]
    fn overlapping_releases_survive_retirement_in_either_order() {
        for times in [[0.01, 0.2], [0.2, 0.01]] {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.5).pan(-1.0));
            for release in times {
                let kick =
                    h.play(crate::haptics::from_fn(|t, _| (t < 0.01).then_some([0.0, 0.125])));
                kick.set_priority(1);
                kick.set_ducking(1.0, 0.0, release);
            }
            render(&mut m, 60);
            assert_eq!(h.active_voices(), 1);
            let out = render(&mut m, 600);
            assert!((out[269][0] - 0.25).abs() < 1e-5, "{times:?}: {:?}", out[269]);
            assert_eq!(out[599][0], 0.5);
        }
    }

    #[test]
    fn ducking_bridges_zero_crossings_but_stops_at_the_source_end() {
        for rate in [3000, 48000] {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.5).pan(-1.0));
            let kick = h.play(synth::sine(187.5).pan(1.0).duration(0.04));
            kick.set_priority(1);
            kick.set_ducking(1.0, 0.01, 0.0);
            let mut out = vec![[0.0; 2]; rate / 20];
            for block in out.chunks_mut(8) {
                m.render(block, rate as f32);
            }
            let end = rate / 25;
            assert!(out[rate / 50..end].iter().all(|f| f[0] < 1e-5));
            assert_eq!(out[end][0], 0.5);
        }
    }

    #[test]
    fn silent_oscillators_and_roundoff_do_not_duck() {
        for rate in [3000, 48000] {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.5).pan(-1.0));
            let osc = h.play(crate::haptics::effects::oscillator(synth::Wave::Square, 100.0));
            osc.set_pan(1.0);
            osc.set_priority(1);
            osc.set_ducking(1.0, 0.0, 0.01);
            let mut out = vec![[0.0; 2]; rate];
            m.render(&mut out, rate as f32);
            assert_eq!(out[rate - 1][0], 0.0);
            osc.set_param(1, 0.0);
            m.render(&mut out, rate as f32);
            assert_eq!(out[rate - 1], [0.5, 0.0]);
            let quiet = h.play(synth::constant(1e-12).pan(1.0));
            quiet.set_priority(1);
            quiet.set_ducking(1.0, 0.0, 0.0);
            m.render(&mut out, rate as f32);
            assert_eq!(out[rate - 1][0], 0.5);
        }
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
    fn steady_voice_matches_the_ramped_path_under_ducking() {
        let mix = |amount| {
            let (h, mut m) = Haptics::new();
            h.with_ducking(1, 0.73, 0.007, 0.03).play(synth::ping(60.0, 0.09));
            // No lower priorities: requesting a reduction forces the full path
            // without changing this voice or anything else in the mix.
            let v = h.with_ducking(0, amount, 0.0, 0.0).play(synth::sine(71.0));
            v.set_gain(0.61);
            v.set_pan(-0.37);
            render(&mut m, 513).into_iter().map(|f| f.map(f32::to_bits)).collect::<Vec<_>>()
        };
        assert_eq!(mix(0.0), mix(0.5));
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
    fn ducking_follows_the_signal_across_blocks_and_recovers_after_retirement() {
        for rate in [3000, 48000] {
            let (h, mut m) = Haptics::new();
            h.play(synth::constant(0.5).pan(-1.0));
            let kick = h.play(crate::haptics::from_fn(|t, _| {
                (t < 0.04).then_some([0.0, if t < 0.01 { 0.0 } else { 0.25 }])
            }));
            kick.set_priority(1);
            kick.set_ducking(0.6, 0.01, 0.02);
            let mut out = vec![[0.0; 2]; rate / 10];
            for block in out.chunks_mut(97) {
                m.render(block, rate as f32);
            }
            let sample = |ms: usize| out[ms * rate / 1000 - 1][0];
            assert_eq!(sample(10), 0.5);
            assert!((sample(15) - 0.35).abs() < 1e-4);
            assert!((sample(30) - 0.2).abs() < 1e-4);
            assert_eq!(out[rate * 3 / 100][1], 0.25);
            assert!((sample(50) - 0.35).abs() < 1e-4);
            assert_eq!(sample(70), 0.5);
            assert!(!kick.is_playing());
            assert_eq!(h.active_voices(), 1);
        }
    }

    #[test]
    fn strongest_kick_wins_and_spares_peers_and_higher_priorities() {
        let (h, mut m) = Haptics::new();
        let kick = h.play(synth::constant(0.125).pan(1.0));
        kick.set_priority(1);
        h.play(synth::constant(0.5).pan(-1.0));
        let peer = h.play(synth::constant(0.125).pan(1.0));
        peer.set_priority(1);
        h.play(synth::constant(0.125).pan(1.0)).set_priority(2);
        // Priorities alone leave the mix unchanged.
        assert_eq!(render(&mut m, 1), [[0.5, 0.375]]);
        kick.set_ducking(0.5, 0.0, 0.0);
        peer.set_ducking(0.75, 0.0, 0.0);
        assert_eq!(render(&mut m, 1), [[0.125, 0.375]]);
        peer.set_ducking(0.0, 0.0, 0.0);
        assert_eq!(render(&mut m, 1), [[0.25, 0.375]]);
        kick.set_ducking(2.0, -1.0, 0.0);
        kick.set_ducking(0.0, f32::NAN, 1.0);
        assert_eq!(render(&mut m, 1), [[0.0, 0.375]]);
        kick.set_gain(0.0);
        assert_eq!(render(&mut m, 1), [[0.5, 0.25]]);
    }

    #[test]
    fn limiting_preserves_the_grip_balance() {
        let (h, mut m) = Haptics::new();
        h.play(synth::constant(0.6).pan(-0.35));
        h.set_master_gain(2.0);
        let [near, far] = render(&mut m, 1)[0];
        assert!(near > 0.8 && near <= 1.0);
        assert!((far - near * 0.65).abs() < 1e-6, "{near}, {far}");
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
