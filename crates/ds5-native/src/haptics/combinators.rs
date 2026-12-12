//! Combinators that shape, sequence and layer sources.

use std::f32::consts::TAU;

use super::{Envelope, Frame, RenderContext, Source, Status};

const CHUNK: usize = 64;

/// Builder methods available on every [`Source`].
pub trait SourceExt: Source + Sized {
    /// Scales the output.
    fn gain(self, gain: f32) -> Gain<Self> {
        Gain { inner: self, l: gain, r: gain }
    }

    /// Scales each grip separately.
    fn stereo(self, left: f32, right: f32) -> Gain<Self> {
        Gain { inner: self, l: left, r: right }
    }

    /// Places the source between the grips: `-1.0` left only, `0.0` both, `1.0` right only.
    fn pan(self, pan: f32) -> Gain<Self> {
        let p = pan.clamp(-1.0, 1.0);
        Gain { inner: self, l: (1.0 - p).min(1.0), r: (1.0 + p).min(1.0) }
    }

    /// Ends the source after `seconds`, with a 2 ms fade to avoid a click.
    fn duration(self, seconds: f32) -> Take<Self> {
        Take { inner: self, length: seconds, n: 0 }
    }

    /// Shapes the amplitude with an envelope; the result ends when the envelope does.
    fn envelope(self, envelope: Envelope) -> Enveloped<Self> {
        Enveloped { inner: self, envelope, n: 0 }
    }

    /// Plays `other` at the same time. Finishes when both have.
    fn mix<T: Source>(self, other: T) -> Mix<Self, T> {
        Mix { a: Some(self), b: Some(other), scratch: [[0.0; 2]; CHUNK] }
    }

    /// Plays `next` after this source finishes.
    fn then<T: Source>(self, next: T) -> Then<Self, T> {
        Then { first: Some(self), second: next }
    }

    /// Starts after `seconds` of silence.
    fn delay(self, seconds: f32) -> Delay<Self> {
        Delay { inner: self, remaining: seconds.max(0.0) }
    }

    /// Plays the source `times` times (`0` = forever), with `gap` seconds of silence between.
    fn repeat(self, times: u32, gap: f32) -> Repeat<Self>
    where
        Self: Clone,
    {
        Repeat { current: self.clone(), template: self, times, played: 0, gap, gap_left: 0.0 }
    }

    /// One-pole low-pass filter at `cutoff` Hz. Softens edges and removes buzz.
    fn lowpass(self, cutoff: f32) -> Filter<Self> {
        Filter { inner: self, cutoff, high: false, state: [0.0; 2] }
    }

    /// One-pole high-pass filter at `cutoff` Hz. Removes slow drift and pressure.
    fn highpass(self, cutoff: f32) -> Filter<Self> {
        Filter { inner: self, cutoff, high: true, state: [0.0; 2] }
    }

    /// Amplitude modulation by a sine at `rate` Hz; `depth` `0.0..=1.0`.
    fn tremolo(self, rate: f32, depth: f32) -> Tremolo<Self> {
        Tremolo { inner: self, rate, depth: depth.clamp(0.0, 1.0), phase: 0.0 }
    }

    /// Multiplies by voice parameter `index` (see [`Voice::set_param`](super::Voice::set_param)),
    /// letting a game drive the level of one layer in real time.
    fn param_gain(self, index: usize) -> ParamGain<Self> {
        ParamGain { inner: self, index: index.min(3), last: 0.0 }
    }

    /// Boxes the source, e.g. to store different sources in one collection.
    fn boxed(self) -> Box<dyn Source> {
        Box::new(self)
    }
}

impl<S: Source> SourceExt for S {}

/// See [`SourceExt::gain`].
#[derive(Clone, Debug)]
pub struct Gain<S> {
    inner: S,
    l: f32,
    r: f32,
}

impl<S: Source> Source for Gain<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let s = self.inner.render(out, ctx);
        for f in out.iter_mut() {
            f[0] *= self.l;
            f[1] *= self.r;
        }
        s
    }
}

/// See [`SourceExt::duration`].
#[derive(Clone, Debug)]
pub struct Take<S> {
    inner: S,
    length: f32,
    n: u64,
}

