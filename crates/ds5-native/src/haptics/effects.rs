//! Ready-made effects: footsteps, rain, impacts, explosions, weapons and environments.
//!
//! Every function returns an ordinary [`Source`], so effects can be shaped further with
//! [`SourceExt`] and played with [`Haptics::play`](super::Haptics::play). Continuous effects
//! (rain, engine, wind, heartbeat, automatic fire) play until stopped and read live
//! parameters from their voice; each documents which.
//!
//! Effects aim at the actuators' sweet spot: transients for contact, 30-80 Hz for weight,
//! 150-300 Hz for texture.

use super::combinators::{Enveloped, Filter, Gain};
use super::synth::{self, NoiseColor};
use super::{Envelope, Frame, RenderContext, Rng, Source, SourceExt, Status};
use crate::protocol::TriggerEffect;

/// Ground material for [`footstep`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    /// Hard and dry: a short, tight tap.
    Concrete,
    /// Hollow knock with a little body.
    Wood,
    /// Ringing clank.
    Metal,
    /// Soft brush with no sharp edge.
    Grass,
    /// Crunching stones.
    Gravel,
    /// Soft, fine grain.
    Sand,
    /// Compressing crunch.
    Snow,
    /// Splash.
    Water,
    /// Heavy, sucking squelch.
    Mud,
    /// Hard click followed by a hairline crackle.
    Ice,
    /// High, lingering ring.
    Glass,
    /// Dry crackle over a soft rustle.
    Leaves,
    /// Dull thud with a little give.
    DrySoil,
}

impl Surface {
    /// All surfaces in binding ID order. New surfaces are appended to preserve existing IDs.
    pub const ALL: &'static [Self] = &[
        Self::Concrete,
        Self::Wood,
        Self::Metal,
        Self::Grass,
        Self::Gravel,
        Self::Sand,
        Self::Snow,
        Self::Water,
        Self::Mud,
        Self::Ice,
        Self::Glass,
        Self::Leaves,
        Self::DrySoil,
    ];
}

/// Which foot lands, to alternate grips while walking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Foot {
    /// Left foot, felt more in the left grip.
    Left,
    /// Right foot.
    Right,
}

impl Foot {
    fn pan(self) -> f32 {
        match self {
            Foot::Left => -0.35,
            Foot::Right => 0.35,
        }
    }
}

// Shape each draw at the noise clock before holding it. At 48 kHz, letting a
// short envelope decay while the filter is still rising loses much of the attack.
#[derive(Clone)]
struct NoiseBurst {
    source: Enveloped<Filter<synth::Noise>>,
    phase: f32,
    sample: Frame,
}

fn noise_burst(noise: synth::Noise, cutoff: f32, decay: f32) -> NoiseBurst {
    NoiseBurst {
        source: noise.lowpass(cutoff).envelope(Envelope::percussive(0.0, decay)),
        phase: 1.0,
        sample: [0.0; 2],
    }
}

impl Source for NoiseBurst {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        if ctx.rate <= 3000.0 && self.phase >= 1.0 {
            return self.source.render(out, ctx);
        }
        let clock = RenderContext::new(ctx.rate.min(3000.0));
        let step = clock.rate / ctx.rate;
        for (i, frame) in out.iter_mut().enumerate() {
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                let tick = std::slice::from_mut(&mut self.sample);
                if self.source.render(tick, &clock) == Status::Finished(0) {
                    out[i..].fill([0.0; 2]);
                    return Status::Finished(i);
                }
            }
            *frame = self.sample;
            self.phase += step;
        }
        Status::Playing
    }
}

/// A single footstep on `surface`. `weight` `0.0..=1.0` scales how heavy the step feels.
pub fn footstep(surface: Surface, foot: Foot, weight: f32) -> Box<dyn Source> {
    let w = weight.clamp(0.0, 1.0);
    let s: Box<dyn Source> = match surface {
        Surface::Concrete => synth::ping(140.0, 0.035)
            .mix(noise_burst(synth::noise().mono(), 900.0, 0.015).gain(0.35))
            .then(synth::ping(160.0, 0.025).gain(0.5).delay(0.04))
            .boxed(),
        Surface::Wood => synth::ping(95.0, 0.07)
            .mix(synth::ping(190.0, 0.03).gain(0.3))
            .mix(noise_burst(synth::noise().mono(), 600.0, 0.01).gain(0.2))
            .boxed(),
        Surface::Metal => synth::ping(230.0, 0.16)
            .mix(synth::ping(410.0, 0.09).gain(0.35))
            .mix(noise_burst(synth::noise().mono(), 1500.0, 0.01).gain(0.3))
            .gain(0.8)
            .boxed(),
        Surface::Grass => synth::brown_noise()
            .mono()
            .lowpass(300.0)
            .envelope(Envelope::percussive(0.012, 0.11))
            .gain(0.9)
            .boxed(),
        Surface::Gravel => grains(GrainSpec {
            duration: 0.12,
            rate: 260.0,
            freq: (160.0, 340.0),
            decay: (0.006, 0.016),
            level: 0.55,
            spread: 0.0,
        })
        .mix(synth::ping(70.0, 0.06).gain(0.4))
        .boxed(),
        Surface::Sand => grains(GrainSpec {
            duration: 0.1,
            rate: 200.0,
            freq: (120.0, 220.0),
            decay: (0.005, 0.012),
            level: 0.3,
            spread: 0.0,
        })
        .mix(
            synth::brown_noise()
                .mono()
                .lowpass(200.0)
                .envelope(Envelope::percussive(0.01, 0.1))
                .gain(0.5),
        )
        .boxed(),
        Surface::Snow => grains(GrainSpec {
            duration: 0.16,
            rate: 300.0,
            freq: (180.0, 260.0),
            decay: (0.004, 0.01),
            level: 0.4,
            spread: 0.0,
        })
        .mix(synth::sine(55.0).envelope(Envelope::percussive(0.03, 0.12)).gain(0.4))
        .boxed(),
        Surface::Water => synth::noise()
            .mono()
            .lowpass(500.0)
            .envelope(Envelope::percussive(0.004, 0.22))
            .mix(synth::ping(60.0, 0.1).gain(0.5))
            .boxed(),
        Surface::Mud => synth::sweep(95.0, 40.0, 0.16)
            .envelope(Envelope::percussive(0.02, 0.14))
            .mix(
                synth::brown_noise()
                    .mono()
                    .lowpass(150.0)
                    .envelope(Envelope::percussive(0.03, 0.15))
                    .gain(0.5),
            )
            .boxed(),
        Surface::Ice => synth::ping(190.0, 0.035)
            .mix(noise_burst(synth::noise().mono(), 1200.0, 0.006).gain(0.4))
            .mix(grains(GrainSpec {
                duration: 0.03,
                rate: 420.0,
                freq: (260.0, 420.0),
                decay: (0.004, 0.014),
                level: 0.25,
                spread: 0.0,
            }))
            .boxed(),
        Surface::Glass => synth::ping(218.0, 0.21)
            .mix(synth::ping(436.0, 0.105).gain(0.25))
            .mix(noise_burst(synth::noise().mono(), 440.0, 0.04).gain(0.35))
            .gain(0.6)
            .boxed(),
        Surface::Leaves => grains(GrainSpec {
            duration: 0.09,
            rate: 350.0,
            freq: (200.0, 380.0),
            decay: (0.004, 0.014),
            level: 0.35,
            spread: 0.0,
        })
        .mix(
            synth::brown_noise()
                .mono()
                .lowpass(200.0)
                .envelope(Envelope::percussive(0.01, 0.06))
                .gain(0.3),
        )
        .boxed(),
        Surface::DrySoil => synth::ping(50.0, 0.07)
            .mix(
                synth::brown_noise()
                    .mono()
                    .lowpass(150.0)
                    .envelope(Envelope::percussive(0.008, 0.09))
                    .gain(0.7),
            )
            .boxed(),
    };
    s.gain(0.35 + 0.65 * w).pan(foot.pan()).boxed()
}

