using System;
using System.Runtime.InteropServices;

namespace Ds5Native
{
    // One SafeHandle per C handle type. Each frees exactly once, and P/Invoke calls hold a
    // reference for their duration, so a handle cannot be freed while a call is using it.

    internal abstract class Ds5Handle : SafeHandle
    {
        protected Ds5Handle() : base(IntPtr.Zero, true) { }

        public override bool IsInvalid => handle == IntPtr.Zero;

        internal void Init(IntPtr raw) => SetHandle(raw);
    }

    internal sealed class ControllerHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_controller_free(handle); return true; }
    }

    internal sealed class HubHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_hub_free(handle); return true; }
    }

    internal sealed class HapticsHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_haptics_free(handle); return true; }
    }

    internal sealed class VoiceHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_voice_free(handle); return true; }
    }

    internal sealed class EngineHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_engine_free(handle); return true; }
    }

    internal sealed class SessionHandle : Ds5Handle
    {
        protected override bool ReleaseHandle() { Native.ds5_session_free(handle); return true; }
    }
}