impl<S: Source> Source for Take<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let end = super::synth::frames_for(self.length, ctx.rate);
        let fade = super::synth::frames_for(0.002f32.min(self.length / 2.0), ctx.rate);
        let mut status = self.inner.render(out, ctx);
        for (i, f) in out.iter_mut().enumerate() {
            if self.n >= end {
                out[i..].fill([0.0; 2]);
                status = match status {
                    Status::Finished(k) => Status::Finished(k.min(i)),
                    Status::Playing => Status::Finished(i),
                };
                break;
            }
            let left = end - self.n;
            if left <= fade && fade > 0 {
                let g = (left - 1) as f32 / fade as f32;
                f[0] *= g;
                f[1] *= g;
            }
            self.n += 1;
        }
        status
    }
}

/// See [`SourceExt::envelope`].
#[derive(Clone, Debug)]
pub struct Enveloped<S> {
    inner: S,
    envelope: Envelope,
    n: u64,
}

impl<S: Source> Source for Enveloped<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let dt = ctx.dt();
        let mut status = self.inner.render(out, ctx);
        for (i, f) in out.iter_mut().enumerate() {
            match self.envelope.level(self.n as f32 * dt) {
                Some(g) => {
                    f[0] *= g;
                    f[1] *= g;
                }
                None => {
                    out[i..].fill([0.0; 2]);
                    status = match status {
                        Status::Finished(k) => Status::Finished(k.min(i)),
                        Status::Playing => Status::Finished(i),
                    };
                    break;
                }
            }
            self.n += 1;
        }
        status
    }
}

/// See [`SourceExt::mix`].
#[derive(Debug)]
pub struct Mix<A, B> {
    a: Option<A>,
    b: Option<B>,
    scratch: [Frame; CHUNK],
}

impl<A: Source, B: Source> Source for Mix<A, B> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let mut end = 0;
        match &mut self.a {
            Some(a) => match a.render(out, ctx) {
                Status::Playing => end = out.len(),
                Status::Finished(k) => {
                    end = k;
                    self.a = None;
                }
            },
            None => out.fill([0.0; 2]),
        }
        if let Some(b) = &mut self.b {
            let mut pos = 0;
            let mut finished = false;
            for chunk in out.chunks_mut(CHUNK) {
                let s = &mut self.scratch[..chunk.len()];
                let n = match b.render(s, ctx) {
                    Status::Playing => chunk.len(),
                    Status::Finished(k) => {
                        finished = true;
                        k
                    }
                };
                for (o, v) in chunk.iter_mut().zip(s.iter()) {
                    o[0] += v[0];
                    o[1] += v[1];
                }
                if finished {
                    end = end.max(pos + n);
                    break;
                }
                pos += chunk.len();
            }
            if finished {
                self.b = None;
            } else {
                end = out.len();
            }
        }
        if self.a.is_none() && self.b.is_none() { Status::Finished(end) } else { Status::Playing }
    }
}

/// See [`SourceExt::then`].
#[derive(Clone, Debug)]
pub struct Then<A, B> {
    first: Option<A>,
    second: B,
}

impl<A: Source, B: Source> Source for Then<A, B> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let Some(first) = &mut self.first else {
            return self.second.render(out, ctx);
        };
        let Status::Finished(end) = first.render(out, ctx) else {
            return Status::Playing;
        };
        self.first = None;
        match self.second.render(&mut out[end..], ctx) {
            Status::Playing => Status::Playing,
            Status::Finished(k) => Status::Finished(end + k),
        }
    }
}

/// See [`SourceExt::delay`].
#[derive(Clone, Debug)]
pub struct Delay<S> {
    inner: S,
    remaining: f32,
}

impl<S: Source> Source for Delay<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        if self.remaining <= 0.0 {
            return self.inner.render(out, ctx);
        }
        let frames = (self.remaining * ctx.rate).ceil() as usize;
        if frames >= out.len() {
            out.fill([0.0; 2]);
            self.remaining -= out.len() as f32 * ctx.dt();
            return Status::Playing;
        }
        out[..frames].fill([0.0; 2]);
        self.remaining = 0.0;
        match self.inner.render(&mut out[frames..], ctx) {
            Status::Playing => Status::Playing,
            Status::Finished(k) => Status::Finished(frames + k),
        }
    }
}

