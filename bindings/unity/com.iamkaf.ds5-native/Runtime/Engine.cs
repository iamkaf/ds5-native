using System;

namespace Ds5Native
{

    /// <summary>An offline mixer: render haptics into a buffer without a controller (previews, tests, custom outputs).</summary>
    public sealed class Engine : IDisposable
    {
        private readonly EngineHandle _handle;
        private readonly object _lock = new();
        private Haptics _haptics;

        public Engine()
        {
            IntPtr raw = Native.ds5_engine_new();
            if (raw == IntPtr.Zero)
            {
                throw new Ds5Exception(Status.Internal, "ds5_engine_new returned null");
            }
            _handle = Native.Wrap<EngineHandle>(raw);
        }

        /// <summary>The front end for playing into this engine. Owned by the engine; do not dispose.</summary>
        public Haptics Haptics
        {
            get
            {
                lock (_lock)
                {
                    if (_haptics == null)
                    {
                        IntPtr raw = Native.ds5_engine_haptics(_handle);
                        if (raw == IntPtr.Zero)
                        {
                            throw new Ds5Exception(Status.Internal, "ds5_engine_haptics returned null");
                        }
                        _haptics = new Haptics(raw, owned: false);
                    }
                    return _haptics;
                }
            }
        }

        /// <summary>
        /// Renders interleaved stereo frames (left, right) at <paramref name="rate"/> Hz into
        /// <paramref name="frames"/>, whose length must be even. Returns true if anything is still playing.
        /// </summary>
        public unsafe bool Render(Span<float> frames, float rate)
        {
            if (frames.Length % 2 != 0)
            {
                throw new ArgumentException("The buffer holds interleaved stereo frames; its length must be even.", nameof(frames));
            }
            if (!(rate > 0f))
            {
                throw new ArgumentOutOfRangeException(nameof(rate), "The sample rate must be positive.");
            }
            if (frames.IsEmpty)
            {
                return false;
            }
            fixed (float* p = frames)
            {
                return Native.ds5_engine_render(_handle, p, (UIntPtr)(frames.Length / 2), rate) != 0;
            }
        }

        public void Dispose()
        {
            lock (_lock)
            {
                if (_haptics != null) _haptics.Release();
                _haptics = null;
            }
            _handle.Dispose();
        }
    }
}
