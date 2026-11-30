using System;
using UnityEngine;

namespace Ds5Native.Integration
{
    /// <summary>Haptics helpers that take Unity types: positional effects, AudioClips and colors.</summary>
    public static class DualSenseHaptics
    {
        /// <summary>
        /// Computes the pan and gain for a sound source relative to a listener. Pan is the source direction
        /// along the listener's right axis, faded to the centre when the source is closer than
        /// <paramref name="minDistance"/>. Gain is 1 inside <paramref name="minDistance"/>, falls linearly to 0
        /// at <paramref name="maxDistance"/>, and is raised to <paramref name="rolloff"/>.
        /// </summary>
        public static void Spatialize(Vector3 worldPosition, Transform listener, float minDistance, float maxDistance, float rolloff, out float gain, out float pan)
        {
            if (listener == null)
            {
                throw new ArgumentNullException(nameof(listener));
            }
            minDistance = Mathf.Max(0.01f, minDistance);
            maxDistance = Mathf.Max(minDistance + 0.01f, maxDistance);

            Vector3 toSource = worldPosition - listener.position;
            float distance = toSource.magnitude;

            float t = Mathf.Clamp01((distance - minDistance) / (maxDistance - minDistance));
            gain = Mathf.Pow(1f - t, Mathf.Max(0.01f, rolloff));

            if (distance < 1e-4f)
            {
                pan = 0f;
                return;
            }
            float side = Vector3.Dot(toSource / distance, listener.right);
            pan = Mathf.Clamp(side, -1f, 1f) * Mathf.Clamp01(distance / minDistance);
        }

        /// <summary>
        /// Plays a library effect as if it came from <paramref name="worldPosition"/>, heard from
        /// <paramref name="listener"/> (usually the camera or the player). The voice is panned and attenuated
        /// once, when it starts; for a moving source, update it with <see cref="Update"/>. Returns null when
        /// the source is out of range and nothing was played.
        /// </summary>
        public static Voice PlayAt(this Haptics haptics, Effect effect, Vector3 worldPosition, Transform listener,
            float minDistance = 1f, float maxDistance = 30f, float rolloff = 1f, float gain = 1f, params float[] args)
        {
            Spatialize(worldPosition, listener, minDistance, maxDistance, rolloff, out float g, out float pan);
            g *= gain;
            if (g <= 0.001f)
            {
                return null;
            }
            Voice voice = haptics.PlayEffect(effect, args);
            voice.SetGain(Mathf.Clamp01(g));
            voice.SetPan(pan);
            return voice;
        }

        /// <summary>Like <see cref="PlayAt(Haptics, Effect, Vector3, Transform, float, float, float, float, float[])"/>, on the controller's haptics.</summary>
        public static Voice PlayAt(this Controller controller, Effect effect, Vector3 worldPosition, Transform listener,
            float minDistance = 1f, float maxDistance = 30f, float rolloff = 1f, float gain = 1f, params float[] args)
            => controller.Haptics.PlayAt(effect, worldPosition, listener, minDistance, maxDistance, rolloff, gain, args);

        /// <summary>Re-applies pan and gain to a playing voice, for a source or listener that moved.</summary>
        public static void Update(this Voice voice, Vector3 worldPosition, Transform listener,
            float minDistance = 1f, float maxDistance = 30f, float rolloff = 1f, float gain = 1f)
        {
            Spatialize(worldPosition, listener, minDistance, maxDistance, rolloff, out float g, out float pan);
            voice.SetGain(Mathf.Clamp01(g * gain));
            voice.SetPan(pan);
        }

        /// <summary>
        /// Plays an <see cref="AudioClip"/> as haptics. The clip's data must be readable: set its load type to
        /// Decompress On Load and leave "Preload Audio Data" on. Mono clips play on both sides; stereo clips map to
        /// left and right; clips with four or more channels use channels 3 and 4, as the WAV player does.
        /// The data is copied, so the clip can be unloaded afterwards.
        /// </summary>
        public static Voice PlayClip(this Haptics haptics, AudioClip clip, bool loop = false)
        {
            if (clip == null)
            {
                throw new ArgumentNullException(nameof(clip));
            }
            int channels = clip.channels;
            int frames = clip.samples;
            if (frames <= 0 || channels <= 0)
            {
                throw new ArgumentException("The clip has no samples.", nameof(clip));
            }
            var data = new float[frames * channels];
            if (!clip.GetData(data, 0))
            {
                throw new InvalidOperationException("The clip's data is not readable; use Decompress On Load.");
            }
            if (channels == 2)
            {
                return haptics.PlayPcm(data, clip.frequency, loop);
            }
            var stereo = new float[frames * 2];
            int left = channels >= 4 ? 2 : 0;
            int right = channels >= 4 ? 3 : (channels >= 2 ? 1 : 0);
            for (int i = 0; i < frames; i++)
            {
                stereo[i * 2] = data[i * channels + left];
                stereo[i * 2 + 1] = data[i * channels + right];
            }
            return haptics.PlayPcm(stereo, clip.frequency, loop);
        }

        /// <summary>Sets the lightbar from a Unity color. Alpha is ignored.</summary>
        public static void SetLightbar(this Controller controller, Color color)
        {
            controller.SetLightbar(ToByte(color.r), ToByte(color.g), ToByte(color.b));
        }

        /// <summary>Converts a stick or other pair of floats to a <see cref="Vector2"/>. With
        /// <paramref name="yUp"/> the Y axis is flipped so that up is positive, as in Unity.</summary>
        public static Vector2 ToVector2(this Float2 v, bool yUp = true) => new Vector2(v.X, yUp ? -v.Y : v.Y);

        public static Vector3 ToVector3(this Float3 v) => new Vector3(v.X, v.Y, v.Z);

        private static byte ToByte(float v) => (byte)Mathf.RoundToInt(Mathf.Clamp01(v) * 255f);
    }
}
