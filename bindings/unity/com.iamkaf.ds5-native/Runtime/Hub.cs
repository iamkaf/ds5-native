using System;
using System.Collections.Generic;

namespace Ds5Native
{
    /// <summary>
    /// An event from <see cref="Hub.PollEvent"/>. <see cref="Controller"/> is owned by the receiver and must be
    /// disposed; it is null for <see cref="HubEventKind.OpenFailed"/>, where <see cref="Error"/> says why.
    /// </summary>
    public sealed class HubEvent
    {
        public HubEventKind Kind { get; }
        public Controller Controller { get; }
        public bool PermissionDenied { get; }
        /// <summary>The failure text for <see cref="HubEventKind.OpenFailed"/>; empty otherwise.</summary>
        public string Error { get; }

        public HubEvent(HubEventKind kind, Controller controller, bool permissionDenied, string error = "")
        {
            Kind = kind;
            Controller = controller;
            PermissionDenied = permissionDenied;
            Error = error;
        }
    }

    /// <summary>Watches for controllers in the background and reports hotplug. Thread-safe.</summary>
    public sealed class Hub : IDisposable
    {
        private readonly HubHandle _handle;

        public Hub()
        {
            Native.Check(Native.ds5_hub_new(out IntPtr raw));
            _handle = Native.Wrap<HubHandle>(raw);
        }

        /// <summary>Takes the next event, or returns null if there is none.</summary>
        public unsafe HubEvent PollEvent()
        {
            NativeHubEvent e;
            if (Native.ds5_hub_poll_event(_handle, &e) == 0)
            {
                return null;
            }
            Controller controller = e.Controller == IntPtr.Zero ? null : new Controller(e.Controller);
            var kind = (HubEventKind)e.Kind;
            string error = kind == HubEventKind.OpenFailed ? Native.LastError() : string.Empty;
            return new HubEvent(kind, controller, e.PermissionDenied != 0, error);
        }

        /// <summary>A new handle for every currently connected controller. Dispose each one.</summary>
        public unsafe IReadOnlyList<Controller> Connected()
        {
            int capacity = 8;
            while (true)
            {
                var slots = new IntPtr[capacity];
                int count;
                fixed (IntPtr* p = slots)
                {
                    count = (int)Native.ds5_hub_connected(_handle, p, (UIntPtr)capacity);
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
}