/// Parameters for a cloud of tiny randomized clicks (gravel, rain, debris).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrainSpec {
    /// How long new grains are spawned, seconds (`f32::INFINITY` for continuous).
    pub duration: f32,
    /// Average grains per second.
    pub rate: f32,
    /// Grain frequency range, Hz.
    pub freq: (f32, f32),
    /// Grain decay range, seconds.
    pub decay: (f32, f32),
    /// Peak level of the loudest grain.
    pub level: f32,
    /// How far grains wander from the centre, `0.0` (both grips) to `1.0` (fully one side).
    pub spread: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    phase: f32,
    freq: f32,
    k: f32,
    t: f32,
    end: f32,
    amp: [f32; 2],
}

const MAX_GRAINS: usize = 24;
const _: () = assert!(MAX_GRAINS <= u32::BITS as usize);

/// A stochastic cloud of short decaying pings. See [`grains`].
#[derive(Clone, Debug)]
pub struct Grains {
    spec: GrainSpec,
    rng: Rng,
    t: f32,
    pool: [Grain; MAX_GRAINS],
    // Bit i denotes a live slot. Reuse and sum lowest indices first, even
    // when shorter grains leave gaps, to preserve floating-point order.
    active: u32,
    /// Voice parameter that scales the grain rate.
    rate_param: Option<usize>,
}

/// A stochastic cloud of short decaying pings: gravel, rain, debris, crackle.
pub fn grains(spec: GrainSpec) -> Grains {
    Grains {
        spec,
        rng: Rng::from_entropy(),
        t: 0.0,
        pool: [Grain::default(); MAX_GRAINS],
        active: 0,
        rate_param: None,
    }
}

impl Grains {
    fn finished(&self) -> bool {
        self.t >= self.spec.duration && self.active == 0
    }

    fn spawn(&mut self) {
        let index = self.active.trailing_ones() as usize;
        let Some(slot) = self.pool.get_mut(index) else {
            return;
        };
        let s = &self.spec;
        let decay = self.rng.range(s.decay.0, s.decay.1).max(1e-4);
        let level = s.level * self.rng.range(0.25, 1.0);
        let pan = self.rng.bipolar() * s.spread;
        self.active |= 1 << index;
        *slot = Grain {
            phase: self.rng.unit(),
            freq: self.rng.range(s.freq.0, s.freq.1),
            k: 6.9 / decay,
            t: 0.0,
            end: decay,
            amp: [level * (1.0 - pan).min(1.0), level * (1.0 + pan).min(1.0)],
        };
    }
}

impl Source for Grains {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let dt = ctx.dt();
        let scale = self.rate_param.map_or(1.0, |i| ctx.params[i]).max(0.0);
        let p = (self.spec.rate * scale * dt).min(1.0);
        for (i, f) in out.iter_mut().enumerate() {
            if self.finished() {
                out[i..].fill([0.0; 2]);
                return Status::Finished(i);
            }
            if self.t < self.spec.duration && self.rng.unit() < p {
                self.spawn();
            }
            let mut acc = [0.0f32; 2];
            let mut live = self.active;
            while live != 0 {
                let index = live.trailing_zeros() as usize;
                live &= live - 1;
                let g = &mut self.pool[index];
                let v = (g.phase * std::f32::consts::TAU).sin() * (-g.k * g.t).exp();
                acc[0] += v * g.amp[0];
                acc[1] += v * g.amp[1];
                g.phase = synth::wrap_phase(g.phase + g.freq * dt);
                g.t += dt;
                if g.t >= g.end {
                    self.active &= !(1 << index);
                }
            }
            *f = acc;
            self.t += dt;
        }
        if self.finished() { Status::Finished(out.len()) } else { Status::Playing }
    }
}

/// Continuous rain. `intensity` `0.0..=1.0` goes from a light drizzle to a downpour.
///
/// Parameter 0 scales the intensity live (`1.0` = as created, `0.0` = no rain), so weather can
/// change without restarting the voice: `voice.set_param(0, 0.5)`. Until set it is `1.0`.
pub fn rain(intensity: f32) -> impl Source {
    let i = intensity.clamp(0.0, 1.0);
    let mut drops = grains(GrainSpec {
        duration: f32::INFINITY,
        rate: 30.0 + 420.0 * i * i,
        freq: (170.0, 320.0),
        decay: (0.006, 0.02),
        level: 0.25 + 0.35 * i,
        spread: 0.9,
    });
    drops.rate_param = Some(0);
    let bed = synth::brown_noise().lowpass(90.0).gain(0.5 * i * i);
    UnitScale { inner: drops.mix(bed.param_gain(0)) }
}

