using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using Ds5Native;

internal static class Program
{
    private static int Main(string[] args)
    {
        NativeLibrary.SetDllImportResolver(typeof(Controller).Assembly, ResolveNative);

        try
        {
            if (Array.IndexOf(args, "--offline") >= 0)
            {
                return OfflineChecks.Run();
            }
            return Hardware();
        }
        catch (DllNotFoundException e)
        {
            Console.Error.WriteLine($"Could not load the ds5native library: {e.Message}");
            Console.Error.WriteLine("Build it with `cargo build -p ds5-native-ffi` or put it next to the executable.");
            return 1;
        }
        catch (Ds5Exception e)
        {
            Console.Error.WriteLine($"ds5-native error ({e.Status}): {e.Message}");
            return 1;
        }
    }

    /// <summary>
    /// Finds ds5native in this repository's target directory when run from a checkout, then falls back to
    /// the default probing (next to the executable, system paths). Only the example does this; the library
    /// itself never hardcodes paths.
    /// </summary>
    private static IntPtr ResolveNative(string name, Assembly assembly, DllImportSearchPath? path)
    {
        if (name != "ds5native")
        {
            return IntPtr.Zero;
        }
        string file = RuntimeInformation.IsOSPlatform(OSPlatform.Windows) ? "ds5native.dll"
            : RuntimeInformation.IsOSPlatform(OSPlatform.OSX) ? "libds5native.dylib"
            : "libds5native.so";

        string? best = null;
        DateTime bestTime = DateTime.MinValue;
        foreach (string start in new[] { AppContext.BaseDirectory, Directory.GetCurrentDirectory() })
        {
            for (DirectoryInfo? dir = new(start); dir != null; dir = dir.Parent)
            {
                foreach (string profile in new[] { "debug", "release" })
                {
                    string candidate = Path.Combine(dir.FullName, "target", profile, file);
                    if (File.Exists(candidate) && File.GetLastWriteTimeUtc(candidate) >= bestTime)
                    {
                        best = candidate;
                        bestTime = File.GetLastWriteTimeUtc(candidate);
                    }
                }
            }
        }
        if (best != null && NativeLibrary.TryLoad(best, out IntPtr handle))
        {
            return handle;
        }
        return IntPtr.Zero; // default probing
    }

    private static int Hardware()
    {
        Console.WriteLine($"ds5-native {Version.Describe()}");
        using Controller? pad = Controller.TryOpenFirst();
        if (pad is null)
        {
            Console.Error.WriteLine("No DualSense controller found. Connect one over USB or Bluetooth and try again.");
            Console.Error.WriteLine("Use --offline to run the checks that need no controller.");
            return 1;
        }

        DeviceInfo info = pad.Info;
        Console.WriteLine($"Controller: {info.Model} over {info.Transport}, firmware 0x{info.Firmware:X4}, mac {info.Mac?.ToString() ?? "unknown"}, haptics via {info.HapticsPath}");

        pad.SetLightbar(255, 80, 0);
        pad.SetPlayerLeds(0b00100, instant: true);
        pad.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(4, 6, 6));

        using (Voice step = pad.Haptics.Footstep(Surface.Gravel, Foot.Left, 0.8f))
        {
            Thread.Sleep(400);
        }
        using (Voice boom = pad.Haptics.Explosion(0.8f))
        {
            Thread.Sleep(1200);
        }

        Console.WriteLine("Reading input for 3 seconds. Move sticks, press buttons.");
        var end = DateTime.UtcNow.AddSeconds(3);
        while (DateTime.UtcNow < end && pad.IsConnected)
        {
            Input i = pad.Input;
            Console.WriteLine($"L {i.LeftStick.X,5:F2} {i.LeftStick.Y,5:F2}  R {i.RightStick.X,5:F2} {i.RightStick.Y,5:F2}  L2 {i.L2:F2} R2 {i.R2:F2}  {i.Buttons}  battery {i.Battery.Percent}% {i.Battery.State}");
            Thread.Sleep(100);
        }

        pad.SetTrigger(TriggerSide.Right, TriggerEffect.Off());
        pad.SetLightbar(0, 0, 0);
        return 0;
    }
}

internal static class Version
{
    public static string Describe()
    {
        uint v = Native.ds5_version();
        return $"{v >> 16}.{(v >> 8) & 0xFF}.{v & 0xFF}";
    }
}
