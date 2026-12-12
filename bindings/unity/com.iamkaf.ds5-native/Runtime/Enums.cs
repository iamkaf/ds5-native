using System;

namespace Ds5Native
{

    [Flags]
    public enum Buttons : uint
    {
        None = 0,
        Square = 1u << 0,
        Cross = 1u << 1,
        Circle = 1u << 2,
        Triangle = 1u << 3,
        L1 = 1u << 4,
        R1 = 1u << 5,
        L2 = 1u << 6,
        R2 = 1u << 7,
        Create = 1u << 8,
        Options = 1u << 9,
        L3 = 1u << 10,
        R3 = 1u << 11,
        PS = 1u << 12,
        Touchpad = 1u << 13,
        Mute = 1u << 14,
        Up = 1u << 15,
        Right = 1u << 16,
        Down = 1u << 17,
        Left = 1u << 18,
        EdgeFnLeft = 1u << 19,
        EdgeFnRight = 1u << 20,
        EdgePaddleLeft = 1u << 21,
        EdgePaddleRight = 1u << 22,
    }

    public enum TriggerSide : uint { Left = 0, Right = 1 }

    public enum TriggerMode : uint
    {
        Off = 0,
        Feedback = 1,
        Weapon = 2,
        Vibration = 3,
        MultiFeedback = 4,
        Slope = 5,
        MultiVibration = 6,
        Bow = 7,
        Galloping = 8,
        Machine = 9,
        Raw = 10,
    }

    public enum Effect : uint
    {
        Footstep = 0,
        Impact = 1,
        Hit = 2,
        Explosion = 3,
        Gunshot = 4,
        AutomaticFire = 5,
        Reload = 6,
        DryFire = 7,
        Rain = 8,
        Wind = 9,
        Thunder = 10,
        Earthquake = 11,
        Engine = 12,
        Road = 13,
        Heartbeat = 14,
        UiTick = 15,
        UiConfirm = 16,
        UiError = 17,
    }

    public enum Surface : uint { Concrete = 0, Wood, Metal, Grass, Gravel, Sand, Snow, Water, Mud, Ice, Glass, Leaves, DrySoil }

    public enum Gun : uint { Pistol = 0, Rifle, Shotgun, Smg, Sniper }

    public enum Foot { Left = 0, Right = 1 }

    public enum Wave : uint { Sine = 0, Square, Triangle, Saw, Noise }

    public enum Transport : uint { Usb = 0, Bluetooth = 1 }

    public enum Model : uint { DualSense = 0, DualSenseEdge = 1 }

    public enum ChargeState : byte { Discharging = 0, Charging = 1, Full = 2, Error = 3, Unknown = 4 }

    public enum HapticsPath : uint { Bluetooth = 0, UsbAudio = 1, RumbleFallback = 2, None = 3 }

    public enum MuteLedMode : byte { Off = 0, On = 1, Pulse = 2 }

    public enum AudioOutput : byte { Headphones = 0, LeftToHeadphones = 1, HeadphonesAndSpeaker = 2, Speaker = 3 }

    public enum MicInput : byte { Auto = 0, Internal = 1, Headset = 2 }

    public enum HubEventKind : uint { Connected = 0, Reconnected = 1, Disconnected = 2, OpenFailed = 3 }
}
