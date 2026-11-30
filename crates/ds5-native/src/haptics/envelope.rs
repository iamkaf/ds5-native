//! Amplitude envelopes.

/// An amplitude envelope: attack, hold, decay to a sustain level, sustain, release.
///
/// Attack and release are linear; decay is exponential, which feels natural for struck and
/// resonant things. A source shaped by an envelope finishes when the envelope ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    /// Rise time from 0 to 1, seconds.
    pub attack: f32,
    /// Time held at 1, seconds.
    pub hold: f32,
    /// Time to fall from 1 to `sustain_level`, seconds.
    pub decay: f32,
    /// Level after the decay, `0.0..=1.0`.
    pub sustain_level: f32,
    /// Time held at the sustain level, seconds. `f32::INFINITY` sustains until stopped.
    pub sustain: f32,
    /// Fall time from the sustain level to 0, seconds.
    pub release: f32,
}

impl Envelope {
    /// A struck envelope: rise over `attack`, then decay exponentially to silence over `decay`.
    pub const fn percussive(attack: f32, decay: f32) -> Envelope {
        Envelope { attack, hold: 0.0, decay, sustain_level: 0.0, sustain: 0.0, release: 0.0 }
    }

    /// Classic ADSR with a fixed sustain time.
    pub const fn adsr(
        attack: f32,
        decay: f32,
        sustain_level: f32,
        sustain: f32,
        release: f32,
    ) -> Envelope {
        Envelope { attack, hold: 0.0, decay, sustain_level, sustain, release }
    }

    /// A flat envelope of `length` seconds with short linear fades at both ends.
    pub const fn gate(length: f32, fade: f32) -> Envelope {
        Envelope {
            attack: fade,
            hold: 0.0,
            decay: 0.0,
            sustain_level: 1.0,
            sustain: length,
            release: fade,
        }
    }

    /// Total length in seconds (infinite if the sustain is).
    pub fn length(&self) -> f32 {
        self.attack + self.hold + self.decay + self.sustain + self.release
    }

    /// Level at `t` seconds, or `None` past the end.
    pub fn level(&self, t: f32) -> Option<f32> {
        let mut t = t.max(0.0);
        if t < self.attack {
            return Some(t / self.attack);
        }
        t -= self.attack;
        if t < self.hold {
            return Some(1.0);
        }
        t -= self.hold;
        if t < self.decay {
            // Exponential approach: reaches 0.1 % of the span at the end of the decay.
            let x = t / self.decay;
            let curve = ((-6.9 * x).exp() - 0.001) / 0.999;
            return Some(self.sustain_level + (1.0 - self.sustain_level) * curve);
        }
        t -= self.decay;
        if t < self.sustain {
            return Some(self.sustain_level);
        }
        t -= self.sustain;
        if t < self.release {
            return Some(self.sustain_level * (1.0 - t / self.release));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percussive_shape() {
        let e = Envelope::percussive(0.01, 0.1);
        assert_eq!(e.level(0.0), Some(0.0));
        assert!((e.level(0.005).unwrap() - 0.5).abs() < 1e-6);
        assert!((e.level(0.01).unwrap() - 1.0).abs() < 1e-6);
        assert!(e.level(0.06).unwrap() < 0.1);
        assert!(e.level(0.1099).unwrap() < 0.01);
        assert_eq!(e.level(0.111), None);
    }

    #[test]
    fn adsr_shape() {
        let e = Envelope::adsr(0.0, 0.1, 0.5, 1.0, 0.2);
        assert!((e.level(0.5).unwrap() - 0.5).abs() < 1e-6);
        assert!((e.level(1.2).unwrap() - 0.25).abs() < 1e-3);
        assert_eq!(e.level(1.31), None);
        assert!((e.length() - 1.3).abs() < 1e-6);
    }

    #[test]
    fn gate_is_flat() {
        let e = Envelope::gate(1.0, 0.01);
        assert_eq!(e.level(0.5), Some(1.0));
        assert_eq!(e.level(1.03), None);
    }
}
