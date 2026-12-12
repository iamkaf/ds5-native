using System;
using System.Runtime.InteropServices;

namespace Ds5Native;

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
    public nint Controller;
}

internal static unsafe partial class Native
{
    private const string Lib = "ds5native";

    [LibraryImport(Lib)] internal static partial uint ds5_version();
    [LibraryImport(Lib)] internal static partial nint ds5_last_error();

    [LibraryImport(Lib)] internal static partial Status ds5_trigger_encode(in NativeTriggerEffect effect, byte* output);

    // Haptics, voices, engine.
    [LibraryImport(Lib)] internal static partial nint ds5_haptics_with_ducking(HapticsHandle h, int priority, float amount, float attack, float release);
    [LibraryImport(Lib)] internal static partial Status ds5_haptics_play_effect(HapticsHandle h, uint effect, float* args, nuint nargs, out nint voice);
    [LibraryImport(Lib)] internal static partial Status ds5_haptics_play_tone(HapticsHandle h, in NativeTone tone, out nint voice);
    [LibraryImport(Lib)] internal static partial Status ds5_haptics_play_pcm(HapticsHandle h, float* frames, nuint frameCount, uint rate, int loop, out nint voice);
    [LibraryImport(Lib)] internal static partial Status ds5_haptics_play_wav(HapticsHandle h, byte* data, nuint len, int loop, out nint voice);
    [LibraryImport(Lib)] internal static partial void ds5_haptics_stop_all(HapticsHandle h);
    [LibraryImport(Lib)] internal static partial void ds5_haptics_set_master_gain(HapticsHandle h, float gain);
    [LibraryImport(Lib)] internal static partial nuint ds5_haptics_active_voices(HapticsHandle h);
    [LibraryImport(Lib)] internal static partial void ds5_haptics_free(nint h);

    [LibraryImport(Lib)] internal static partial void ds5_voice_set_gain(VoiceHandle v, float gain);
    [LibraryImport(Lib)] internal static partial void ds5_voice_set_pan(VoiceHandle v, float pan);
    [LibraryImport(Lib)] internal static partial void ds5_voice_set_priority(VoiceHandle v, int priority);
    [LibraryImport(Lib)] internal static partial void ds5_voice_set_ducking(VoiceHandle v, float amount, float attack, float release);
    [LibraryImport(Lib)] internal static partial void ds5_voice_set_param(VoiceHandle v, uint index, float value);
    [LibraryImport(Lib)] internal static partial void ds5_voice_stop(VoiceHandle v, float fadeSeconds);
    [LibraryImport(Lib)] internal static partial int ds5_voice_is_playing(VoiceHandle v);
    [LibraryImport(Lib)] internal static partial void ds5_voice_free(nint v);

    [LibraryImport(Lib)] internal static partial nint ds5_engine_new();
    [LibraryImport(Lib)] internal static partial nint ds5_engine_haptics(EngineHandle e);
    [LibraryImport(Lib)] internal static partial int ds5_engine_render(EngineHandle e, float* frames, nuint frameCount, float rate);
    [LibraryImport(Lib)] internal static partial void ds5_engine_free(nint e);

    // Session.
    [LibraryImport(Lib)] internal static partial nint ds5_session_new(uint transport);
    [LibraryImport(Lib)] internal static partial void ds5_session_free(nint s);
    [LibraryImport(Lib)] internal static partial void ds5_session_handle_feature(SessionHandle s, byte* report, nuint len);
    [LibraryImport(Lib)] internal static partial Status ds5_session_handle_input(SessionHandle s, byte* report, nuint len);
    [LibraryImport(Lib)] internal static partial void ds5_session_input(SessionHandle s, out NativeInput output);
    [LibraryImport(Lib)] internal static partial int ds5_session_tick(SessionHandle s);
    [LibraryImport(Lib)] internal static partial int ds5_session_wants_tick(SessionHandle s);
    [LibraryImport(Lib)] internal static partial nuint ds5_session_poll(SessionHandle s, byte* output, nuint cap);
    [LibraryImport(Lib)] internal static partial nint ds5_session_haptics(SessionHandle s);
    [LibraryImport(Lib)] internal static partial void ds5_session_set_lightbar(SessionHandle s, byte r, byte g, byte b);
    [LibraryImport(Lib)] internal static partial void ds5_session_set_player_leds(SessionHandle s, byte mask, int instant);
    [LibraryImport(Lib)] internal static partial void ds5_session_set_mute_led(SessionHandle s, byte mode);
    [LibraryImport(Lib)] internal static partial void ds5_session_set_rumble(SessionHandle s, byte low, byte high);
    [LibraryImport(Lib)] internal static partial Status ds5_session_set_trigger(SessionHandle s, uint which, in NativeTriggerEffect effect);
    [LibraryImport(Lib)] internal static partial void ds5_session_set_audio(SessionHandle s, in NativeAudioConfig audio);

