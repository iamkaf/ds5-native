//! High-definition haptics: author, play, mix and steer waveforms for the two grip actuators.
//!
//! The DualSense grips hold voice-coil actuators driven by an audio signal, one per side.
//! This module generates that signal.
//!
//! - A [`Source`] produces stereo frames (`[left, right]`, `-1.0..=1.0`) at whatever sample
//!   rate the transport needs: 3 kHz over Bluetooth, 48 kHz over USB.
//! - [`Haptics::play`] starts a source as a voice and returns a [`Voice`] handle. Gain, pan
//!   and four free parameters can be changed while it plays, without locks or allocation.
//! - The [`Mixer`] sums every voice, applies the master gain and a soft limiter, and runs on the
//!   controller's output thread.
//!
//! Sources are built from the primitives in [`synth`], combined with [`SourceExt`], loaded from
//! PCM with [`Clip`], or taken ready-made from [`effects`].
//!
//! ```
//! use ds5_native::haptics::{synth, Envelope, SourceExt};
//!
//! // A heavy landing: a 55 Hz thump with a short noise transient, panned slightly left.
//! let thump = synth::sine(55.0)
//!     .envelope(Envelope::percussive(0.002, 0.18))
//!     .mix(synth::noise().lowpass(400.0).envelope(Envelope::percussive(0.0, 0.03)).gain(0.5))
//!     .pan(-0.3);
//! # let _ = thump;
//! ```

#[cfg(test)]
mod bench;
mod clip;
mod combinators;
pub mod effects;
mod envelope;
mod mixer;
pub mod spatial;
pub mod synth;

pub use clip::{Clip, ClipError, ClipPlayer};
pub use combinators::{Layer, SourceExt};
pub use envelope::Envelope;
pub use mixer::{Haptics, Mixer, Voice};

/// One stereo frame: `[left, right]`, nominally `-1.0..=1.0`.
pub type Frame = [f32; 2];

// Below -100 dBFS, treat residual smoothing and rounding noise as silence.
const SILENCE: f32 = 1e-5;

/// Per-block information a source renders with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderContext {
    /// Output sample rate in Hz.
    pub rate: f32,
    /// Free parameters set through [`Voice::set_param`]. Effects document what they read.
    /// A parameter the game has not set reads `0.0`.
    pub params: [f32; 4],
    /// Which of `params` the game has set. See [`param_or`](Self::param_or).
    pub param_set: [bool; 4],
}

impl RenderContext {
    /// A context with no parameter set.
    pub const fn new(rate: f32) -> RenderContext {
        RenderContext { rate, params: [0.0; 4], param_set: [false; 4] }
    }

    /// Parameter `index` if the game has set it, otherwise `default`.
    ///
    /// Effects use it so that a value given when they were made applies until the game steers
    /// it, and every value the game sends, `0.0` included, means what it says.
    pub fn param_or(&self, index: usize, default: f32) -> f32 {
        match self.param_set.get(index) {
            Some(true) => self.params[index],
            _ => default,
        }
    }

    /// Seconds per frame.
    pub fn dt(&self) -> f32 {
        1.0 / self.rate
    }
}

/// Whether a source has more to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// More frames follow.
    Playing,
    /// The source has finished after writing this many frames of the block. The source must
    /// zero the frames after them.
    Finished(usize),
}

/// Something that produces haptic frames.
///
/// `render` overwrites `out` completely. It runs on the controller's output thread, so it
/// should not block, lock or allocate.
pub trait Source: Send + 'static {
    /// Fills `out` with the next frames.
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status;
}

impl<S: Source + ?Sized> Source for Box<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        (**self).render(out, ctx)
    }
}

/// A source made from a closure called once per frame with the elapsed time in seconds.
///
/// Return `None` to finish.
pub fn from_fn<F>(f: F) -> FromFn<F>
where
    F: FnMut(f32, &RenderContext) -> Option<Frame> + Send + 'static,
{
    FromFn { f, t: 0.0 }
}

/// See [`from_fn`].
#[derive(Debug)]
pub struct FromFn<F> {
    f: F,
    t: f64,
}

impl<F> Source for FromFn<F>
where
    F: FnMut(f32, &RenderContext) -> Option<Frame> + Send + 'static,
{
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let dt = 1.0 / ctx.rate as f64;
        for (i, frame) in out.iter_mut().enumerate() {
            match (self.f)(self.t as f32, ctx) {
                Some(v) => *frame = v,
                None => {
                    out[i..].fill([0.0; 2]);
                    return Status::Finished(i);
                }
            }
            self.t += dt;
        }
        Status::Playing
    }
}

/// Renders a source offline into a buffer, e.g. for tests, previews or baking assets.
///
/// Stops at `max_seconds` for sources that never finish.
pub fn render_offline<S: Source>(mut source: S, rate: u32, max_seconds: f32) -> Vec<Frame> {
    let ctx = RenderContext::new(rate as f32);
    let total = (max_seconds * rate as f32) as usize;
    let mut out = Vec::with_capacity(total);
    let mut block = [[0.0f32; 2]; 256];
    while out.len() < total {
        let n = block.len().min(total - out.len());
        match source.render(&mut block[..n], &ctx) {
            Status::Playing => out.extend_from_slice(&block[..n]),
            Status::Finished(k) => {
                out.extend_from_slice(&block[..k]);
                break;
            }
        }
    }
    out
}