/// Makes parameter 0 a scale that is `1.0` until the game sets it.
///
/// Unset parameters read `0.0`, which would silence the [`SourceExt::param_gain`] layers inside.
#[derive(Clone, Debug)]
struct UnitScale<S> {
    inner: S,
}

impl<S: Source> Source for UnitScale<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let mut c = *ctx;
        c.params[0] = ctx.param_or(0, 1.0);
        c.param_set[0] = true;
        self.inner.render(out, &c)
    }
}

/// A heavy body hitting the ground or a wall. `strength` `0.0..=1.0`.
pub fn impact(strength: f32) -> impl Source {
    let s = strength.clamp(0.0, 1.0);
    synth::ping(55.0, 0.1 + 0.2 * s)
        .mix(synth::ping(110.0, 0.05).gain(0.4))
        .mix(noise_burst(synth::noise().mono(), 1500.0, 0.02).gain(0.5))
        .gain(0.3 + 0.7 * s)
}

/// A light hit: a punch landing, a bullet hitting cover, a door knock.
pub fn hit(strength: f32) -> impl Source {
    let s = strength.clamp(0.0, 1.0);
    synth::ping(180.0, 0.03)
        .mix(noise_burst(synth::noise().mono(), 2000.0, 0.008).gain(0.6))
        .gain(0.3 + 0.7 * s)
}

/// An explosion: crack, a long sub-bass boom, then debris. About 2 s.
///
/// `strength` `0.0..=1.0` scales level and length. Spatialize the voice for distance and
/// direction with [`Spatial`](super::spatial::Spatial).
pub fn explosion(strength: f32) -> impl Source {
    let s = strength.clamp(0.0, 1.0);
    let len = 0.6 + 1.2 * s;
    let crack = noise_burst(synth::noise(), 2500.0, 0.05).gain(0.9);
    let boom = synth::sine(38.0).mix(synth::sine(52.0).gain(0.5)).envelope(Envelope {
        attack: 0.01,
        hold: 0.08,
        decay: len,
        sustain_level: 0.0,
        sustain: 0.0,
        release: 0.0,
    });
    let rumble = synth::brown_noise()
        .lowpass(120.0)
        .envelope(Envelope {
            attack: 0.02,
            hold: 0.05,
            decay: len * 1.2,
            sustain_level: 0.0,
            sustain: 0.0,
            release: 0.0,
        })
        .gain(0.9);
    let debris = grains(GrainSpec {
        duration: len * 0.8,
        rate: 40.0,
        freq: (120.0, 300.0),
        decay: (0.01, 0.04),
        level: 0.35,
        spread: 0.8,
    })
    .delay(0.15);
    crack.mix(boom).mix(rumble).mix(debris).gain(0.4 + 0.6 * s)
}

/// Firearm character for [`gunshot`] and [`automatic_fire`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gun {
    /// Sharp, light recoil.
    Pistol,
    /// Solid kick with a punchy low end.
    Rifle,
    /// Big, wide shove.
    Shotgun,
    /// Light, quick rattle.
    Smg,
    /// Long, deep thump.
    Sniper,
}

/// One shot: a noise crack, a body resonance and a second resonance, with per-gun values.
///
/// A concrete, cloneable type so automatic fire can re-trigger it without allocating.
#[derive(Clone, Debug)]
pub struct Shot {
    crack: Gain<Enveloped<Filter<synth::Noise>>>,
    body: Gain<synth::Ping>,
    tail: Gain<synth::Ping>,
    done: [bool; 3],
    scratch: [Frame; 64],
}

impl Source for Shot {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        out.fill([0.0; 2]);
        let mut end = 0;
        for chunk_start in (0..out.len()).step_by(64) {
            let n = (out.len() - chunk_start).min(64);
            for (k, done) in self.done.iter_mut().enumerate() {
                if *done {
                    continue;
                }
                let buf = &mut self.scratch[..n];
                let status = match k {
                    0 => self.crack.render(buf, ctx),
                    1 => self.body.render(buf, ctx),
                    _ => self.tail.render(buf, ctx),
                };
                for (o, v) in out[chunk_start..chunk_start + n].iter_mut().zip(buf.iter()) {
                    o[0] += v[0];
                    o[1] += v[1];
                }
                match status {
                    Status::Playing => end = end.max(chunk_start + n),
                    Status::Finished(f) => {
                        *done = true;
                        end = end.max(chunk_start + f);
                    }
                }
            }
        }
        if self.done.iter().all(|d| *d) { Status::Finished(end) } else { Status::Playing }
    }
}

/// A single shot.
pub fn gunshot(gun: Gun) -> Shot {
    // (crack cutoff, crack decay, crack gain), (body Hz, decay, gain), (tail Hz, decay, gain)
    let ((cc, cd, cg), (bf, bd, bg), (tf, td, tg)) = match gun {
        Gun::Pistol => ((3000.0, 0.012, 1.0), (90.0, 0.08, 0.8), (220.0, 0.025, 0.4)),
        Gun::Rifle => ((3000.0, 0.02, 1.0), (70.0, 0.12, 1.0), (180.0, 0.04, 0.4)),
        Gun::Shotgun => ((2000.0, 0.05, 1.0), (50.0, 0.25, 1.0), (80.0, 0.2, 0.5)),
        Gun::Smg => ((3500.0, 0.008, 1.0), (120.0, 0.05, 0.7), (260.0, 0.02, 0.3)),
        Gun::Sniper => ((2500.0, 0.03, 1.0), (45.0, 0.35, 1.0), (150.0, 0.06, 0.4)),
    };
    Shot {
        crack: synth::noise().lowpass(cc).envelope(Envelope::percussive(0.0, cd)).gain(cg),
        body: synth::ping(bf, bd).gain(bg),
        tail: synth::ping(tf, td).gain(tg),
        done: [false; 3],
        scratch: [[0.0; 2]; 64],
    }
}

