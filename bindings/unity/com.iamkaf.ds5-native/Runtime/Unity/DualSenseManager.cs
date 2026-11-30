using System;
using System.Collections.Generic;
using UnityEngine;

namespace Ds5Native.Integration
{
    /// <summary>
    /// Owns a <see cref="Hub"/>, turns its hotplug events into C# events on the main thread and disposes
    /// every native handle when the application ends. Add it to a scene, or just read
    /// <see cref="Instance"/>: it creates a persistent object on first use.
    /// </summary>
    /// <remarks>
    /// Events are raised from <c>Update</c>, so handlers run on the main thread and may use the Unity API.
    /// The controllers in <see cref="Controllers"/> are owned by the manager; do not dispose them.
    /// </remarks>
    [DisallowMultipleComponent]
    [DefaultExecutionOrder(-100)]
    public sealed class DualSenseManager : MonoBehaviour
    {
        private const int MaxEventsPerFrame = 32;

        private static DualSenseManager s_instance;
        private static bool s_quitting;

        private readonly List<Controller> _controllers = new List<Controller>();
        private Hub _hub;

        [SerializeField, Tooltip("Log connections, disconnections and failures to the Unity console.")]
        private bool _logEvents = true;

        /// <summary>The manager, created on first access. Null while the application is quitting.</summary>
        public static DualSenseManager Instance
        {
            get
            {
                if (s_instance == null && !s_quitting)
                {
                    var existing = FindObjectOfType<DualSenseManager>();
                    if (existing != null)
                    {
                        s_instance = existing;
                    }
                    else
                    {
                        var go = new GameObject("DualSenseManager");
                        s_instance = go.AddComponent<DualSenseManager>();
                    }
                }
                return s_instance;
            }
        }

        /// <summary>True if a manager exists, without creating one.</summary>
        public static bool HasInstance => s_instance != null;

        /// <summary>False if the native library could not be loaded or the hub could not start; see <see cref="Error"/>.</summary>
        public bool IsAvailable => _hub != null;

        /// <summary>Why the hub is unavailable, or null.</summary>
        public string Error { get; private set; }

        /// <summary>Every controller seen so far, connected or not. A controller that disconnects stays in
        /// the list and becomes usable again when it reconnects.</summary>
        public IReadOnlyList<Controller> Controllers => _controllers;

        /// <summary>The first controller that is currently connected, or null.</summary>
        public Controller Primary
        {
            get
            {
                for (int i = 0; i < _controllers.Count; i++)
                {
                    if (_controllers[i].IsConnected)
                    {
                        return _controllers[i];
                    }
                }
                return null;
            }
        }

        /// <summary>A controller connected for the first time, or connected again after a disconnect. Controllers
        /// that were already plugged in when the manager started are reported here too.</summary>
        public event Action<Controller> Connected;

        /// <summary>A controller disconnected. The object stays valid and is raised through <see cref="Connected"/> again when it returns.</summary>
        public event Action<Controller> Disconnected;

