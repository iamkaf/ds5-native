using System;
using System.Collections.Generic;

namespace Ds5Native;

/// <summary>
/// An event from <see cref="Hub.PollEvent"/>. <see cref="Controller"/> is owned by the receiver and must be
/// disposed; it is null for <see cref="HubEventKind.OpenFailed"/>.
/// </summary>
public sealed record HubEvent(HubEventKind Kind, Controller? Controller, bool PermissionDenied);

/// <summary>Watches for controllers in the background and reports hotplug. Thread-safe.</summary>
public sealed class Hub : IDisposable
{
    private readonly HubHandle _handle;

    public Hub()
    {
        Native.Check(Native.ds5_hub_new(out nint raw));
        _handle = Native.Wrap<HubHandle>(raw);
    }

    /// <summary>Takes the next event, or returns null if there is none.</summary>
    public HubEvent? PollEvent()
    {
        if (Native.ds5_hub_poll_event(_handle, out NativeHubEvent e) == 0)
        {
            return null;
        }
        Controller? controller = e.Controller == 0 ? null : new Controller(e.Controller);
        return new HubEvent((HubEventKind)e.Kind, controller, e.PermissionDenied != 0);
    }

    /// <summary>A new handle for every currently connected controller. Dispose each one.</summary>
    public unsafe IReadOnlyList<Controller> Connected()
    {
        int capacity = 8;
        while (true)
        {
            var slots = new nint[capacity];
            int count;
            fixed (nint* p = slots)
            {
                count = (int)Native.ds5_hub_connected(_handle, p, (nuint)capacity);
            }
            var list = new List<Controller>(count);
            for (int i = 0; i < count; i++)
            {
                list.Add(new Controller(slots[i]));
            }
            if (count < capacity)
            {
                return list;
            }
            // The buffer may have been too small; release these and try with more room.
            foreach (Controller c in list)
            {
                c.Dispose();
            }
            capacity *= 2;
        }
    }

    public void Dispose() => _handle.Dispose();
}