/// Continuous automatic fire at `rounds_per_minute` until the voice is stopped.
///
/// Shots overlap when their tails are longer than the interval. Parameter 0 sets the fire rate
/// in rounds per minute live (spin-up and overheating); until set it is `rounds_per_minute`.
/// At `0.0` no more shots fire, and those already fired ring out.
pub fn automatic_fire(gun: Gun, rounds_per_minute: f32) -> impl Source {
    Retrigger::new(gunshot(gun), rounds_per_minute, 0.04, Some(0))
}

/// A magazine change: release click, insert thunk, charging handle.
pub fn reload() -> impl Source {
    synth::ping(320.0, 0.015)
        .mix(noise_burst(synth::noise(), 3000.0, 0.004).gain(0.3))
        .then(
            synth::ping(120.0, 0.05)
                .mix(noise_burst(synth::noise(), 1500.0, 0.01).gain(0.4))
                .delay(0.35),
        )
        .then(
            synth::noise()
                .lowpass(1200.0)
                .envelope(Envelope::adsr(0.005, 0.0, 0.4, 0.06, 0.02))
                .then(synth::ping(200.0, 0.04))
                .delay(0.25),
        )
}

/// The click of an empty chamber.
pub fn dry_fire() -> impl Source {
    synth::ping(380.0, 0.012).mix(noise_burst(synth::noise(), 4000.0, 0.003).gain(0.3)).gain(0.7)
}

/// Re-plays a copy of `template` at a steady rate, letting tails overlap. Copies come
/// from cloning, so a template without heap data never allocates while playing.
struct Retrigger<S> {
    template: S,
    /// Copies per minute.
    rate: f32,
    jitter: f32,
    rate_param: Option<usize>,
    /// Fraction of a beat left, so a rate change also retimes the pending beat.
    beats_left: f64,
    rng: Rng,
    slots: [Option<S>; 4],
    scratch: [Frame; 64],
}

/// Shortest allowed retrigger interval, so absurd rates cannot stall the output thread.
const MIN_INTERVAL: f64 = 0.005;

impl<S: Source + Clone> Retrigger<S> {
    fn new(template: S, rate: f32, jitter: f32, rate_param: Option<usize>) -> Self {
        Retrigger {
            template,
            rate,
            jitter,
            rate_param,
            beats_left: 0.0,
            rng: Rng::from_entropy(),
            slots: Default::default(),
            scratch: [[0.0; 2]; 64],
        }
    }
}

impl<S: Source + Clone> Source for Retrigger<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let rate = self.rate_param.map_or(self.rate, |i| ctx.param_or(i, self.rate));
        let beats_per_second = (f64::from(rate) / 60.0).clamp(0.0, 1.0 / MIN_INTERVAL);
        let step = beats_per_second / f64::from(ctx.rate);
        // At zero, pause the countdown but let existing tails finish.
        let firing = step > 0.0;
        out.fill([0.0; 2]);
        let mut pos = 0;
        while pos < out.len() {
            if firing && self.beats_left <= 0.0 {
                if let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) {
                    *slot = Some(self.template.clone());
                }
                self.beats_left += 1.0 + f64::from(self.jitter * self.rng.bipolar());
                // Never let a catch-up loop run away.
                self.beats_left = self.beats_left.max(step);
            }
            let span = if firing {
                ((self.beats_left / step).ceil() as usize).clamp(1, out.len() - pos)
            } else {
                out.len() - pos
            };
            for chunk_start in (pos..pos + span).step_by(64) {
                let end = (chunk_start + 64).min(pos + span);
                let n = end - chunk_start;
                for slot in self.slots.iter_mut() {
                    if let Some(src) = slot {
                        let buf = &mut self.scratch[..n];
                        let done = matches!(src.render(buf, ctx), Status::Finished(_));
                        for (o, v) in out[chunk_start..end].iter_mut().zip(buf.iter()) {
                            o[0] += v[0];
                            o[1] += v[1];
                        }
                        if done {
                            *slot = None;
                        }
                    }
                }
            }
            if firing {
                self.beats_left -= span as f64 * step;
            }
            pos += span;
        }
        Status::Playing
    }
}

/// An engine. `rpm` sets the firing rate of a four-cylinder engine (two pulses per revolution).
///
/// Parameter 0 sets the rpm live (until set it is `rpm`); below 150 rpm the engine fades out,
/// to silence at `0.0`. Parameter 1 sets the load `0.0..=1.0`, which adds roughness. Drive
/// both every frame from the vehicle simulation.
pub fn engine(rpm: f32) -> impl Source {
    Engine { rpm, phase: 0.0, rng: Rng::from_entropy(), rough: 0.0, level: 0.0 }
}

#[derive(Debug)]
struct Engine {
    rpm: f32,
    phase: f32,
    rng: Rng,
    rough: f32,
    level: f32,
}

impl Source for Engine {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let rpm = ctx.param_or(0, self.rpm);
        let load = ctx.params[1].clamp(0.0, 1.0);
        let freq = (rpm / 30.0).clamp(5.0, 400.0);
        let inc = freq * ctx.dt();
        let a = 1.0 - (-std::f32::consts::TAU * 30.0 * ctx.dt()).exp();
        // The pulses never stop (5 Hz at least) and carry an offset, so a stopping engine is
        // silenced by its level: it fades below 150 rpm, where the pulse rate bottoms out, and
        // ramps across the block to avoid a click.
        let target = if rpm > 0.0 { (rpm / 150.0).min(1.0) } else { 0.0 };
        let step = (target - self.level) / out.len().max(1) as f32;
        for f in out.iter_mut() {
            // A pulse train with a soft edge, plus per-firing variation under load.
            let pulse = (-(self.phase * 8.0)).exp() * 2.0 - 0.6;
            self.rough += a * (self.rng.bipolar() - self.rough);
            self.level += step;
            let v = (pulse * 0.5 + self.rough * load * 1.5) * (0.6 + 0.4 * load) * self.level;
            *f = [v, v];
            self.phase += inc;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
        }
        self.level = target;
        Status::Playing
    }
}

