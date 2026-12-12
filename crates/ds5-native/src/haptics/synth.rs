//! Signal primitives. All of them play forever until limited with
//! [`SourceExt::duration`](super::SourceExt::duration) or an envelope.
//!
//! The grip actuators respond best between roughly 30 Hz and 300 Hz, peaking near 60 Hz.
//! Higher frequencies feel like texture; lower ones are mostly felt as pressure.

use std::f32::consts::TAU;

use super::{Frame, RenderContext, Rng, Source, Status};

/// Number of frames in `seconds` at `rate`, rounded to the nearest frame.
pub(crate) fn frames_for(seconds: f32, rate: f32) -> u64 {
    if seconds.is_infinite() {
        u64::MAX
    } else {
        (seconds.max(0.0) as f64 * rate as f64).round() as u64
    }
}

// Most samples stay in the current cycle. Avoid a native truncf call
// on those frames. WASM already has a single instruction for truncation.
#[inline]
pub(super) fn wrap_phase(phase: f32) -> f32 {
    if cfg!(not(target_family = "wasm")) && phase > 0.0 && phase < 1.0 {
        phase
    } else {
        phase.fract()
    }
}

/// Oscillator wave shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    /// Smooth; the purest feel.
    Sine,
    /// Hard-edged; feels buzzy and mechanical.
    Square,
    /// Between sine and square.
    Triangle,
    /// Rising ramp; feels like a ratchet.
    Saw,
}

/// A periodic oscillator, mono on both grips.
#[derive(Clone, Debug)]
pub struct Oscillator {
    wave: Wave,
    freq: f32,
    amp: f32,
    phase: f32,
}

impl Oscillator {
    /// Value of the wave at `phase` in `0.0..1.0`.
    #[inline]
    pub fn shape(wave: Wave, phase: f32) -> f32 {
        match wave {
            Wave::Sine => (phase * TAU).sin(),
            Wave::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Wave::Saw => 2.0 * phase - 1.0,
        }
    }

    /// Sets the starting phase in `0.0..1.0`.
    pub fn phase(mut self, phase: f32) -> Self {
        self.phase = phase.rem_euclid(1.0);
        self
    }
}

impl Source for Oscillator {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let inc = self.freq / ctx.rate;
        for f in out.iter_mut() {
            let v = Self::shape(self.wave, self.phase) * self.amp;
            *f = [v, v];
            self.phase = wrap_phase(self.phase + inc);
        }
        Status::Playing
    }
}

/// Oscillator of any shape at `freq` Hz and full amplitude.
pub fn oscillator(wave: Wave, freq: f32) -> Oscillator {
    Oscillator { wave, freq, amp: 1.0, phase: 0.0 }
}

/// Sine wave at `freq` Hz.
pub fn sine(freq: f32) -> Oscillator {
    oscillator(Wave::Sine, freq)
}

/// Square wave at `freq` Hz.
pub fn square(freq: f32) -> Oscillator {
    oscillator(Wave::Square, freq)
}

/// Triangle wave at `freq` Hz.
pub fn triangle(freq: f32) -> Oscillator {
    oscillator(Wave::Triangle, freq)
}

/// Sawtooth wave at `freq` Hz.
pub fn saw(freq: f32) -> Oscillator {
    oscillator(Wave::Saw, freq)
}

/// A constant level on both grips. Mostly useful for tests and as a modulation base.
pub fn constant(level: f32) -> Constant {
    Constant(level)
}

/// See [`constant`].
#[derive(Clone, Copy, Debug)]
pub struct Constant(f32);

impl Source for Constant {
    fn render(&mut self, out: &mut [Frame], _ctx: &RenderContext) -> Status {
        out.fill([self.0, self.0]);
        Status::Playing
    }
}

/// Silence, e.g. as a gap in a sequence.
pub fn silence() -> Constant {
    Constant(0.0)
}

/// Noise colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseColor {
    /// Flat spectrum: grainy, sandy.
    White,
    /// Strongly weighted to low frequencies: rumbling, rolling.
    Brown,
}

/// Noise, independent on each grip by default.
#[derive(Clone, Debug)]
pub struct Noise {
    color: NoiseColor,
    rng: Rng,
    state: [f32; 2],
    phase: f32,
    mono: bool,
}

impl Noise {
    fn new(color: NoiseColor, rng: Rng) -> Self {
        Self { color, rng, state: [0.0; 2], phase: 1.0, mono: false }
    }

    /// Use one noise signal for both grips, so panning moves a single texture.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self.state[1] = self.state[0];
        self
    }

    fn draw(&mut self) -> Frame {
        let left = self.rng.bipolar();
        [left, if self.mono { left } else { self.rng.bipolar() }]
    }
}

impl Source for Noise {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        if self.color == NoiseColor::White {
            #[cfg(test)]
            if matches!(super::NOISE_REFERENCE.get(), Some((_, true))) {
                out.fill([0.0; 2]);
                return Status::Playing;
            }
            // Hold each draw for one 3 kHz tick (16 USB frames). Drawing at the
            // output rate instead spreads the same power over 16 times the bandwidth.
            let step = (3000.0 / ctx.rate).min(1.0);
            for f in out {
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    self.state = self.draw();
                }
                *f = self.state;
                self.phase += step;
            }
            return Status::Playing;
        }
        // Brown noise as leaky integrated white noise, normalised to roughly unit RMS
        // independently of the sample rate.
        let leak = (-TAU * 8.0 / ctx.rate).exp();
        let scale = (1.0 - leak * leak).sqrt() * 1.6;
        for f in out.iter_mut() {
            for (c, w) in self.draw().into_iter().enumerate() {
                self.state[c] = self.state[c] * leak + w * scale;
                f[c] = self.state[c].clamp(-1.0, 1.0);
            }
        }
        Status::Playing
    }
}

