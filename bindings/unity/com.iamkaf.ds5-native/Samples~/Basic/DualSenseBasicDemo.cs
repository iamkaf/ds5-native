using Ds5Native;
using Ds5Native.Integration;
using UnityEngine;

/// <summary>
/// Add this to any GameObject in an empty scene and press Play with a DualSense connected.
/// - Push the left stick: footsteps on the controller, alternating feet.
/// - Squeeze R2: the right trigger gets a weapon click; passing it fires a gunshot.
/// - The lightbar turns from blue to green on connect.
/// </summary>
public sealed class DualSenseBasicDemo : MonoBehaviour
{
    [SerializeField] private Surface surface = Surface.Gravel;
    [SerializeField] private Gun gun = Gun.Rifle;
    [SerializeField, Range(0.2f, 1f)] private float stepSeconds = 0.45f;

    private float _stepTimer;
    private Foot _nextFoot = Foot.Left;
    private bool _r2Down;

    private void OnEnable()
    {
        DualSenseManager manager = DualSenseManager.Instance;
        manager.Connected += OnConnected;
        manager.Disconnected += OnDisconnected;
        // Controllers that connected before this component was enabled.
        foreach (Controller controller in manager.Controllers)
        {
            if (controller.IsConnected)
            {
                OnConnected(controller);
            }
        }
    }

    private void OnDisable()
    {
        if (DualSenseManager.HasInstance)
        {
            DualSenseManager.Instance.Connected -= OnConnected;
            DualSenseManager.Instance.Disconnected -= OnDisconnected;
        }
    }

    private static void OnConnected(Controller controller)
    {
        controller.SetLightbar(Color.green);
        // Resistance with a click between zones 4 and 6.
        controller.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(4, 6, 6));
        controller.SetPlayerLeds(0b00100);
        controller.Haptics.UiConfirm().Dispose();
    }

    private static void OnDisconnected(Controller controller)
    {
        Debug.Log("DualSense disconnected; it is picked up again when it returns.");
    }

    private void Update()
    {
        Controller controller = DualSenseManager.Instance.Primary;
        if (controller == null)
        {
            return;
        }

        var input = controller.Input; // Ds5Native.Input; "Input" alone clashes with UnityEngine.Input
        Vector2 stick = input.LeftStick.ToVector2();

        // Footsteps: faster and heavier the further the stick is pushed.
        float amount = Mathf.Clamp01(stick.magnitude);
        if (amount > 0.3f)
        {
            _stepTimer -= Time.deltaTime;
            if (_stepTimer <= 0f)
            {
                controller.Haptics.Footstep(surface, _nextFoot, Mathf.Lerp(0.4f, 1f, amount)).Dispose();
                _nextFoot = _nextFoot == Foot.Left ? Foot.Right : Foot.Left;
                _stepTimer = stepSeconds / Mathf.Lerp(0.7f, 1.4f, amount);
            }
        }
        else
        {
            _stepTimer = 0f;
        }

        // Fire when R2 is pulled through the click.
        bool down = input.R2 > 0.85f;
        if (down && !_r2Down)
        {
            controller.Haptics.Gunshot(gun).Dispose();
        }
        _r2Down = down;
    }
}