/// A heartbeat ("lub-dub") starting at `bpm` beats per minute (at least 1).
/// Parameter 0 sets the rate live, including the remainder of the current beat.
/// At `0.0` the heart stops.
pub fn heartbeat(bpm: f32) -> impl Source {
    Retrigger::new(
        synth::ping(48.0, 0.14).then(synth::ping(42.0, 0.1).gain(0.6).delay(0.06)),
        bpm.max(1.0),
        0.0,
        Some(0),
    )
}

/// Wind with gusts. `strength` `0.0..=1.0`; parameter 0 scales it live (`0.0` = calm). Until
/// set it is `1.0`.
pub fn wind(strength: f32) -> impl Source {
    let s = strength.clamp(0.0, 1.0);
    let body = synth::brown_noise()
        .lowpass(70.0)
        .tremolo(0.23, 0.6)
        .tremolo(0.07, 0.5)
        .gain(0.4 + 0.6 * s);
    let flutter = synth::noise().lowpass(220.0).highpass(120.0).tremolo(0.5, 0.9).gain(0.15 * s);
    UnitScale { inner: body.mix(flutter).param_gain(0) }
}

/// Rolling over a surface at `speed` metres per second: fine texture plus a bump at every
/// expansion joint `spacing` metres apart. Parameter 0 sets the speed live; until set it is
/// `speed`. A negative live speed falls back to the starting speed. At `0.0` the texture
/// stops and no more bumps come.
pub fn road(speed: f32, spacing: f32) -> impl Source {
    Road {
        speed: speed.max(0.0),
        spacing: spacing.max(0.1),
        dist: 0.0,
        bump: synth::ping(60.0, 0.05),
        bumping: false,
        texture: synth::seeded_noise(NoiseColor::White, 0xC0FFEE),
        lp: [0.0; 2],
    }
}

#[derive(Debug)]
struct Road {
    speed: f32,
    spacing: f32,
    dist: f32,
    bump: synth::Ping,
    bumping: bool,
    texture: synth::Noise,
    lp: [f32; 2],
}

impl Source for Road {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let speed = ctx.param_or(0, self.speed);
        let speed = if speed >= 0.0 { speed } else { self.speed };
        self.texture.render(out, ctx);
        let cutoff = (40.0 + speed * 8.0).min(400.0);
        let a = 1.0 - (-std::f32::consts::TAU * cutoff * ctx.dt()).exp();
        let level = (speed / 30.0).clamp(0.0, 1.0) * 0.5;
        let mut one = [[0.0f32; 2]; 1];
        for f in out.iter_mut() {
            for c in 0..2 {
                self.lp[c] += a * (f[c] - self.lp[c]);
                f[c] = self.lp[c] * level * 2.0;
            }
            self.dist += speed * ctx.dt();
            if self.dist >= self.spacing {
                self.dist -= self.spacing;
                self.bump = synth::ping(60.0, 0.05);
                self.bumping = true;
            }
            if self.bumping {
                if let Status::Finished(_) = self.bump.render(&mut one, ctx) {
                    self.bumping = false;
                }
                f[0] += one[0][0] * 0.7;
                f[1] += one[0][1] * 0.7;
            }
        }
        Status::Playing
    }
}

/// Distant thunder: a slow swell of rumble with crackles, about 3 s.
pub fn thunder() -> impl Source {
    synth::brown_noise().lowpass(60.0).envelope(Envelope::adsr(0.4, 2.2, 0.0, 0.0, 0.0)).mix(
        grains(GrainSpec {
            duration: 1.2,
            rate: 25.0,
            freq: (60.0, 140.0),
            decay: (0.03, 0.1),
            level: 0.5,
            spread: 0.6,
        })
        .delay(0.2),
    )
}

/// Ground shaking: continuous heavy rumble with slow swells. Parameter 0 scales it live
/// (`0.0` = still). Until set it is `1.0`.
pub fn earthquake() -> impl Source {
    UnitScale {
        inner: synth::brown_noise()
            .lowpass(40.0)
            .tremolo(0.4, 0.5)
            .mix(synth::sine(18.0).gain(0.3))
            .param_gain(0),
    }
}

/// A continuous oscillator steered live, for tuning and haptic design tools.
///
/// Parameter 0 sets the frequency in Hz (glides smoothly; until set it is `freq`), parameter 1
/// the level `0.0..=1.0` (until set `1.0`). Both changes are smoothed. A frequency of `0.0`
/// fades out at the last pitch, as a level of `0.0` does.
pub fn oscillator(wave: synth::Wave, freq: f32) -> impl Source {
    LiveOscillator { wave, start: freq, freq: freq.clamp(1.0, 2000.0), level: 0.0, phase: 0.0 }
}

#[derive(Debug)]
struct LiveOscillator {
    wave: synth::Wave,
    /// The frequency it was made with.
    start: f32,
    freq: f32,
    level: f32,
    phase: f32,
}

impl Source for LiveOscillator {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let hz = ctx.param_or(0, self.start);
        // 0 Hz is no vibration, only an offset: fade out instead, holding the pitch so the
        // tail does not drift into one either.
        let (target_f, target_l) = if hz > 0.0 {
            (hz.clamp(1.0, 2000.0), ctx.param_or(1, 1.0).clamp(0.0, 1.0))
        } else {
            (self.freq, 0.0)
        };
        // About 20 ms of smoothing on both, independent of the sample rate.
        let k = 1.0 - (-ctx.dt() / 0.02).exp();
        for f in out.iter_mut() {
            self.freq += (target_f - self.freq) * k;
            self.level += (target_l - self.level) * k;
            if target_l == 0.0 && self.level < super::SILENCE {
                self.level = 0.0;
            }
            let v = synth::Oscillator::shape(self.wave, self.phase) * self.level;
            *f = [v, v];
            self.phase = synth::wrap_phase(self.phase + self.freq * ctx.dt());
        }
        Status::Playing
    }
}

/// A menu cursor tick.
pub fn ui_tick() -> impl Source {
    synth::ping(260.0, 0.01).gain(0.5)
}

