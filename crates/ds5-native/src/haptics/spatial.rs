//! Spatialization: turn a world position into grip pan and distance gain.
//!
//! The two actuators give one axis of direction, left and right. Something to the player's
//! right is felt more in the right grip, and distant events are felt less.
//!
//! ```
//! use ds5_native::haptics::spatial::Spatial;
//!
//! let s = Spatial::from_positions(
//!     [0.0, 0.0, 0.0],  // listener
//!     [1.0, 0.0, 0.0],  // listener's right vector
//!     [10.0, 0.0, 0.0], // explosion, 10 m to the right
//!     5.0,              // full strength within 5 m
//!     60.0,             // inaudible past 60 m
//! );
//! assert!(s.pan > 0.9);
//! assert!(s.gain < 1.0 && s.gain > 0.0);
//! ```

use super::Voice;

/// Pan and gain for one source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spatial {
    /// `-1.0` left grip only, `1.0` right grip only.
    pub pan: f32,
    /// Distance attenuation, `0.0..=1.0`.
    pub gain: f32,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Spatial {
    /// Pan from a direction: `azimuth` in radians, `0` ahead, positive to the right.
    pub fn from_azimuth(azimuth: f32) -> Spatial {
        Spatial { pan: azimuth.sin(), gain: 1.0 }
    }

    /// Computes pan and gain for a source at `source` heard from `listener`.
    ///
    /// `right` is the listener's right-hand direction (any length). Within `near` the source is
    /// at full strength; it fades with inverse distance and reaches zero at `far`.
    pub fn from_positions(
        listener: [f32; 3],
        right: [f32; 3],
        source: [f32; 3],
        near: f32,
        far: f32,
    ) -> Spatial {
        let d = sub(source, listener);
        let dist = dot(d, d).sqrt();
        let right_len = dot(right, right).sqrt();
        let pan = if dist > 1e-6 && right_len > 1e-6 {
            (dot(d, right) / (dist * right_len)).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        Spatial { pan, gain: distance_gain(dist, near, far) }
    }

    /// Applies the result to a playing voice.
    pub fn apply(&self, voice: &Voice) {
        voice.set_pan(self.pan);
        voice.set_gain(self.gain);
    }
}

/// Inverse-distance attenuation that is `1.0` up to `near` and reaches `0.0` at `far`.
pub fn distance_gain(distance: f32, near: f32, far: f32) -> f32 {
    let near = near.max(1e-3);
    if distance <= near {
        return 1.0;
    }
    if distance >= far {
        return 0.0;
    }
    let inv = near / distance;
    let edge = near / far;
    ((inv - edge) / (1.0 - edge)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pans_by_side() {
        let left = Spatial::from_positions([0.0; 3], [1.0, 0.0, 0.0], [-3.0, 0.0, 0.0], 1.0, 10.0);
        assert!((left.pan + 1.0).abs() < 1e-6);
        let ahead = Spatial::from_positions([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 5.0], 1.0, 10.0);
        assert!(ahead.pan.abs() < 1e-6);
        assert!((Spatial::from_azimuth(std::f32::consts::FRAC_PI_2).pan - 1.0).abs() < 1e-6);
    }

    #[test]
    fn distance_falls_off() {
        assert_eq!(distance_gain(0.5, 1.0, 10.0), 1.0);
        assert_eq!(distance_gain(10.0, 1.0, 10.0), 0.0);
        let mid = distance_gain(2.0, 1.0, 10.0);
        assert!(mid > 0.4 && mid < 0.6);
        assert!(distance_gain(3.0, 1.0, 10.0) < mid);
    }
}
