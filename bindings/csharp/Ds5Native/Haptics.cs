using System;

namespace Ds5Native;

/// <summary>
/// A mixer front end: a controller's haptics, its speaker, an offline <see cref="Engine"/> or a
/// <see cref="Session"/>. Instances obtained from those properties are owned by their parent; do not
/// dispose them.
/// </summary>
public sealed class Haptics : IDisposable
{
    private readonly HapticsHandle _handle;
    private readonly bool _owned;

    internal Haptics(nint raw, bool owned)
    {
        _handle = Native.Wrap<HapticsHandle>(raw);
        _owned = owned;
    }

    /// <summary>Releases a parent-owned instance. Called by the owner.</summary>
    internal void Release() => _handle.Dispose();

    public void Dispose()
    {
        if (_owned)
        {
            _handle.Dispose();
        }
    }

    /// <summary>Returns a disposable handle to this mixer. Voices start with these settings. Times are in seconds.</summary>
    public Haptics WithDucking(int priority, float amount, float attack, float release)
        => new Haptics(Native.ds5_haptics_with_ducking(_handle, priority, amount, attack, release), owned: true);

    /// <summary>Plays a library effect. Missing arguments use the native defaults. See the per-effect helpers for argument meaning.</summary>
    public unsafe Voice PlayEffect(Effect effect, ReadOnlySpan<float> args = default)
    {
        fixed (float* p = args)
        {
            Native.Check(Native.ds5_haptics_play_effect(_handle, (uint)effect, p, (nuint)args.Length, out nint voice));
            return new Voice(voice);
        }
    }

    public Voice Footstep(Surface surface, Foot foot, float weight = 0.8f)
        => PlayEffect(Effect.Footstep, [(float)surface, (float)foot, weight]);

    public Voice Impact(float strength = 1f) => PlayEffect(Effect.Impact, [strength]);
    public Voice Hit(float strength = 1f) => PlayEffect(Effect.Hit, [strength]);
    public Voice Explosion(float strength = 1f) => PlayEffect(Effect.Explosion, [strength]);
    public Voice Gunshot(Gun gun) => PlayEffect(Effect.Gunshot, [(float)gun]);

    /// <summary>Looping fire. Live parameter 0 is rounds per minute.</summary>
    public Voice AutomaticFire(Gun gun, float roundsPerMinute = 900f) => PlayEffect(Effect.AutomaticFire, [(float)gun, roundsPerMinute]);

    public Voice Reload() => PlayEffect(Effect.Reload);
    public Voice DryFire() => PlayEffect(Effect.DryFire);

    /// <summary>Looping rain. Live parameter 0 scales intensity.</summary>
    public Voice Rain(float intensity = 0.6f) => PlayEffect(Effect.Rain, [intensity]);

    /// <summary>Looping wind. Live parameter 0 scales strength.</summary>
    public Voice Wind(float strength = 0.7f) => PlayEffect(Effect.Wind, [strength]);

    public Voice Thunder() => PlayEffect(Effect.Thunder);

    /// <summary>Looping earthquake. Live parameter 0 scales strength.</summary>
    public Voice Earthquake() => PlayEffect(Effect.Earthquake);

    /// <summary>Looping engine. Live parameter 0 is rpm, live parameter 1 is load 0..1.</summary>
    public Voice Engine(float rpm = 1500f) => PlayEffect(Effect.Engine, [rpm]);

    /// <summary>Looping road surface. Live parameter 0 is speed in m/s.</summary>
    public Voice Road(float speedMetersPerSecond = 15f, float jointSpacingMeters = 3f)
        => PlayEffect(Effect.Road, [speedMetersPerSecond, jointSpacingMeters]);

    /// <summary>Looping heartbeat. Live parameter 0 is beats per minute.</summary>
    public Voice Heartbeat(float beatsPerMinute = 70f) => PlayEffect(Effect.Heartbeat, [beatsPerMinute]);

    public Voice UiTick() => PlayEffect(Effect.UiTick);
    public Voice UiConfirm() => PlayEffect(Effect.UiConfirm);
    public Voice UiError() => PlayEffect(Effect.UiError);

    public Voice PlayTone(in Tone tone)
    {
        NativeTone native = tone.ToNative();
        Native.Check(Native.ds5_haptics_play_tone(_handle, in native, out nint voice));
        return new Voice(voice);
    }

    /// <summary>Plays interleaved stereo float frames (left, right) at <paramref name="rate"/> Hz. The data is copied.</summary>
    public unsafe Voice PlayPcm(ReadOnlySpan<float> interleavedStereo, int rate, bool loop = false)
    {
        if (interleavedStereo.Length == 0 || interleavedStereo.Length % 2 != 0)
        {
            throw new ArgumentException("Provide a non-empty, even number of samples (stereo frames).", nameof(interleavedStereo));
        }
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(rate);
        fixed (float* p = interleavedStereo)
        {
            Native.Check(Native.ds5_haptics_play_pcm(_handle, p, (nuint)(interleavedStereo.Length / 2), (uint)rate, loop ? 1 : 0, out nint voice));
            return new Voice(voice);
        }
    }

    /// <summary>Plays a WAV file from memory (PCM 8/16/24/32-bit or float; 4-channel files use channels 3 and 4).</summary>
    public unsafe Voice PlayWav(ReadOnlySpan<byte> wav, bool loop = false)
    {
        if (wav.IsEmpty)
        {
            throw new ArgumentException("The WAV data is empty.", nameof(wav));
        }
        fixed (byte* p = wav)
        {
            Native.Check(Native.ds5_haptics_play_wav(_handle, p, (nuint)wav.Length, loop ? 1 : 0, out nint voice));
            return new Voice(voice);
        }
    }

    public void StopAll() => Native.ds5_haptics_stop_all(_handle);

    /// <summary>Sets the master gain. The native library has no getter.</summary>
    public void SetMasterGain(float gain) => Native.ds5_haptics_set_master_gain(_handle, gain);

    public int ActiveVoices => (int)Native.ds5_haptics_active_voices(_handle);
}