        /// <summary>A controller was found but could not be opened: the message, and whether the OS denied access
        /// (on Linux, the udev rule is missing).</summary>
        public event Action<string, bool> OpenFailed;

        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.SubsystemRegistration)]
        private static void ResetStatics()
        {
            // Needed when domain reload is disabled for Enter Play Mode.
            s_instance = null;
            s_quitting = false;
        }

        private void Awake()
        {
            if (s_instance != null && s_instance != this)
            {
                Destroy(gameObject);
                return;
            }
            s_instance = this;
            if (transform.parent != null)
            {
                transform.SetParent(null);
            }
            DontDestroyOnLoad(gameObject);

            try
            {
                _hub = new Hub();
            }
            catch (Exception e) when (e is Ds5Exception || e is DllNotFoundException || e is EntryPointNotFoundException || e is BadImageFormatException)
            {
                Error = e.Message;
                Debug.LogError("ds5-native: the controller hub could not start: " + e.Message, this);
            }
        }

        private void Update()
        {
            if (_hub == null)
            {
                return;
            }
            for (int n = 0; n < MaxEventsPerFrame; n++)
            {
                HubEvent e = _hub.PollEvent();
                if (e == null)
                {
                    break;
                }
                Handle(e);
            }
        }

        private void Handle(HubEvent e)
        {
            switch (e.Kind)
            {
                case HubEventKind.Connected:
                case HubEventKind.Reconnected:
                {
                    Controller known = Resolve(e, expectConnected: true);
                    if (known == null)
                    {
                        known = e.Controller;
                        _controllers.Add(known);
                    }
                    else if (!ReferenceEquals(known, e.Controller))
                    {
                        e.Controller.Dispose();
                    }
                    if (_logEvents)
                    {
                        Debug.Log("ds5-native: controller connected" + Describe(known));
                    }
                    Raise(Connected, known);
                    break;
                }
                case HubEventKind.Disconnected:
                {
                    Controller known = Resolve(e, expectConnected: false);
                    if (known == null)
                    {
                        known = e.Controller;
                        _controllers.Add(known);
                    }
                    else if (!ReferenceEquals(known, e.Controller))
                    {
                        e.Controller.Dispose();
                    }
                    if (_logEvents)
                    {
                        Debug.Log("ds5-native: controller disconnected");
                    }
                    Raise(Disconnected, known);
                    break;
                }
                case HubEventKind.OpenFailed:
                {
                    string message = e.Error;
                    if (_logEvents)
                    {
                        Debug.LogWarning("ds5-native: could not open a controller: " + message);
                    }
                    try
                    {
                        OpenFailed?.Invoke(message, e.PermissionDenied);
                    }
                    catch (Exception ex)
                    {
                        Debug.LogException(ex, this);
                    }
                    break;
                }
            }
        }

        // The hub hands out a new handle for every event, all referring to the same device. Find the
        // controller we already track: by Bluetooth address when there is one, otherwise by connection
        // state (exact when a single controller is attached, the common case).
        private Controller Resolve(HubEvent e, bool expectConnected)
        {
            if (e.Controller == null || _controllers.Count == 0)
            {
                return null;
            }
            string mac = MacOf(e.Controller);
            if (mac != null)
            {
                for (int i = 0; i < _controllers.Count; i++)
                {
                    if (MacOf(_controllers[i]) == mac)
                    {
                        return _controllers[i];
                    }
                }
            }
            if (_controllers.Count == 1)
            {
                return _controllers[0];
            }
            for (int i = 0; i < _controllers.Count; i++)
            {
                if (_controllers[i].IsConnected == expectConnected)
                {
                    return _controllers[i];
                }
            }
            return null;
        }

        private static string MacOf(Controller c)
        {
            try
            {
                return c.Info.MacString;
            }
            catch (Ds5Exception)
            {
                return null;
            }
        }

        private static string Describe(Controller c)
        {
            try
            {
                DeviceInfo info = c.Info;
                return " (" + info.Model + ", " + info.Transport + ", haptics: " + info.HapticsPath + ")";
            }
            catch (Ds5Exception)
            {
                return string.Empty;
            }
        }

        private void Raise(Action<Controller> handlers, Controller controller)
        {
            if (handlers == null)
            {
                return;
            }
            foreach (Delegate d in handlers.GetInvocationList())
            {
                try
                {
                    ((Action<Controller>)d)(controller);
                }
                catch (Exception ex)
                {
                    Debug.LogException(ex, this);
                }
            }
        }

        private void Shutdown()
        {
            for (int i = 0; i < _controllers.Count; i++)
            {
                _controllers[i].Dispose();
            }
            _controllers.Clear();
            if (_hub != null)
            {
                _hub.Dispose();
                _hub = null;
            }
        }

        private void OnApplicationQuit()
        {
            s_quitting = true;
            Shutdown();
        }

        private void OnDestroy()
        {
            Shutdown();
            if (s_instance == this)
            {
                s_instance = null;
            }
        }
    }
}