/// White noise clocked at up to 3 kHz to keep its strength in the actuator band
/// consistent at higher output rates.
pub fn noise() -> Noise {
    Noise::new(NoiseColor::White, Rng::from_entropy())
}

/// Brown noise.
pub fn brown_noise() -> Noise {
    Noise::new(NoiseColor::Brown, Rng::from_entropy())
}

/// Noise with a fixed seed, for reproducible output.
pub fn seeded_noise(color: NoiseColor, seed: u32) -> Noise {
    Noise::new(color, Rng::new(seed))
}

/// A sine whose frequency glides from `from` to `to` Hz over `seconds`, then finishes.
///
/// The glide is exponential, so it sounds and feels even across octaves.
pub fn sweep(from: f32, to: f32, seconds: f32) -> Sweep {
    Sweep { from, to, seconds, n: 0, phase: 0.0 }
}

/// See [`sweep`].
#[derive(Clone, Debug)]
pub struct Sweep {
    from: f32,
    to: f32,
    seconds: f32,
    n: u64,
    phase: f32,
}

impl Source for Sweep {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let dt = ctx.dt();
        let end = frames_for(self.seconds, ctx.rate);
        let ratio = (self.to / self.from).max(1e-6);
        for (i, f) in out.iter_mut().enumerate() {
            if self.n >= end {
                out[i..].fill([0.0; 2]);
                return Status::Finished(i);
            }
            let t = self.n as f32 * dt;
            let freq = self.from * ratio.powf(t / self.seconds);
            let v = (self.phase * TAU).sin();
            *f = [v, v];
            self.phase = wrap_phase(self.phase + freq * dt);
            self.n += 1;
        }
        Status::Playing
    }
}

/// A struck resonance: a sine at `freq` Hz that starts at full amplitude and decays
/// exponentially, reaching -60 dB after `decay` seconds.
///
/// This is the building block of clicks, knocks, footsteps and impacts.
pub fn ping(freq: f32, decay: f32) -> Ping {
    Ping { freq, decay, n: 0, phase: 0.0 }
}

/// See [`ping`].
#[derive(Clone, Debug)]
pub struct Ping {
    freq: f32,
    decay: f32,
    n: u64,
    phase: f32,
}

impl Source for Ping {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let dt = ctx.dt();
        let end = frames_for(self.decay, ctx.rate);
        // Per-frame decay factor: -60 dB over `decay` seconds.
        let step = (-6.9 / self.decay.max(1e-4) * dt).exp();
        let mut level = (-6.9 / self.decay.max(1e-4) * self.n as f32 * dt).exp();
        for (i, f) in out.iter_mut().enumerate() {
            if self.n >= end {
                out[i..].fill([0.0; 2]);
                return Status::Finished(i);
            }
            let v = (self.phase * TAU).sin() * level;
            *f = [v, v];
            level *= step;
            self.phase = wrap_phase(self.phase + self.freq * dt);
            self.n += 1;
        }
        Status::Playing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::{SourceExt, render_offline, rms};

    #[test]
    fn phase_wrap_matches_fract() {
        for phase in [-2.5, -1.0, -0.75, -0.0, 0.0, f32::MIN_POSITIVE, 0.99, 1.0, 1.5, 3.75] {
            assert_eq!(wrap_phase(phase).to_bits(), phase.fract().to_bits());
        }
    }

    #[test]
    fn sine_frequency_and_level() {
        let out = render_offline(sine(60.0).duration(1.0), 3000, 2.0);
        assert_eq!(out.len(), 3000);
        let crossings = out.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
        assert!((59..=61).contains(&crossings), "{crossings}");
        assert!((rms(&out)[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
    }

    #[test]
    fn shapes_are_bounded() {
        for wave in [Wave::Sine, Wave::Square, Wave::Triangle, Wave::Saw] {
            for i in 0..100 {
                let v = Oscillator::shape(wave, i as f32 / 100.0);
                assert!((-1.0..=1.0).contains(&v));
            }
        }
    }

    #[test]
    fn noise_levels() {
        let w = render_offline(seeded_noise(NoiseColor::White, 7), 3000, 1.0);
        let b = render_offline(seeded_noise(NoiseColor::Brown, 7), 48000, 1.0);
        let (rw, rb) = (rms(&w), rms(&b));
        assert!(rw[0] > 0.5 && rw[0] < 0.65, "{rw:?}");
        assert!(rb[0] > 0.1 && rb[0] < 1.0, "{rb:?}");
        assert_ne!(w[10][0], w[10][1]);
    }

    #[test]
    fn white_noise_clock_survives_partial_ticks() {
        let mut noise = seeded_noise(NoiseColor::White, 7);
        let bt = render_offline(noise.clone(), 3000, 0.01);
        let mut usb = [[0.0; 2]; 480];
        for chunk in usb.chunks_mut(19) {
            noise.render(chunk, &RenderContext::new(48000.0));
        }
        for (sample, tick) in bt.iter().zip(usb.chunks_exact(16)) {
            assert!(tick.iter().all(|f| f == sample));
        }
    }

    #[test]
    fn ping_and_sweep_finish() {
        let p = render_offline(ping(100.0, 0.05), 3000, 1.0);
        assert_eq!(p.len(), 150);
        assert!(p[..5].iter().any(|f| f[0] > 0.1));
        assert!(p[140..].iter().all(|f| f[0].abs() < 0.002));
        let s = render_offline(sweep(30.0, 300.0, 0.5), 3000, 1.0);
        assert_eq!(s.len(), 1500);
    }
}
