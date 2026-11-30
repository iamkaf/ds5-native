# ds5-native (DualSense)

Native DualSense support for Unity: HD haptics, adaptive triggers, motion, touch, lights and audio
over USB and Bluetooth, on Windows, Linux and macOS (standalone and editor).

Full documentation: <https://iamkaf.github.io/ds5-native/unity.html>

Quick start:

```csharp
using Ds5Native;
using Ds5Native.Integration;

DualSenseManager.Instance.Connected += controller =>
{
    controller.SetLightbar(Color.blue);
    controller.Haptics.Explosion().Dispose();
};
```

Import the "Basic" sample from the Package Manager window for a runnable script.