/// See [`SourceExt::repeat`].
#[derive(Clone, Debug)]
pub struct Repeat<S> {
    template: S,
    current: S,
    times: u32,
    played: u32,
    gap: f32,
    gap_left: f32,
}

impl<S: Source + Clone> Source for Repeat<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let mut pos = 0;
        while pos < out.len() {
            if self.gap_left > 0.0 {
                let frames = ((self.gap_left * ctx.rate).ceil() as usize).min(out.len() - pos);
                out[pos..pos + frames].fill([0.0; 2]);
                self.gap_left -= frames as f32 * ctx.dt();
                pos += frames;
                continue;
            }
            let rest = &mut out[pos..];
            let Status::Finished(end) = self.current.render(rest, ctx) else {
                return Status::Playing;
            };
            self.played += 1;
            if self.times != 0 && self.played >= self.times {
                return Status::Finished(pos + end);
            }
            self.current = self.template.clone();
            self.gap_left = self.gap;
            if end == 0 && (self.gap.is_nan() || self.gap <= 0.0) {
                // A source that produces nothing would loop forever within one block.
                out[pos..].fill([0.0; 2]);
                return Status::Finished(pos);
            }
            pos += end;
        }
        Status::Playing
    }
}

/// See [`SourceExt::lowpass`] and [`SourceExt::highpass`].
#[derive(Clone, Debug)]
pub struct Filter<S> {
    inner: S,
    cutoff: f32,
    high: bool,
    state: [f32; 2],
}

impl<S: Source> Source for Filter<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let s = self.inner.render(out, ctx);
        let a = 1.0 - (-TAU * self.cutoff / ctx.rate).exp();
        for f in out.iter_mut() {
            for c in 0..2 {
                self.state[c] += a * (f[c] - self.state[c]);
                f[c] = if self.high { f[c] - self.state[c] } else { self.state[c] };
            }
        }
        s
    }
}

/// See [`SourceExt::tremolo`].
#[derive(Clone, Debug)]
pub struct Tremolo<S> {
    inner: S,
    rate: f32,
    depth: f32,
    phase: f32,
}

impl<S: Source> Source for Tremolo<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let s = self.inner.render(out, ctx);
        let inc = self.rate / ctx.rate;
        for f in out.iter_mut() {
            let g = 1.0 - self.depth * 0.5 * (1.0 - (self.phase * TAU).cos());
            f[0] *= g;
            f[1] *= g;
            self.phase = super::synth::wrap_phase(self.phase + inc);
        }
        s
    }
}

/// See [`SourceExt::param_gain`].
#[derive(Clone, Debug)]
pub struct ParamGain<S> {
    inner: S,
    index: usize,
    last: f32,
}

impl<S: Source> Source for ParamGain<S> {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let s = self.inner.render(out, ctx);
        let target = ctx.params[self.index];
        let n = out.len().max(1) as f32;
        for (i, f) in out.iter_mut().enumerate() {
            let g = self.last + (target - self.last) * (i + 1) as f32 / n;
            f[0] *= g;
            f[1] *= g;
        }
        self.last = target;
        s
    }
}

/// Any number of sources played together, e.g. built in a loop.
#[derive(Default)]
pub struct Layer {
    sources: Vec<Box<dyn Source>>,
    scratch: Vec<Frame>,
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layer").field("sources", &self.sources.len()).finish()
    }
}

impl Layer {
    /// An empty layer.
    pub fn new() -> Layer {
        Layer { sources: Vec::new(), scratch: vec![[0.0; 2]; CHUNK] }
    }

    /// Adds a source.
    pub fn with(mut self, source: impl Source) -> Layer {
        self.sources.push(Box::new(source));
        self
    }

    /// Adds a source in place.
    pub fn push(&mut self, source: impl Source) {
        self.sources.push(Box::new(source));
    }
}