/// A menu confirmation.
pub fn ui_confirm() -> impl Source {
    synth::ping(180.0, 0.03).then(synth::ping(240.0, 0.04).delay(0.03)).gain(0.6)
}

/// A denied or invalid action.
pub fn ui_error() -> impl Source {
    synth::square(70.0).lowpass(300.0).duration(0.06).repeat(2, 0.05).gain(0.5)
}

/// Adaptive trigger presets that pair with the weapon and vehicle effects.
pub mod triggers {
    use super::TriggerEffect;

    /// A pistol: resistance that breaks with a click halfway down.
    pub const fn pistol() -> TriggerEffect {
        TriggerEffect::Weapon { start: 4, end: 6, strength: 6 }
    }

    /// A heavy single-shot rifle: stiffer and longer break.
    pub const fn rifle() -> TriggerEffect {
        TriggerEffect::Weapon { start: 3, end: 7, strength: 8 }
    }

    /// Automatic fire: the trigger buzzes at the fire rate once pulled past the first third.
    pub fn automatic(rounds_per_minute: f32) -> TriggerEffect {
        let hz = (rounds_per_minute / 60.0).clamp(1.0, 255.0) as u8;
        TriggerEffect::Vibration { start: 3, amplitude: 6, frequency: hz }
    }

    /// A bow being drawn: rising tension that snaps back.
    pub const fn bow() -> TriggerEffect {
        TriggerEffect::Bow { start: 1, end: 6, strength: 8, snap: 8 }
    }

    /// A brake pedal: firm, increasing resistance. `force` `1..=8`.
    pub fn brake(force: u8) -> TriggerEffect {
        TriggerEffect::Slope {
            start: 1,
            end: 9,
            start_strength: 1,
            end_strength: force.clamp(1, 8),
        }
    }

    /// An accelerator with a light spring.
    pub const fn accelerator() -> TriggerEffect {
        TriggerEffect::Feedback { start: 0, strength: 2 }
    }

    /// A jammed or locked trigger: full resistance from the start.
    pub const fn jammed() -> TriggerEffect {
        TriggerEffect::Feedback { start: 0, strength: 8 }
    }

