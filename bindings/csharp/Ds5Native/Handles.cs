using System;
using System.Runtime.InteropServices;

namespace Ds5Native;

// One SafeHandle per C handle type. Each frees exactly once, and P/Invoke calls hold a
// reference for their duration, so a handle cannot be freed while a call is using it.

internal sealed class ControllerHandle : SafeHandle
{
    public ControllerHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_controller_free(handle); return true; }
}

internal sealed class HubHandle : SafeHandle
{
    public HubHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_hub_free(handle); return true; }
}

internal sealed class HapticsHandle : SafeHandle
{
    public HapticsHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_haptics_free(handle); return true; }
}

internal sealed class VoiceHandle : SafeHandle
{
    public VoiceHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_voice_free(handle); return true; }
}

internal sealed class EngineHandle : SafeHandle
{
    public EngineHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_engine_free(handle); return true; }
}

internal sealed class SessionHandle : SafeHandle
{
    public SessionHandle() : base(0, true) { }
    public override bool IsInvalid => handle == 0;
    protected override bool ReleaseHandle() { Native.ds5_session_free(handle); return true; }
}
