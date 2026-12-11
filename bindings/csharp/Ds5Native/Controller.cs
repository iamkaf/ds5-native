using System;

namespace Ds5Native;

/// <summary>A connected controller. Thread-safe. Dispose to release the native handle.</summary>
public sealed class Controller : IDisposable
{
    private readonly ControllerHandle _handle;
    private readonly object _lock = new();
    private Haptics? _haptics;
    private Haptics? _speaker;

    internal Controller(nint raw)
    {
        _handle = Native.Wrap<ControllerHandle>(raw);
    }

    /// <summary>Opens the first connected controller. Throws <see cref="Ds5Exception"/> with <see cref="Status.NotFound"/> if there is none.</summary>
    public static Controller OpenFirst()
    {
        Native.Check(Native.ds5_controller_open_first(out nint raw));
        return new Controller(raw);
    }

    /// <summary>Like <see cref="OpenFirst"/>, with input grabbed from the desktop (Linux; no effect elsewhere).</summary>
    public static Controller OpenFirstGrabbed()
    {
        Native.Check(Native.ds5_controller_open_first_grabbed(out nint raw));
        return new Controller(raw);
    }

    /// <summary>Opens the first controller, or returns null when none is connected. Other failures still throw.</summary>
    public static Controller? TryOpenFirst()
    {
        Status status = Native.ds5_controller_open_first(out nint raw);
        if (status == Status.NotFound)
        {
            return null;
        }
        Native.Check(status);
        return new Controller(raw);
    }

    public bool IsConnected => Native.ds5_controller_is_connected(_handle) != 0;

    /// <summary>Whether both handles share the same controller in the hub, even after disconnection.</summary>
    public bool SameAs(Controller? other) => other != null && Native.ds5_controller_same_as(_handle, other._handle) != 0;

    public DeviceInfo Info
    {
        get
        {
            Native.Check(Native.ds5_controller_info(_handle, out NativeInfo info));
            return DeviceInfo.From(info);
        }
    }

    /// <summary>The latest input.</summary>
    public Input Input
    {
        get
        {
            Native.ds5_controller_input(_handle, out NativeInput raw);
            return new Input(raw);
        }
    }

    /// <summary>
    /// Copies every report since <paramref name="cursor"/> into <paramref name="reports"/> and returns the count.
    /// Start with a cursor of 0: the first call only sets the cursor to now and returns 0. The cursor is
    /// advanced past what was returned; if more reports are pending than fit, the next call returns the rest.
    /// </summary>
    public unsafe int ReadInputs(ref ulong cursor, Span<Input> reports)
    {
        // Input wraps exactly one NativeInput, so the span can be filled in place.
        Span<NativeInput> native = System.Runtime.InteropServices.MemoryMarshal.Cast<Input, NativeInput>(reports);
        fixed (NativeInput* p = native)
        {
            return (int)Native.ds5_controller_read_inputs(_handle, ref cursor, p, (nuint)native.Length);
        }
    }

    public void SetLightbar(byte r, byte g, byte b) => Native.ds5_controller_set_lightbar(_handle, r, g, b);

    /// <summary>Sets the player LEDs from a 5-bit mask; <paramref name="instant"/> skips the fade.</summary>
    public void SetPlayerLeds(byte mask, bool instant = false) => Native.ds5_controller_set_player_leds(_handle, mask, instant ? 1 : 0);

    public void SetMuteLed(MuteLedMode mode) => Native.ds5_controller_set_mute_led(_handle, (byte)mode);

    /// <summary>Classic rumble motors, 0..255 each.</summary>
    public void SetRumble(byte low, byte high) => Native.ds5_controller_set_rumble(_handle, low, high);

    public void SetTrigger(TriggerSide side, in TriggerEffect effect)
    {
        NativeTriggerEffect native = effect.Block;
        Native.Check(Native.ds5_controller_set_trigger(_handle, (uint)side, in native));
    }

    public void SetAudio(in AudioConfig audio)
    {
        NativeAudioConfig native = audio.ToNative();
        Native.ds5_controller_set_audio(_handle, in native);
    }

    /// <summary>The controller's haptics. Owned by the controller; do not dispose.</summary>
    public Haptics Haptics
    {
        get
        {
            lock (_lock)
            {
                return _haptics ??= Open(Native.ds5_controller_haptics(_handle), "haptics");
            }
        }
    }

    /// <summary>The controller's speaker. Owned by the controller; do not dispose.</summary>
    public Haptics Speaker
    {
        get
        {
            lock (_lock)
            {
                return _speaker ??= Open(Native.ds5_controller_speaker(_handle), "speaker");
            }
        }
    }

    public void MicStart() => Native.ds5_controller_mic_start(_handle);

    public void MicStop() => Native.ds5_controller_mic_stop(_handle);

    /// <summary>Reads captured microphone samples (mono, 48 kHz) into <paramref name="samples"/> and returns the count.</summary>
    public unsafe int MicRead(Span<float> samples)
    {
        fixed (float* p = samples)
        {
            return (int)Native.ds5_controller_mic_read(_handle, p, (nuint)samples.Length);
        }
    }

    private static Haptics Open(nint raw, string what)
    {
        if (raw == 0)
        {
            throw new Ds5Exception(Status.Unsupported, $"The controller has no {what} front end.");
        }
        return new Haptics(raw, owned: false);
    }

    public void Dispose()
    {
        lock (_lock)
        {
            _haptics?.Release();
            _speaker?.Release();
            _haptics = _speaker = null;
        }
        _handle.Dispose();
    }
}