    // Controllers and hub.
    [LibraryImport(Lib)] internal static partial Status ds5_controller_open_first(out nint c);
    [LibraryImport(Lib)] internal static partial Status ds5_controller_open_first_grabbed(out nint c);
    [LibraryImport(Lib)] internal static partial void ds5_controller_free(nint c);
    [LibraryImport(Lib)] internal static partial int ds5_controller_is_connected(ControllerHandle c);
    [LibraryImport(Lib)] internal static partial int ds5_controller_same_as(ControllerHandle a, ControllerHandle b);
    [LibraryImport(Lib)] internal static partial Status ds5_controller_info(ControllerHandle c, out NativeInfo info);
    [LibraryImport(Lib)] internal static partial void ds5_controller_input(ControllerHandle c, out NativeInput output);
    [LibraryImport(Lib)] internal static partial nuint ds5_controller_read_inputs(ControllerHandle c, ref ulong cursor, NativeInput* output, nuint cap);
    [LibraryImport(Lib)] internal static partial void ds5_controller_set_lightbar(ControllerHandle c, byte r, byte g, byte b);
    [LibraryImport(Lib)] internal static partial void ds5_controller_set_player_leds(ControllerHandle c, byte mask, int instant);
    [LibraryImport(Lib)] internal static partial void ds5_controller_set_mute_led(ControllerHandle c, byte mode);
    [LibraryImport(Lib)] internal static partial void ds5_controller_set_rumble(ControllerHandle c, byte low, byte high);
    [LibraryImport(Lib)] internal static partial Status ds5_controller_set_trigger(ControllerHandle c, uint which, in NativeTriggerEffect effect);
    [LibraryImport(Lib)] internal static partial void ds5_controller_set_audio(ControllerHandle c, in NativeAudioConfig audio);
    [LibraryImport(Lib)] internal static partial void ds5_audio_config_default(out NativeAudioConfig config);
    [LibraryImport(Lib)] internal static partial nint ds5_controller_haptics(ControllerHandle c);
    [LibraryImport(Lib)] internal static partial nint ds5_controller_speaker(ControllerHandle c);
    [LibraryImport(Lib)] internal static partial void ds5_controller_mic_start(ControllerHandle c);
    [LibraryImport(Lib)] internal static partial void ds5_controller_mic_stop(ControllerHandle c);
    [LibraryImport(Lib)] internal static partial nuint ds5_controller_mic_read(ControllerHandle c, float* output, nuint cap);

    [LibraryImport(Lib)] internal static partial Status ds5_hub_new(out nint h);
    [LibraryImport(Lib)] internal static partial void ds5_hub_free(nint h);
    [LibraryImport(Lib)] internal static partial int ds5_hub_poll_event(HubHandle h, out NativeHubEvent evt);
    [LibraryImport(Lib)] internal static partial nuint ds5_hub_connected(HubHandle h, nint* output, nuint cap);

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
        nint p = ds5_last_error();
        return p == 0 ? string.Empty : Marshal.PtrToStringUTF8(p) ?? string.Empty;
    }

    internal static T Wrap<T>(nint raw) where T : SafeHandle, new()
    {
        var handle = new T();
        Marshal.InitHandle(handle, raw);
        return handle;
    }
}