thread_local! {
    // The next seed's counter, while Rng::seed_entropy holds this thread to a sequence.
    static ENTROPY_SEED: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

// Silence white noise, so the transport test can subtract it from an otherwise matched render.
#[cfg(test)]
thread_local! {
    static MUTE_WHITE_NOISE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Small, fast pseudo-random generator (xorshift32) for noise and stochastic effects.
#[derive(Clone, Debug)]
pub struct Rng(u32);

impl Rng {
    /// Seeds the generator; a zero seed is replaced with a fixed non-zero value.
    pub const fn new(seed: u32) -> Rng {
        Rng(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    /// Seeds from the clock and a counter, for effects that should differ each time.
    ///
    /// After [`seed_entropy`](Self::seed_entropy), seeds come from a repeatable sequence instead.
    pub fn from_entropy() -> Rng {
        if let Some(counter) = ENTROPY_SEED.get() {
            // Hash a Weyl sequence (lowbias32): generators seeded from consecutive xorshift
            // outputs would play the same stream one step apart.
            let counter = counter.wrapping_add(0x9E37_79B9);
            ENTROPY_SEED.set(Some(counter));
            let mut x = counter;
            x ^= x >> 16;
            x = x.wrapping_mul(0x7FEB_352D);
            x ^= x >> 15;
            x = x.wrapping_mul(0x846C_A68B);
            return Rng::new(x ^ (x >> 16));
        }
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0x1234_5678);
        // There is no clock on wasm32-unknown-unknown; the counter alone still varies.
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        let t = 0;
        Rng::new(t ^ COUNTER.fetch_add(0x6D2B_79F5, Ordering::Relaxed))
    }

    /// Makes [`from_entropy`](Self::from_entropy) repeatable on this thread, for tests that
    /// compare renders against fixed numbers. `None` goes back to the clock.
    ///
    /// Effects such as [`effects::footstep`], [`effects::grains`], [`effects::engine`] and
    /// [`synth::noise`] take their randomness when they are built, so seed the thread that
    /// builds them. Each call starts the sequence again: the same effects built after the same
    /// seed render the same frames. The generators within one sequence are independent.
    ///
    /// ```
    /// use ds5_native::haptics::{effects, render_offline, Rng};
    /// use ds5_native::haptics::effects::{Foot, Surface};
    ///
    /// let step = || render_offline(effects::footstep(Surface::Gravel, Foot::Left, 1.0), 3000, 1.0);
    /// Rng::seed_entropy(Some(7));
    /// let first = step();
    /// Rng::seed_entropy(Some(7));
    /// assert_eq!(step(), first);
    /// Rng::seed_entropy(None);
    /// ```
    pub fn seed_entropy(seed: Option<u32>) {
        ENTROPY_SEED.set(seed);
    }

    /// Next raw value.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `0.0..1.0`.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in `-1.0..1.0`.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    /// Uniform in `lo..hi`.
    #[inline]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
}

#[cfg(test)]
pub(crate) fn rms(frames: &[Frame]) -> [f32; 2] {
    let n = frames.len().max(1) as f32;
    let (l, r) = frames.iter().fold((0.0, 0.0), |(l, r), f| (l + f[0] * f[0], r + f[1] * f[1]));
    [(l / n).sqrt(), (r / n).sqrt()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_fn_finishes() {
        let s = from_fn(|t, _| (t < 0.01).then_some([1.0, -1.0]));
        let out = render_offline(s, 1000, 1.0);
        assert_eq!(out.len(), 10);
        assert_eq!(out[9], [1.0, -1.0]);
    }

    #[test]
    fn rng_is_uniformish() {
        let mut r = Rng::new(1);
        let mean: f32 = (0..10_000).map(|_| r.unit()).sum::<f32>() / 10_000.0;
        assert!((mean - 0.5).abs() < 0.02);
        assert!((0..1000).all(|_| (-1.0..1.0).contains(&r.bipolar())));
    }

    #[test]
    fn seeded_entropy_repeats_a_footstep_and_keeps_its_generators_apart() {
        use effects::{Foot, Surface};
        let step =
            || render_offline(effects::footstep(Surface::Gravel, Foot::Left, 1.0), 3000, 1.0);
        Rng::seed_entropy(Some(7));
        let first = step();
        let second = step();
        Rng::seed_entropy(Some(7));
        assert_eq!(step(), first);
        assert_ne!(second, first, "a sequence goes on between effects");
        Rng::seed_entropy(Some(8));
        assert_ne!(step(), first);

        // Generators from one sequence must not replay each other's values a step later.
        Rng::seed_entropy(Some(1));
        let (mut a, mut b) = (Rng::from_entropy(), Rng::from_entropy());
        let a: Vec<u32> = (0..64).map(|_| a.next_u32()).collect();
        let b: Vec<u32> = (0..64).map(|_| b.next_u32()).collect();
        assert!(a.iter().all(|x| !b.contains(x)));

        Rng::seed_entropy(None);
        assert_ne!(step(), step(), "unseeded footsteps vary again");
    }
}
