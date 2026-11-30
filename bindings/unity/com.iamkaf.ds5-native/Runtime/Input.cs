using System;

namespace Ds5Native
{
    /// <summary>One finger on the touchpad. X is 0..1919, Y is 0..1079.</summary>
    public readonly struct Touch
    {
        public readonly bool Active;
        public readonly byte Id;
        public readonly int X;
        public readonly int Y;

        public Touch(bool active, byte id, int x, int y) { Active = active; Id = id; X = x; Y = y; }
    }

    public readonly struct BatteryStatus
    {
        public readonly int Percent;
        public readonly ChargeState State;

        public BatteryStatus(int percent, ChargeState state) { Percent = percent; State = state; }
    }

    /// <summary>
    /// One input report. The layout is the native <c>ds5_input</c>, so an array or span of <c>Input</c> can be
    /// filled directly by <see cref="Controller.ReadInputs(ref ulong, Span{Input})"/>. A default value is all zeros
    /// (sticks read as -1, not centred).
    /// </summary>
    public readonly struct Input
    {
        private readonly NativeInput _raw;

        internal Input(NativeInput raw) { _raw = raw; }

        /// <summary>Left stick, each axis -1..1. Positive Y is down, as reported by the hardware.</summary>
        public Float2 LeftStick => new Float2(Axis(_raw.LeftX), Axis(_raw.LeftY));

        /// <summary>Right stick, each axis -1..1. Positive Y is down, as reported by the hardware.</summary>
        public Float2 RightStick => new Float2(Axis(_raw.RightX), Axis(_raw.RightY));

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
        public unsafe Float3 GyroDps
        {
            get
            {
                NativeInput r = _raw;
                return new Float3(r.GyroDps[0], r.GyroDps[1], r.GyroDps[2]);
            }
        }

        /// <summary>Calibrated acceleration in g: x, y, z.</summary>
        public unsafe Float3 AccelG
        {
            get
            {
                NativeInput r = _raw;
                return new Float3(r.AccelG[0], r.AccelG[1], r.AccelG[2]);
            }
        }

        /// <summary>Sensor clock, 3 ticks per microsecond, wraps.</summary>
        public uint SensorTimestamp => _raw.SensorTimestamp;

        public Touch Touch0 => ToTouch(_raw.Touch0);
        public Touch Touch1 => ToTouch(_raw.Touch1);

        public Touch GetTouch(int index)
        {
            switch (index)
            {
                case 0: return Touch0;
                case 1: return Touch1;
                default: throw new ArgumentOutOfRangeException(nameof(index));
            }
        }

        public BatteryStatus Battery => new BatteryStatus(Math.Min((int)_raw.BatteryPercent, 100), (ChargeState)_raw.ChargeState);

        public bool Headphones => _raw.Headphones != 0;
        public bool ExternalMic => _raw.ExternalMic != 0;
        public bool MicMuted => _raw.MicMuted != 0;

        /// <summary>Raw right adaptive trigger status byte.</summary>
        public unsafe byte RightTriggerStatus { get { NativeInput r = _raw; return r.TriggerStatus[0]; } }

        /// <summary>Raw left adaptive trigger status byte.</summary>
        public unsafe byte LeftTriggerStatus { get { NativeInput r = _raw; return r.TriggerStatus[1]; } }

        private static float Axis(byte v)
        {
            float f = (v - 128) / 127f;
            return f < -1f ? -1f : (f > 1f ? 1f : f);
        }

        private static Touch ToTouch(NativeTouch t) => new Touch(t.Active != 0, t.Id, t.X, t.Y);
    }
}
