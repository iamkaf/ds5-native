using System;
using System.Numerics;

namespace Ds5Native;

/// <summary>One finger on the touchpad. X is 0..1919, Y is 0..1079.</summary>
public readonly record struct Touch(bool Active, byte Id, int X, int Y);

public readonly record struct BatteryStatus(int Percent, ChargeState State);

/// <summary>
/// One input report. The layout is the native <c>ds5_input</c>, so a <c>Span&lt;Input&gt;</c> can be filled
/// directly by <see cref="Controller.ReadInputs"/>. A default value is all zeros (sticks read as -1, not centred).
/// </summary>
public readonly struct Input
{
    private readonly NativeInput _raw;

    internal Input(in NativeInput raw) { _raw = raw; }

    /// <summary>Left stick, each axis -1..1. Positive Y is down, as reported by the hardware.</summary>
    public Vector2 LeftStick => new(Axis(_raw.LeftX), Axis(_raw.LeftY));

    /// <summary>Right stick, each axis -1..1. Positive Y is down, as reported by the hardware.</summary>
    public Vector2 RightStick => new(Axis(_raw.RightX), Axis(_raw.RightY));

    /// <summary>Left analog trigger, 0..1.</summary>
    public float L2 => _raw.L2 / 255f;

    /// <summary>Right analog trigger, 0..1.</summary>
    public float R2 => _raw.R2 / 255f;

    public byte L2Raw => _raw.L2;
    public byte R2Raw => _raw.R2;

    /// <summary>Increments with every report.</summary>
    public byte Counter => _raw.Counter;

    /// <summary>False for reduced Bluetooth reports, which carry no motion or touch data.</summary>
    public bool IsFull => _raw.Full != 0;

    public Buttons Buttons => (Buttons)_raw.Buttons;

    public bool IsDown(Buttons button) => (Buttons & button) == button;

    /// <summary>Calibrated angular velocity in degrees per second: pitch, yaw, roll.</summary>
    public unsafe Vector3 GyroDps
    {
        get
        {
            NativeInput r = _raw;
            return new Vector3(r.GyroDps[0], r.GyroDps[1], r.GyroDps[2]);
        }
    }

    /// <summary>Calibrated acceleration in g: x, y, z.</summary>
    public unsafe Vector3 AccelG
    {
        get
        {
            NativeInput r = _raw;
            return new Vector3(r.AccelG[0], r.AccelG[1], r.AccelG[2]);
        }
    }

    /// <summary>Sensor clock, 3 ticks per microsecond, wraps.</summary>
    public uint SensorTimestamp => _raw.SensorTimestamp;

    public Touch Touch0 => ToTouch(_raw.Touch0);
    public Touch Touch1 => ToTouch(_raw.Touch1);

    public Touch GetTouch(int index) => index switch
    {
        0 => Touch0,
        1 => Touch1,
        _ => throw new ArgumentOutOfRangeException(nameof(index)),
    };

    public BatteryStatus Battery => new(Math.Min((int)_raw.BatteryPercent, 100), (ChargeState)_raw.ChargeState);

    public bool Headphones => _raw.Headphones != 0;
    public bool ExternalMic => _raw.ExternalMic != 0;
    public bool MicMuted => _raw.MicMuted != 0;

    /// <summary>Raw right adaptive trigger status byte.</summary>
    public unsafe byte RightTriggerStatus { get { NativeInput r = _raw; return r.TriggerStatus[0]; } }

    /// <summary>Raw left adaptive trigger status byte.</summary>
    public unsafe byte LeftTriggerStatus { get { NativeInput r = _raw; return r.TriggerStatus[1]; } }

    private static float Axis(byte v) => Math.Clamp((v - 128) / 127f, -1f, 1f);

    private static Touch ToTouch(in NativeTouch t) => new(t.Active != 0, t.Id, t.X, t.Y);
}
