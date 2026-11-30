using System;

namespace Ds5Native
{

    /// <summary>
    /// A playing sound or effect. Disposing the object releases the handle only; it does not stop the sound.
    /// Call <see cref="Stop"/> for that.
    /// </summary>
    public sealed class Voice : IDisposable
    {
        private readonly VoiceHandle _handle;

        internal Voice(IntPtr raw)
        {
            _handle = Native.Wrap<VoiceHandle>(raw);
        }

        /// <summary>Sets the voice gain, 0..1.</summary>
        public void SetGain(float gain) => Native.ds5_voice_set_gain(_handle, gain);

        /// <summary>Sets the pan, -1 (left) to 1 (right).</summary>
        public void SetPan(float pan) => Native.ds5_voice_set_pan(_handle, pan);

        /// <summary>Sets a live parameter, index 0..3. What each index means is listed per effect in the haptics docs.</summary>
        public void SetParam(int index, float value)
        {
            if (index < 0 || index > 3)
            {
                throw new ArgumentOutOfRangeException(nameof(index), "The parameter index is 0..3.");
            }
            Native.ds5_voice_set_param(_handle, (uint)index, value);
        }

        /// <summary>Fades out over <paramref name="fadeSeconds"/> and stops.</summary>
        public void Stop(float fadeSeconds = 0f) => Native.ds5_voice_stop(_handle, fadeSeconds);

        public bool IsPlaying => Native.ds5_voice_is_playing(_handle) != 0;

        public void Dispose() => _handle.Dispose();
    }
}
