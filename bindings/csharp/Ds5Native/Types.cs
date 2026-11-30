using System;
using System.Net.NetworkInformation;

namespace Ds5Native;

/// <summary>An oscillator gliding from <see cref="FreqStart"/> to <see cref="FreqEnd"/>, shaped by attack, hold and decay.</summary>
public readonly record struct Tone(
    Wave Wave,
    float FreqStart,
    float FreqEnd,
    float Attack,
    float Hold,
    float Decay,
    float Gain,
    float Pan)
{
    /// <summary>A steady tone at one frequency, centred.</summary>
    public static Tone Steady(Wave wave, float hz, float holdSeconds, float gain = 0.5f, float decaySeconds = 0f, float pan = 0f)
        => new(wave, hz, hz, 0f, holdSeconds, decaySeconds, gain, pan);

    internal NativeTone ToNative() => new()
    {
        Wave = (uint)Wave,
        FreqStart = FreqStart,
        FreqEnd = FreqEnd,
        Attack = Attack,
        Hold = Hold,
        Decay = Decay,
        Gain = Gain,
        Pan = Pan,
    };
}

/// <summary>Audio routing and volumes (<c>ds5_audio_config</c>). Volumes are raw hardware values.</summary>
public struct AudioConfig
{
    public AudioOutput Output;
    public MicInput MicInput;
    /// <summary>0..0x7F.</summary>
    public byte HeadphoneVolume;
    /// <summary>About 0x3D..0x64.</summary>
    public byte SpeakerVolume;
    /// <summary>0..0x40.</summary>
    public byte MicVolume;
    /// <summary>0..7.</summary>
    public byte SpeakerPreamp;
    /// <summary>Mutes the microphone in hardware.</summary>
    public bool MicMuted;

    /// <summary>The library defaults: headphones, automatic mic, normal volumes, unmuted. Start
    /// from these; a zeroed struct means zero volume everywhere.</summary>
    public static AudioConfig Default
    {
        get
        {
            Native.ds5_audio_config_default(out NativeAudioConfig n);
            return new AudioConfig
            {
                Output = (AudioOutput)n.Output,
                MicInput = (MicInput)n.MicInput,
                HeadphoneVolume = n.HeadphoneVolume,
                SpeakerVolume = n.SpeakerVolume,
                MicVolume = n.MicVolume,
                SpeakerPreamp = n.SpeakerPreamp,
                MicMuted = n.MicMuted != 0,
            };
        }
    }

    internal readonly NativeAudioConfig ToNative() => new()
    {
        Output = (byte)Output,
        MicInput = (byte)MicInput,
        HeadphoneVolume = HeadphoneVolume,
        SpeakerVolume = SpeakerVolume,
        MicVolume = MicVolume,
        SpeakerPreamp = SpeakerPreamp,
        MicMuted = (byte)(MicMuted ? 1 : 0),
    };
}

/// <summary>Static facts about a connected controller.</summary>
public readonly record struct DeviceInfo(
    Transport Transport,
    Model Model,
    PhysicalAddress? Mac,
    ushort Firmware,
    HapticsPath HapticsPath)
{
    internal static unsafe DeviceInfo From(in NativeInfo n)
    {
        NativeInfo i = n;
        PhysicalAddress? mac = null;
        if (i.HasMac != 0)
        {
            mac = new PhysicalAddress(new ReadOnlySpan<byte>(i.Mac, 6).ToArray());
        }
        return new DeviceInfo((Transport)i.Transport, (Model)i.Model, mac, i.Firmware, (HapticsPath)i.HapticsPath);
    }
}
