using System;
using System.Runtime.InteropServices;
using static System.Runtime.InteropServices.CallingConvention;

namespace Ds5Native
{
    /// <summary>Status codes returned by the native library (<c>ds5_status</c>).</summary>
    public enum Status
    {
        Ok = 0,
        NotFound = 1,
        Permission = 2,
        Io = 3,
        InvalidArgument = 4,
        Unsupported = 5,
        Internal = 6,
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeTouch
    {
        public byte Active;
        public byte Id;
        public ushort X;
        public ushort Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal unsafe struct NativeInput
    {
        public byte LeftX, LeftY, RightX, RightY;
        public byte L2, R2;
        public byte Counter;
        public byte Full;
        public uint Buttons;
        public fixed short GyroRaw[3];
        public fixed short AccelRaw[3];
        public fixed float GyroDps[3];
        public fixed float AccelG[3];
        public uint SensorTimestamp;
        public NativeTouch Touch0;
        public NativeTouch Touch1;
        public byte BatteryPercent;
        public byte ChargeState;
        public byte Headphones;
        public byte ExternalMic;
        public byte MicMuted;
        public fixed byte TriggerStatus[2];
        public byte Reserved;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal unsafe struct NativeTriggerEffect
    {
        public uint Mode;
        public fixed byte P[6];
        public fixed byte Zones[10];
        public fixed byte Raw[11];
        public byte Reserved;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeAudioConfig
    {
        public byte Output;
        public byte MicInput;
        public byte HeadphoneVolume;
        public byte SpeakerVolume;
        public byte MicVolume;
        public byte SpeakerPreamp;
        public byte MicMuted;
        public byte Reserved;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeTone
    {
        public uint Wave;
        public float FreqStart;
        public float FreqEnd;
        public float Attack;
        public float Hold;
        public float Decay;
        public float Gain;
        public float Pan;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal unsafe struct NativeInfo
    {
        public uint Transport;
        public uint Model;
        public fixed byte Mac[6];
        public byte HasMac;
        public byte Reserved;
        public ushort Firmware;
        public uint HapticsPath;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeHubEvent
    {
        public uint Kind;
        public uint PermissionDenied;
        public IntPtr Controller;
    }

    // Plain [DllImport] with Cdecl, blittable parameters and no generics, so it works under both
    // Mono and IL2CPP. size_t is UIntPtr; handles are SafeHandles or raw IntPtr.
    internal static unsafe class Native
    {
        private const string Lib = "ds5native";

        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern uint ds5_version();
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_last_error();

        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_trigger_encode(NativeTriggerEffect* effect, byte* output);

        // Haptics, voices, engine.
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_haptics_with_ducking(HapticsHandle h, int priority, float amount, float attack, float release);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_haptics_play_effect(HapticsHandle h, uint effect, float* args, UIntPtr nargs, out IntPtr voice);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_haptics_play_tone(HapticsHandle h, NativeTone* tone, out IntPtr voice);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_haptics_play_pcm(HapticsHandle h, float* frames, UIntPtr frameCount, uint rate, int loop, out IntPtr voice);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_haptics_play_wav(HapticsHandle h, byte* data, UIntPtr len, int loop, out IntPtr voice);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_haptics_stop_all(HapticsHandle h);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_haptics_set_master_gain(HapticsHandle h, float gain);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern UIntPtr ds5_haptics_active_voices(HapticsHandle h);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_haptics_free(IntPtr h);

        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_set_gain(VoiceHandle v, float gain);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_set_pan(VoiceHandle v, float pan);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_set_priority(VoiceHandle v, int priority);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_set_ducking(VoiceHandle v, float amount, float attack, float release);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_set_param(VoiceHandle v, uint index, float value);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_stop(VoiceHandle v, float fadeSeconds);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_voice_is_playing(VoiceHandle v);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_voice_free(IntPtr v);

        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_engine_new();
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_engine_haptics(EngineHandle e);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_engine_render(EngineHandle e, float* frames, UIntPtr frameCount, float rate);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_engine_free(IntPtr e);

        // Session.
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_session_new(uint transport);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_free(IntPtr s);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_handle_feature(SessionHandle s, byte* report, UIntPtr len);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_session_handle_input(SessionHandle s, byte* report, UIntPtr len);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_input(SessionHandle s, NativeInput* output);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_session_tick(SessionHandle s);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_session_wants_tick(SessionHandle s);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern UIntPtr ds5_session_poll(SessionHandle s, byte* output, UIntPtr cap);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_session_haptics(SessionHandle s);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_set_lightbar(SessionHandle s, byte r, byte g, byte b);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_set_player_leds(SessionHandle s, byte mask, int instant);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_set_mute_led(SessionHandle s, byte mode);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_set_rumble(SessionHandle s, byte low, byte high);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_session_set_trigger(SessionHandle s, uint which, NativeTriggerEffect* effect);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_session_set_audio(SessionHandle s, NativeAudioConfig* audio);

        // Controllers and hub.
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_controller_open_first(out IntPtr c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_controller_open_first_grabbed(out IntPtr c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_free(IntPtr c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_controller_is_connected(ControllerHandle c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_controller_same_as(ControllerHandle a, ControllerHandle b);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_controller_info(ControllerHandle c, NativeInfo* info);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_input(ControllerHandle c, NativeInput* output);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern UIntPtr ds5_controller_read_inputs(ControllerHandle c, ulong* cursor, NativeInput* output, UIntPtr cap);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_set_lightbar(ControllerHandle c, byte r, byte g, byte b);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_set_player_leds(ControllerHandle c, byte mask, int instant);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_set_mute_led(ControllerHandle c, byte mode);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_set_rumble(ControllerHandle c, byte low, byte high);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_controller_set_trigger(ControllerHandle c, uint which, NativeTriggerEffect* effect);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_set_audio(ControllerHandle c, NativeAudioConfig* audio);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_audio_config_default(NativeAudioConfig* config);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_controller_haptics(ControllerHandle c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern IntPtr ds5_controller_speaker(ControllerHandle c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_mic_start(ControllerHandle c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_controller_mic_stop(ControllerHandle c);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern UIntPtr ds5_controller_mic_read(ControllerHandle c, float* output, UIntPtr cap);

        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern Status ds5_hub_new(out IntPtr h);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern void ds5_hub_free(IntPtr h);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern int ds5_hub_poll_event(HubHandle h, NativeHubEvent* evt);
        [DllImport(Lib, CallingConvention = Cdecl)] internal static extern UIntPtr ds5_hub_connected(HubHandle h, IntPtr* output, UIntPtr cap);

        /// <summary>Throws <see cref="Ds5Exception"/> when <paramref name="status"/> is not OK.</summary>
        internal static void Check(Status status)
        {
            if (status != Status.Ok)
            {
                throw new Ds5Exception(status, LastError());
            }
        }

        internal static string LastError()
        {
            IntPtr p = ds5_last_error();
            return p == IntPtr.Zero ? string.Empty : Marshal.PtrToStringUTF8(p) ?? string.Empty;
        }

        internal static T Wrap<T>(IntPtr raw) where T : Ds5Handle, new()
        {
            var handle = new T();
            handle.Init(raw);
            return handle;
        }
    }
}
