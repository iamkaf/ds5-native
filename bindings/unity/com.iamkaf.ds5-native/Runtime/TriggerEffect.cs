using System;

namespace Ds5Native
{

    /// <summary>
    /// An adaptive trigger effect. Build one with the static factories, then pass it to
    /// <see cref="Controller.SetTrigger"/>. Parameters are validated by the native library when the
    /// effect is applied or <see cref="Encode"/>d, which throws <see cref="Ds5Exception"/>.
    /// </summary>
    public readonly struct TriggerEffect
    {
        private readonly NativeTriggerEffect _raw;

        private TriggerEffect(NativeTriggerEffect raw) { _raw = raw; }

        internal NativeTriggerEffect Block => _raw;

        public TriggerMode Mode => (TriggerMode)_raw.Mode;

        /// <summary>No resistance.</summary>
        public static TriggerEffect Off() => Make(TriggerMode.Off);

        /// <summary>Constant resistance from a start zone. Start 0..9, strength 1..8.</summary>
        public static TriggerEffect Feedback(byte start, byte strength) => Make(TriggerMode.Feedback, start, strength);

        /// <summary>Resistance with a click. Start 2..7, end after start, strength 1..8.</summary>
        public static TriggerEffect Weapon(byte start, byte end, byte strength) => Make(TriggerMode.Weapon, start, end, strength);

        /// <summary>Vibration from a start zone. Start 0..9, amplitude 1..8, frequency in Hz.</summary>
        public static TriggerEffect Vibration(byte start, byte amplitude, byte frequency) => Make(TriggerMode.Vibration, start, amplitude, frequency);

        /// <summary>Per-zone resistance. Ten strengths, each 0..8.</summary>
        public static TriggerEffect MultiFeedback(ReadOnlySpan<byte> zones) => MakeZones(TriggerMode.MultiFeedback, 0, zones);

        /// <summary>Resistance ramping between two strengths over a range of zones.</summary>
        public static TriggerEffect Slope(byte start, byte end, byte startStrength, byte endStrength) => Make(TriggerMode.Slope, start, end, startStrength, endStrength);

        /// <summary>Per-zone vibration. Frequency in Hz, ten amplitudes, each 0..8.</summary>
        public static TriggerEffect MultiVibration(byte frequency, ReadOnlySpan<byte> zones) => MakeZones(TriggerMode.MultiVibration, frequency, zones);

        /// <summary>Bowstring draw and snap.</summary>
        public static TriggerEffect Bow(byte start, byte end, byte strength, byte snapForce) => Make(TriggerMode.Bow, start, end, strength, snapForce);

        /// <summary>Two-beat galloping pulses.</summary>
        public static TriggerEffect Galloping(byte start, byte end, byte firstFoot, byte secondFoot, byte frequency) => Make(TriggerMode.Galloping, start, end, firstFoot, secondFoot, frequency);

        /// <summary>Alternating two-amplitude vibration, like a machine gun.</summary>
        public static TriggerEffect Machine(byte start, byte end, byte amplitudeA, byte amplitudeB, byte frequency, byte period) => Make(TriggerMode.Machine, start, end, amplitudeA, amplitudeB, frequency, period);

        /// <summary>Eleven bytes sent to the controller as they are.</summary>
        public static unsafe TriggerEffect Raw(ReadOnlySpan<byte> block)
        {
            if (block.Length != 11)
            {
                throw new ArgumentException("A raw trigger block is exactly 11 bytes.", nameof(block));
            }
            var e = new NativeTriggerEffect { Mode = (uint)TriggerMode.Raw };
            for (int i = 0; i < 11; i++)
            {
                e.Raw[i] = block[i];
            }
            return new TriggerEffect(e);
        }

        /// <summary>The 11-byte block the controller receives. Throws <see cref="Ds5Exception"/> for invalid parameters.</summary>
        public unsafe byte[] Encode()
        {
            NativeTriggerEffect raw = _raw;
            var output = new byte[11];
            fixed (byte* p = output)
            {
                Native.Check(Native.ds5_trigger_encode(&raw, p));
            }
            return output;
        }

        private static unsafe TriggerEffect Make(TriggerMode mode, byte p0 = 0, byte p1 = 0, byte p2 = 0, byte p3 = 0, byte p4 = 0, byte p5 = 0)
        {
            var e = new NativeTriggerEffect { Mode = (uint)mode };
            e.P[0] = p0;
            e.P[1] = p1;
            e.P[2] = p2;
            e.P[3] = p3;
            e.P[4] = p4;
            e.P[5] = p5;
            return new TriggerEffect(e);
        }

        private static unsafe TriggerEffect MakeZones(TriggerMode mode, byte p0, ReadOnlySpan<byte> zones)
        {
            if (zones.Length != 10)
            {
                throw new ArgumentException("Exactly ten zones are required.", nameof(zones));
            }
            var e = new NativeTriggerEffect { Mode = (uint)mode };
            e.P[0] = p0;
            for (int i = 0; i < 10; i++)
            {
                e.Zones[i] = zones[i];
            }
            return new TriggerEffect(e);
        }

    }
}
