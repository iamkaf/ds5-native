using System;
using System.Reflection;

namespace Ds5Native.Integration
{
    internal static class ManagerTests
    {
        internal static void Run(Action<bool, string> check)
        {
            var manager = new DualSenseManager();
            var handle = typeof(DualSenseManager).GetMethod("Handle", BindingFlags.Instance | BindingFlags.NonPublic);
            Controller connected = null, disconnected = null;
            manager.Connected += c => connected = c;
            manager.Disconnected += c => disconnected = c;

            // Every event owns a fresh handle. Even a single addressless pad gets a new
            // native identity when plugged back in. Both old and new handles now read disconnected.
            foreach (int id in new[] { 1, 2 })
            {
                var first = new Controller(id);
                var last = new Controller(id);
                handle.Invoke(manager, new object[] { new HubEvent(HubEventKind.Connected, first) });
                check(connected == first, $"addressless controller {id} gets its own handle");
                handle.Invoke(manager, new object[] { new HubEvent(HubEventKind.Disconnected, last) });
                check(disconnected == first, $"disconnect belongs to addressless controller {id}");
                check(last.Disposed && !first.Disposed, "only the duplicate handle was released");
            }

            var returning = new Controller(1);
            handle.Invoke(manager, new object[] { new HubEvent(HubEventKind.Reconnected, returning) });
            check(connected == manager.Controllers[0] && returning.Disposed && manager.Controllers.Count == 2,
                "a known hub entry reconnects through its original handle");
        }
    }

    // Stand-ins for the hub and its handles when compiling the manager without a device.
    public sealed class Controller(int id)
    {
        private readonly int _id = id;
        public bool SameAs(Controller other) => _id == other._id;
        public bool IsConnected => false;
        public DeviceInfo Info => default;
        public bool Disposed { get; private set; }
        public void Dispose() => Disposed = true;
    }

    internal record HubEvent(HubEventKind Kind, Controller Controller, bool PermissionDenied = false, string Error = "");
    internal class Hub
    {
        public HubEvent PollEvent() => null;
        public void Dispose() { }
    }
}

// Only the Unity surface used by DualSenseManager. Events are driven directly, without a player loop.
namespace UnityEngine
{
    public class MonoBehaviour
    {
        protected GameObject gameObject => null;
        protected Transform transform => null;
        protected static T FindObjectOfType<T>() => default;
        protected static void Destroy(GameObject obj) { }
        protected static void DontDestroyOnLoad(GameObject obj) { }
    }

    public class GameObject
    {
        public GameObject(string name) { }
        public T AddComponent<T>() where T : new() => new T();
    }

    public class Transform
    {
        public Transform parent => null;
        public void SetParent(Transform parent) { }
    }

    internal static class Debug
    {
        public static void Log(string message) { }
        public static void LogWarning(string message) { }
        public static void LogError(string message, object context) => throw new Exception(message);
        public static void LogException(Exception error, object context) => throw error;
    }

    internal enum RuntimeInitializeLoadType { SubsystemRegistration }
    internal class RuntimeInitializeOnLoadMethodAttribute : Attribute
    {
        public RuntimeInitializeOnLoadMethodAttribute(RuntimeInitializeLoadType type) { }
    }
    internal class DefaultExecutionOrderAttribute : Attribute { public DefaultExecutionOrderAttribute(int order) { } }
    internal class TooltipAttribute : Attribute { public TooltipAttribute(string text) { } }
    internal class SerializeField : Attribute { }
    internal class DisallowMultipleComponent : Attribute { }
}
