using System;

namespace Ds5Native
{
    /// <summary>Two floats. Kept independent of any engine's vector type.</summary>
    public readonly struct Float2
    {
        public readonly float X, Y;
        public Float2(float x, float y) { X = x; Y = y; }
        public override string ToString() => $"({X}, {Y})";
    }

    /// <summary>Three floats. Kept independent of any engine's vector type.</summary>
    public readonly struct Float3
    {
        public readonly float X, Y, Z;
        public Float3(float x, float y, float z) { X = x; Y = y; Z = z; }
        public override string ToString() => $"({X}, {Y}, {Z})";
    }

    /// <summary>An oscillator gliding from <see cref="FreqStart"/> to <see cref="FreqEnd"/>, shaped by attack, hold and decay.</summary>
    public readonly struct Tone
    {
        public readonly Wave Wave;
        public readonly float FreqStart;
        public readonly float FreqEnd;
        public readonly float Attack;
        public readonly float Hold;
        public readonly float Decay;
        public readonly float Gain;
        /// <summary>-1 left .. 1 right.</summary>
        public readonly float Pan;

        public Tone(Wave wave, float freqStart, float freqEnd, float attack, float hold, float decay, float gain, float pan)
        {
            Wave = wave;
            FreqStart = freqStart;
            FreqEnd = freqEnd;
            Attack = attack;
            Hold = hold;
            Decay = decay;
            Gain = gain;
            Pan = pan;
        }

        /// <summary>A steady tone at one frequency, centred by default.</summary>
        public static Tone Steady(Wave wave, float hz, float holdSeconds, float gain = 0.5f, float decaySeconds = 0f, float pan = 0f)
            => new Tone(wave, hz, hz, 0f, holdSeconds, decaySeconds, gain, pan);

        internal NativeTone ToNative() => new NativeTone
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
        public static unsafe AudioConfig Default
        {
            get
            {
                NativeAudioConfig n;
                Native.ds5_audio_config_default(&n);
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

        internal NativeAudioConfig ToNative() => new NativeAudioConfig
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
    public readonly struct DeviceInfo
    {
        public readonly Transport Transport;
        public readonly Model Model;
        /// <summary>The 6-byte Bluetooth address in display order, or null if unknown.</summary>
        public readonly byte[] Mac;
        /// <summary>Update version, for example 0x0630 for 06.30; 0 if unknown.</summary>
        public readonly ushort Firmware;
        public readonly HapticsPath HapticsPath;

        public DeviceInfo(Transport transport, Model model, byte[] mac, ushort firmware, HapticsPath hapticsPath)
        {
            Transport = transport;
            Model = model;
            Mac = mac;
            Firmware = firmware;
            HapticsPath = hapticsPath;
        }

        /// <summary>The address as <c>AA:BB:CC:DD:EE:FF</c>, or null if unknown.</summary>
        public string MacString => Mac == null ? null : BitConverter.ToString(Mac).Replace('-', ':');

        internal static unsafe DeviceInfo From(NativeInfo i)
        {
            byte[] mac = null;
            if (i.HasMac != 0)
            {
                mac = new byte[6];
                for (int k = 0; k < 6; k++)
                {
                    mac[k] = i.Mac[k];
                }
            }
            return new DeviceInfo((Transport)i.Transport, (Model)i.Model, mac, i.Firmware, (HapticsPath)i.HapticsPath);
        }
    }
}
