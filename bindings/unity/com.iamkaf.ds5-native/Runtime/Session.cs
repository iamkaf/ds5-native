using System;

namespace Ds5Native
{

    /// <summary>
    /// The driver without I/O, for hosts with their own HID layer. You feed it feature and input reports and
    /// send the output reports it produces. Not thread-safe: use one session from one thread at a time.
    /// </summary>
    public sealed class Session : IDisposable
    {
        /// <summary>Microseconds between <see cref="Tick"/> calls while haptics play.</summary>
        public const int TickIntervalMicroseconds = 10667;

        /// <summary>Size of the buffer <see cref="Poll"/> needs.</summary>
        public const int MaxReport = 547;

        private readonly SessionHandle _handle;
        private Haptics _haptics;

        public Session(Transport transport)
        {
            IntPtr raw = Native.ds5_session_new((uint)transport);
            if (raw == IntPtr.Zero)
            {
                throw new Ds5Exception(Status.Internal, "ds5_session_new returned null");
            }
            _handle = Native.Wrap<SessionHandle>(raw);
        }

        /// <summary>Feeds a feature report read right after opening: 0x05 (41 bytes), 0x20 (64) and 0x09 (20).</summary>
        public unsafe void HandleFeature(ReadOnlySpan<byte> report)
        {
            fixed (byte* p = report)
            {
                Native.ds5_session_handle_feature(_handle, p, (UIntPtr)report.Length);
            }
        }

        /// <summary>Feeds an input report, report ID first. Throws for data the library rejects.</summary>
        public unsafe void HandleInput(ReadOnlySpan<byte> report)
        {
            fixed (byte* p = report)
            {
                Native.Check(Native.ds5_session_handle_input(_handle, p, (UIntPtr)report.Length));
            }
        }

        /// <summary>The latest parsed input.</summary>
        public unsafe Input Input
        {
            get
            {
                NativeInput raw;
                Native.ds5_session_input(_handle, &raw);
                return new Input(raw);
            }
        }

        /// <summary>Advances haptics by one tick. Returns true while the host should keep ticking.</summary>
        public bool Tick() => Native.ds5_session_tick(_handle) != 0;

        /// <summary>True if haptics need ticking now.</summary>
        public bool WantsTick => Native.ds5_session_wants_tick(_handle) != 0;

        /// <summary>
        /// Writes the next output report (report ID first) into <paramref name="buffer"/>, which must be at least
        /// <see cref="MaxReport"/> bytes, and returns its length, or 0 when there is nothing to send. Call after
        /// each tick and after output changes.
        /// </summary>
        public unsafe int Poll(Span<byte> buffer)
        {
            if (buffer.Length < MaxReport)
            {
                throw new ArgumentException($"The buffer must be at least {MaxReport} bytes.", nameof(buffer));
            }
            fixed (byte* p = buffer)
            {
                return (int)(ulong)Native.ds5_session_poll(_handle, p, (UIntPtr)buffer.Length);
            }
        }

        /// <summary>The session's haptics. Owned by the session; do not dispose.</summary>
        public Haptics Haptics
        {
            get
            {
                if (_haptics == null)
                {
                    IntPtr raw = Native.ds5_session_haptics(_handle);
                    if (raw == IntPtr.Zero)
                    {
                        throw new Ds5Exception(Status.Internal, "ds5_session_haptics returned null");
                    }
                    _haptics = new Haptics(raw, owned: false);
                }
                return _haptics;
            }
        }

        public void SetLightbar(byte r, byte g, byte b) => Native.ds5_session_set_lightbar(_handle, r, g, b);

        public void SetPlayerLeds(byte mask, bool instant = false) => Native.ds5_session_set_player_leds(_handle, mask, instant ? 1 : 0);

        public void SetMuteLed(MuteLedMode mode) => Native.ds5_session_set_mute_led(_handle, (byte)mode);

        public void SetRumble(byte low, byte high) => Native.ds5_session_set_rumble(_handle, low, high);

        public unsafe void SetTrigger(TriggerSide side, in TriggerEffect effect)
        {
            NativeTriggerEffect native = effect.Block;
            Native.Check(Native.ds5_session_set_trigger(_handle, (uint)side, &native));
        }

        public unsafe void SetAudio(in AudioConfig audio)
        {
            NativeAudioConfig native = audio.ToNative();
            Native.ds5_session_set_audio(_handle, &native);
        }

        public void Dispose()
        {
            if (_haptics != null) _haptics.Release();
            _haptics = null;
            _handle.Dispose();
        }
    }
}