    /// Wheels slipping: the trigger shudders.
    pub const fn wheel_slip() -> TriggerEffect {
        TriggerEffect::Machine {
            start: 1,
            end: 9,
            amplitude_a: 2,
            amplitude_b: 6,
            frequency: 30,
            period: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::{render_offline, rms};

    fn energy(s: impl Source, rate: u32, seconds: f32) -> (usize, f32) {
        let out = render_offline(s, rate, seconds);
        let r = rms(&out);
        (out.len(), r[0].max(r[1]))
    }

    #[test]
    fn full_grain_pool_reuses_the_lowest_free_slot() {
        let mut source = grains(GrainSpec {
            duration: 1.0,
            rate: 0.0,
            freq: (90.0, 100.0),
            decay: (0.5, 0.6),
            level: 0.25,
            spread: 0.5,
        });
        for _ in 0..MAX_GRAINS {
            source.spawn();
        }
        let mut rng = source.rng.clone();
        source.spawn();
        assert_eq!(source.rng.clone().next_u32(), rng.next_u32());
        for i in [2, 7] {
            source.pool[i].end = 0.0;
        }
        source.render(&mut [[0.0; 2]], &RenderContext::new(3000.0));
        source.spawn();
        assert!(source.pool[2].end > 0.0);
        assert_eq!(source.pool[7].end, 0.0);
    }

    #[test]
    fn grain_tails_finish_at_the_same_frame_in_any_block_size() {
        let mut source = grains(GrainSpec {
            duration: 0.09,
            rate: 350.0,
            freq: (200.0, 380.0),
            decay: (0.004, 0.014),
            level: 0.35,
            spread: 0.0,
        });
        source.rng = Rng::new(42);
        for rate in [3000, 48000] {
            let ctx = RenderContext::new(rate as f32);
            let mut reference = source.clone();
            let mut n = 0;
            loop {
                match reference.render(&mut [[0.0; 2]], &ctx) {
                    Status::Playing => n += 1,
                    Status::Finished(k) => {
                        n += k;
                        break;
                    }
                }
                assert!(n < rate);
            }
            let mut out = vec![[1.0; 2]; rate];
            assert_eq!(source.clone().render(&mut out, &ctx), Status::Finished(n));
            assert!(out[n..].iter().all(|&f| f == [0.0; 2]));
            for block in [32, 256, rate] {
                let mut chain = source.clone().then(synth::constant(2.0));
                for chunk in out.chunks_mut(block) {
                    chain.render(chunk, &ctx);
                }
                assert_eq!(out.iter().position(|&f| f == [2.0; 2]), Some(n));
            }
        }
    }

    #[test]
    fn leaf_and_ice_footsteps_do_not_delay_the_next_source() {
        for (surface, limit_ms) in [(Surface::Leaves, 105), (Surface::Ice, 45)] {
            let mut chain = footstep(surface, Foot::Left, 1.0).then(synth::constant(2.0));
            let mut out = [[0.0; 2]; 3000];
            chain.render(&mut out, &RenderContext::new(3000.0));
            assert_eq!(out[3 * limit_ms], [2.0; 2], "{surface:?}");
        }
    }

    #[test]
    fn short_noise_bursts_hold_the_filtered_envelope_across_usb_blocks() {
        let burst = noise_burst(synth::seeded_noise(NoiseColor::White, 42), 1200.0, 0.006);
        let bt = render_offline(burst.clone(), 3000, 0.1);
        let mut usb = burst;
        let mut out = vec![[1.0; 2]; 16 * bt.len() + 1];
        for chunk in out.chunks_mut(19) {
            usb.render(chunk, &RenderContext::new(48000.0));
        }
        assert_eq!(out.pop(), Some([0.0; 2]));
        for (frame, tick) in bt.iter().zip(out.chunks_exact(16)) {
            assert!(tick.iter().all(|sample| sample == frame));
        }
    }

    #[test]
    fn noise_effects_keep_their_actuator_band_energy_over_usb() {
        fn check(name: &str, make: impl Fn() -> Box<dyn Source>, seconds: f32, runs: usize) {
            // Subtract the same performance without white noise. This also cancels the
            // brown wind bed and ice grains, which would otherwise mask missing texture.
            let energy = |rate| {
                let mut seeds = Rng::new(0xC0FFEE);
                (0..runs)
                    .map(|_| {
                        let seed = seeds.next_u32();
                        let render = |muted| {
                            Rng::seed_entropy(Some(seed));
                            crate::haptics::MUTE_WHITE_NOISE.set(muted);
                            let band = make().highpass(30.0).lowpass(300.0);
                            let out = render_offline(band, rate, seconds);
                            crate::haptics::MUTE_WHITE_NOISE.set(false);
                            Rng::seed_entropy(None);
                            out
                        };
                        let mut frames = render(false);
                        let reference = render(true);
                        assert_eq!(frames.len(), reference.len());
                        for (sample, other) in
                            frames.iter_mut().flatten().zip(reference.iter().flatten())
                        {
                            *sample -= other;
                        }
                        let [l, r] = rms(&frames);
                        (l * l + r * r) * frames.len() as f32 / rate as f32
                    })
                    .sum::<f32>()
                    / runs as f32
            };
            let (bt, usb) = (energy(3000), energy(48000));
            assert!((0.7..1.4).contains(&(usb / bt)), "{name}: BT {bt}, USB {usb}");
        }

        check("white", || synth::noise().boxed(), 2.0, 1);
        // Keep the expansion joints out of the measurement.
        check("road", || road(25.0, 100.0).boxed(), 2.0, 1);
        check("wind", || wind(1.0).boxed(), 4.0, 4);
        check("hit", || hit(1.0).boxed(), 0.1, 64);
        check("impact", || impact(1.0).boxed(), 0.4, 32);
        for surface in [
            Surface::Concrete,
            Surface::Wood,
            Surface::Metal,
            Surface::Water,
            Surface::Ice,
            Surface::Glass,
        ] {
            check(&format!("{surface:?}"), || footstep(surface, Foot::Left, 1.0), 0.3, 32);
        }
    }

    #[test]
    fn one_shots_finish_and_are_felt() {
        for &s in Surface::ALL {
            let (len, e) = energy(footstep(s, Foot::Left, 1.0), 3000, 5.0);
            assert!(len < 3000, "{s:?} too long: {len}");
            assert!(e > 0.02, "{s:?} too weak: {e}");
        }
        for (name, (len, e)) in [
            ("impact", energy(impact(1.0), 3000, 5.0)),
            ("hit", energy(hit(1.0), 3000, 5.0)),
            ("explosion", energy(explosion(1.0), 3000, 10.0)),
            ("reload", energy(reload(), 3000, 5.0)),
            ("dry_fire", energy(dry_fire(), 3000, 5.0)),
            ("thunder", energy(thunder(), 3000, 10.0)),
            ("ui_tick", energy(ui_tick(), 3000, 5.0)),
            ("ui_confirm", energy(ui_confirm(), 3000, 5.0)),
            ("ui_error", energy(ui_error(), 3000, 5.0)),
        ] {
            assert!(len < 3000 * 5, "{name} never finished");
            assert!(e > 0.01, "{name} too weak: {e}");
        }
        for gun in [Gun::Pistol, Gun::Rifle, Gun::Shotgun, Gun::Smg, Gun::Sniper] {
            let (len, e) = energy(gunshot(gun), 3000, 5.0);
            assert!(len > 30, "{gun:?} too short");
            assert!(len < 3000 && e > 0.05, "{gun:?}");
        }
    }

    #[test]
    fn footsteps_pan_one_texture_to_both_grips() {
        for rate in [3000, 48000] {
            for &surface in Surface::ALL {
                for (foot, near) in [(Foot::Left, 0), (Foot::Right, 1)] {
                    let (h, mut mixer) = crate::haptics::Haptics::new();
                    h.play_boxed(footstep(surface, foot, 1.0));
                    let mut out = vec![[0.0; 2]; rate / 2];
                    mixer.render(&mut out, rate as f32);
                    assert!(out.iter().any(|f| f[near] != 0.0));
                    assert!(
                        out.iter().all(|f| (f[1 - near] - f[near] * 0.65).abs() < 1e-6),
                        "{surface:?} {foot:?} at {rate} Hz"
                    );
                }
            }
        }
    }

    #[test]
    fn impacts_share_a_texture_but_weather_stays_wide() {
        for effect in [impact(1.0).boxed(), hit(1.0).boxed()] {
            assert!(render_offline(effect, 3000, 1.0).iter().all(|f| f[0] == f[1]));
        }
        for effect in [wind(1.0).boxed(), rain(1.0).boxed()] {
            assert!(render_offline(effect, 3000, 1.0).iter().any(|f| f[0] != f[1]));
        }
    }

    #[test]
    fn continuous_effects_keep_going() {
        for (name, s) in [
            ("rain", rain(0.7).boxed()),
            ("engine", engine(3000.0).boxed()),
            ("heartbeat", heartbeat(80.0).boxed()),
            ("wind", wind(0.8).boxed()),
            ("road", road(20.0, 3.0).boxed()),
            ("earthquake", earthquake().boxed()),
            ("auto", automatic_fire(Gun::Smg, 900.0).boxed()),
            ("oscillator", oscillator(synth::Wave::Sine, 60.0).boxed()),
        ] {
            let (len, e) = energy(s, 3000, 2.0);
            assert_eq!(len, 6000, "{name} stopped");
            assert!(e > 0.01, "{name} too weak: {e}");
        }
    }

    #[test]
    fn automatic_fire_rate() {
        // 600 rpm = 10 shots per second; count onsets in 1 s.
        let out = render_offline(
            Retrigger::new(synth::constant(1.0).duration(0.01), 600.0, 0.0, None),
            1000,
            1.0,
        );
        let onsets = out.windows(2).filter(|w| w[0][0] == 0.0 && w[1][0] > 0.0).count()
            + usize::from(out[0][0] > 0.0);
        assert_eq!(onsets, 10);
    }

    #[test]
    fn absurd_fire_rates_do_not_stall() {
        let (h, mut m) = crate::haptics::Haptics::new();
        let v = h.play(automatic_fire(Gun::Smg, f32::INFINITY));
        let mut buf = vec![[0.0; 2]; 3000];
        m.render(&mut buf, 3000.0);
        v.set_param(0, 1e30);
        m.render(&mut buf, 3000.0);
        v.set_param(0, f32::NAN);
        m.render(&mut buf, 3000.0);
    }

    #[test]
    fn rain_intensity_param() {
        use crate::haptics::Haptics;
        let (h, mut m) = Haptics::new();
        let v = h.play(rain(1.0));
        let mut buf = vec![[0.0; 2]; 3000];
        m.render(&mut buf, 3000.0);
        let loud = rms(&buf)[0];
        v.set_param(0, 0.05);
        m.render(&mut buf, 3000.0);
        m.render(&mut buf, 3000.0);
        let quiet = rms(&buf)[0];
        assert!(quiet < loud * 0.5, "{quiet} vs {loud}");
    }

    #[test]
    fn heartbeat_starts_at_least_once_a_minute() {
        let out = render_offline(heartbeat(0.0001), 3000, 61.0);
        assert!(rms(&out[..3000])[0] > 0.01);
        assert_eq!(rms(&out[3000..60 * 3000])[0], 0.0);
        assert!(rms(&out[60 * 3000..])[0] > 0.01);
    }

    #[test]
    fn heartbeat_uses_the_new_rate_for_the_pending_beat() {
        for live in [false, true] {
            let (h, mut mixer) = crate::haptics::Haptics::new();
            let voice = h.play(heartbeat(0.0001));
            if live {
                voice.set_param(0, 0.0001);
            }
            let mut block = [[0.0; 2]; 24];
            for _ in 0..125 {
                mixer.render(&mut block, 3000.0);
            }
            voice.set_param(0, 120.0);
            let mut next = [[0.0; 2]; 2250];
            mixer.render(&mut next, 3000.0);
            // Almost a whole beat remains. At 120 bpm it should arrive about 0.5 s later.
            assert_eq!(rms(&next[..1200])[0], 0.0);
            assert!(rms(&next[1200..])[0] > 0.01, "live = {live}");
        }
    }

    #[test]
    fn negative_road_speed_uses_the_starting_speed() {
        let (h, mut mixer) = crate::haptics::Haptics::new();
        let (reference, mut control) = crate::haptics::Haptics::new();
        let voice = h.play(road(20.0, 3.0));
        let normal = reference.play(road(20.0, 3.0));
        let mut actual = [[0.0; 2]; 1500];
        let mut expected = actual;
        // Road noise is seeded, so the texture and bumps should match sample for sample.
        for speed in [12.0_f32, -10.0, 15.0] {
            voice.set_param(0, speed);
            normal.set_param(0, if speed < 0.0 { 20.0 } else { speed });
            mixer.render(&mut actual, 3000.0);
            control.render(&mut expected, 3000.0);
            assert!(actual.iter().flatten().all(|x| x.is_finite()));
            assert!(actual == expected, "road at {speed} m/s");
        }
    }

    #[test]
    fn set_parameters_mean_what_they_say() {
        use crate::haptics::{Haptics, Mixer, Voice};
        type Make = fn() -> Box<dyn Source>;
        // Each effect, the parameter it is steered by, and a non-zero value for it.
        let cases: [(&str, Make, usize, f32); 9] = [
            ("rain", || rain(1.0).boxed(), 0, 0.8),
            ("wind", || wind(0.8).boxed(), 0, 1.0),
            ("earthquake", || earthquake().boxed(), 0, 0.7),
            ("engine", || engine(3000.0).boxed(), 0, 2000.0),
            ("road", || road(20.0, 3.0).boxed(), 0, 15.0),
            ("automatic_fire", || automatic_fire(Gun::Smg, 900.0).boxed(), 0, 600.0),
            ("heartbeat", || heartbeat(80.0).boxed(), 0, 120.0),
            ("oscillator Hz", || oscillator(synth::Wave::Sine, 60.0).boxed(), 0, 80.0),
            ("oscillator level", || oscillator(synth::Wave::Sine, 60.0).boxed(), 1, 0.5),
        ];
        fn start(make: Make) -> (Mixer, Voice) {
            let (h, m) = Haptics::new();
            let v = h.play(make());
            (m, v)
        }
        // One second, long enough for every tail and ramp to finish.
        fn second(m: &mut Mixer) -> Vec<Frame> {
            let mut out = vec![[0.0; 2]; 3000];
            m.render(&mut out, 3000.0);
            assert!(out.iter().flatten().all(|x| x.is_finite()));
            out
        }
        let felt = |out: &[Frame]| rms(out)[0].max(rms(out)[1]) > 0.01;
        // No offset either: a stopped effect must not hold the actuators off centre.
        let silent = |out: &[Frame]| out.iter().flatten().all(|x| x.abs() < 1e-4);
        for (name, make, index, value) in cases {
            // Never set: the value the effect was made with.
            let (mut m, v) = start(make);
            assert!(felt(&second(&mut m)), "{name} unset");
            // Set, zero, set again.
            v.set_param(index, value);
            assert!(felt(&second(&mut m)), "{name} at {value}");
            v.set_param(index, 0.0);
            second(&mut m);
            assert!(silent(&second(&mut m)), "{name} at 0");
            v.set_param(index, value);
            assert!(felt(&second(&mut m)), "{name} back at {value}");
            // Zero before the first block.
            let (mut m, v) = start(make);
            v.set_param(index, 0.0);
            assert!(silent(&second(&mut m)), "{name} at 0 from the start");
        }
    }

    #[test]
    fn trigger_presets_encode() {
        for t in [
            triggers::pistol(),
            triggers::rifle(),
            triggers::automatic(600.0),
            triggers::bow(),
            triggers::brake(6),
            triggers::accelerator(),
            triggers::jammed(),
            triggers::wheel_slip(),
        ] {
            t.encode().unwrap();
        }
    }
}