impl Source for Layer {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        out.fill([0.0; 2]);
        if self.scratch.len() < CHUNK {
            self.scratch.resize(CHUNK, [0.0; 2]);
        }
        let mut end = 0;
        let mut i = 0;
        while i < self.sources.len() {
            let mut finished = false;
            let mut pos = 0;
            for chunk in out.chunks_mut(CHUNK) {
                let s = &mut self.scratch[..chunk.len()];
                let n = match self.sources[i].render(s, ctx) {
                    Status::Playing => chunk.len(),
                    Status::Finished(k) => {
                        finished = true;
                        k
                    }
                };
                for (o, v) in chunk.iter_mut().zip(s.iter()) {
                    o[0] += v[0];
                    o[1] += v[1];
                }
                if finished {
                    end = end.max(pos + n);
                    break;
                }
                pos += chunk.len();
            }
            if finished {
                self.sources.swap_remove(i);
            } else {
                i += 1;
            }
        }
        if self.sources.is_empty() { Status::Finished(end) } else { Status::Playing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::synth::{constant, sine};
    use crate::haptics::{render_offline, rms};

    #[test]
    fn duration_and_then() {
        let s = constant(1.0).duration(0.01).then(constant(0.5).duration(0.01));
        let out = render_offline(s, 1000, 1.0);
        assert_eq!(out.len(), 20);
        assert_eq!(out[5], [1.0, 1.0]);
        assert_eq!(out[15], [0.5, 0.5]);
        // Silence in a sequence keeps its length.
        let gap =
            crate::haptics::synth::silence().duration(0.01).then(constant(1.0).duration(0.01));
        let out = render_offline(gap, 1000, 1.0);
        assert_eq!(out.len(), 20);
        assert_eq!(out[9], [0.0, 0.0]);
        assert_eq!(out[10], [1.0, 1.0]);
    }

    #[test]
    fn delay_shifts() {
        let out = render_offline(constant(1.0).duration(0.005).delay(0.01), 1000, 1.0);
        assert_eq!(out.len(), 15);
        assert_eq!(out[9], [0.0, 0.0]);
        assert_eq!(out[10], [1.0, 1.0]);
    }

    #[test]
    fn repeat_counts() {
        let s = constant(1.0).duration(0.003).repeat(3, 0.002);
        let out = render_offline(s, 1000, 1.0);
        let on = out.iter().filter(|f| f[0] > 0.0).count();
        // Each 3-frame burst ends in a 2-frame fade to zero.
        assert_eq!(on, 6);
        assert_eq!(out.len(), 13);
        assert_eq!(out[3], [0.0, 0.0]);
        assert_eq!(out[5], [1.0, 1.0]);
    }

    #[test]
    fn mix_finishes_when_both_do() {
        let s = constant(0.25).duration(0.01).mix(constant(0.5).duration(0.02));
        let out = render_offline(s, 1000, 1.0);
        assert_eq!(out.len(), 20);
        assert_eq!(out[5], [0.75, 0.75]);
        assert_eq!(out[15], [0.5, 0.5]);
    }

    #[test]
    fn pan_and_stereo() {
        let out = render_offline(constant(1.0).pan(-1.0).duration(0.01), 1000, 1.0);
        assert_eq!(out[0], [1.0, 0.0]);
        let out = render_offline(constant(1.0).stereo(0.2, 0.4).duration(0.01), 1000, 1.0);
        assert_eq!(out[0], [0.2, 0.4]);
    }

    #[test]
    fn filters_attenuate() {
        let hi = render_offline(sine(1000.0).lowpass(50.0).duration(1.0), 48000, 1.0);
        assert!(rms(&hi[4800..])[0] < 0.05);
        let lo = render_offline(sine(5.0).highpass(200.0).duration(1.0), 48000, 1.0);
        assert!(rms(&lo[4800..])[0] < 0.05);
        let pass = render_offline(sine(60.0).lowpass(1000.0).duration(1.0), 48000, 1.0);
        assert!(rms(&pass[4800..])[0] > 0.65);
    }

    #[test]
    fn layer_sums() {
        let l = Layer::new().with(constant(0.1).duration(0.01)).with(constant(0.2).duration(0.02));
        let out = render_offline(l, 1000, 1.0);
        assert!((out[5][0] - 0.3).abs() < 1e-6);
        assert!((out[15][0] - 0.2).abs() < 1e-6);
        assert_eq!(out.len(), 20);
    }
}
