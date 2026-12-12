using System;
using System.Runtime.InteropServices;
using Ds5Native;

/// <summary>Exercises the ABI end to end without a controller. Any failed check makes the exit code non-zero.</summary>
internal static class Program
{
    private static int _failures;

    // Only this console resolves the library: it looks in the repository's target directory.
    private static void InstallResolver()
    {
        NativeLibrary.SetDllImportResolver(typeof(Ds5Native.Controller).Assembly, (name, asm, path) =>
        {
            if (name != "ds5native")
            {
                return IntPtr.Zero;
            }
            string file = OperatingSystem.IsWindows() ? "ds5native.dll" : OperatingSystem.IsMacOS() ? "libds5native.dylib" : "libds5native.so";
            string env = Environment.GetEnvironmentVariable("DS5_NATIVE_DIR");
            var dirs = new System.Collections.Generic.List<string>();
            if (!string.IsNullOrEmpty(env)) dirs.Add(env);
            for (var d = new System.IO.DirectoryInfo(AppContext.BaseDirectory); d != null; d = d.Parent)
            {
                dirs.Add(System.IO.Path.Combine(d.FullName, "target", "debug"));
                dirs.Add(System.IO.Path.Combine(d.FullName, "target", "release"));
            }
            // The newest build wins.
            string best = null;
            foreach (string dir in dirs)
            {
                string candidate = System.IO.Path.Combine(dir, file);
                if (System.IO.File.Exists(candidate) && (best == null || System.IO.File.GetLastWriteTimeUtc(candidate) > System.IO.File.GetLastWriteTimeUtc(best)))
                {
                    best = candidate;
                }
            }
            return best != null && NativeLibrary.TryLoad(best, out IntPtr h) ? h : IntPtr.Zero;
        });
    }

    private static void Check(bool ok, string what)
    {
        if (ok)
        {
            Console.WriteLine($"ok    {what}");
        }
        else
        {
            _failures++;
            Console.Error.WriteLine($"FAIL  {what}");
        }
    }

    public static int Main()
    {
        InstallResolver();
        Version();
        StructSizes();
        EffectsRenderAndFinish();
        FootstepPanning();
        Ducking();
        TonePcmWav();
        SessionReports();
        InvalidArguments();
        Handles();
        Ds5Native.Integration.ManagerTests.Run(Check);

        Console.WriteLine(_failures == 0 ? "All offline checks passed." : $"{_failures} offline check(s) failed.");
        return _failures == 0 ? 0 : 1;
    }

    private static void Version()
    {
        uint v = Native.ds5_version();
        Console.WriteLine($"ds5_version = {v >> 16}.{(v >> 8) & 0xFF}.{v & 0xFF}");
        Check(v != 0, "ds5_version is non-zero");
    }

    private static unsafe void StructSizes()
    {
        // Expected sizes from the header, for a 64-bit target (ds5_hub_event holds one pointer).
        Check(sizeof(NativeTouch) == 6, $"ds5_touch is 6 bytes (got {sizeof(NativeTouch)})");
        Check(sizeof(NativeInput) == 72, $"ds5_input is 72 bytes (got {sizeof(NativeInput)})");
        Check(sizeof(NativeTriggerEffect) == 32, $"ds5_trigger_effect is 32 bytes (got {sizeof(NativeTriggerEffect)})");
        Check(sizeof(NativeTone) == 32, $"ds5_tone is 32 bytes (got {sizeof(NativeTone)})");
        Check(sizeof(NativeAudioConfig) == 8, $"ds5_audio_config is 8 bytes (got {sizeof(NativeAudioConfig)})");
        Check(sizeof(NativeInfo) == 24, $"ds5_info is 24 bytes (got {sizeof(NativeInfo)})");
        int hub = 8 + IntPtr.Size; // 16 on 64-bit, 12 on 32-bit
        Check(sizeof(NativeHubEvent) == hub, $"ds5_hub_event is {hub} bytes (got {sizeof(NativeHubEvent)})");
        Check(Marshal.SizeOf<NativeInput>() == sizeof(NativeInput), "Marshal.SizeOf agrees for ds5_input");
        Check(sizeof(Input) == sizeof(NativeInput), "public Input has the native layout");
        Check(sizeof(TriggerEffect) == sizeof(NativeTriggerEffect), "public TriggerEffect has the native layout");
    }

    private static float Energy(ReadOnlySpan<float> frames, int channel)
    {
        float sum = 0;
        for (int i = channel; i < frames.Length; i += 2)
        {
            sum += Math.Abs(frames[i]);
        }
        return sum;
    }

    // Renders in one-second blocks; returns the total energy and whether the voice stopped within the limit.
    private static (float energy, bool finished) RenderUntilDone(Engine engine, Voice voice, int seconds, float rate)
    {
        float energy = 0;
        var block = new float[(int)rate * 2];
        for (int s = 0; s < seconds; s++)
        {
            engine.Render(block, rate);
            energy += Energy(block, 0) + Energy(block, 1);
            if (!voice.IsPlaying)
            {
                return (energy, true);
            }
        }
        return (energy, false);
    }

    private static void EffectsRenderAndFinish()
    {
        const float rate = 3000f;
        foreach (Effect effect in Enum.GetValues<Effect>())
        {
            using var engine = new Engine();
            using Voice voice = engine.Haptics.PlayEffect(effect);
            Check(voice.IsPlaying, $"{effect} starts playing");

            var block = new float[(int)rate]; // half a second
            engine.Render(block, rate);
            float first = Energy(block, 0) + Energy(block, 1);

            bool finishedOnItsOwn = false;
            if (voice.IsPlaying)
            {
                (float more, bool done) = RenderUntilDone(engine, voice, 12, rate);
                first += more;
                finishedOnItsOwn = done;
            }
            else
            {
                finishedOnItsOwn = true;
            }

            if (!finishedOnItsOwn)
            {
                // A looping effect: stopping it must end it.
                voice.Stop(0.05f);
                (float more, bool done) = RenderUntilDone(engine, voice, 3, rate);
                first += more;
                Check(done, $"{effect} (looping) ends after Stop");
            }
            else
            {
                Check(true, $"{effect} finishes on its own");
            }
            Check(first > 0f, $"{effect} produces signal");
        }
    }

    private static void FootstepPanning()
    {
        const float rate = 3000f;
        foreach (Foot foot in new[] { Foot.Right, Foot.Left })
        {
            using var engine = new Engine();
            using Voice v = engine.Haptics.Footstep(Surface.Gravel, foot, 1f);
            var buf = new float[3000 * 2];
            engine.Render(buf, rate);
            float left = Energy(buf, 0), right = Energy(buf, 1);
            bool ok = foot == Foot.Right ? right > left : left > right;
            Check(ok, $"{foot}-foot footstep is stronger on its own side (L {left:F2}, R {right:F2})");
        }
    }

    private static void Ducking()
    {
        using var engine = new Engine();
        using Voice bed = engine.Haptics.PlayPcm(new float[] { 0.5f, 0f }, 3000, true);
        using Voice kick = engine.Haptics.PlayPcm(new float[] { 0f, 0.25f }, 3000);
        kick.SetPriority(1);
        kick.SetDucking(0.5f, 0f, 0f);
        var block = new float[4];
        engine.Render(block, 3000f);
        Check(block[0] == 0.25f && block[1] == 0.25f && block[2] == 0.5f, "kick ducks the bed and releases it");
        using var kicks = engine.Haptics.WithDucking(1, 0.5f, 0f, 0f);
        kicks.PlayPcm(new float[] { 0f, 0.25f }, 3000).Dispose();
        engine.Render(block, 3000f);
        Check(block[0] == 0.25f && block[2] == 0.5f, "duck from the first frame");
    }

    private static byte[] MakeWav(int rate, short[] stereo)
    {
        using var ms = new System.IO.MemoryStream();
        using var w = new System.IO.BinaryWriter(ms);
        int dataBytes = stereo.Length * 2;
        w.Write("RIFF"u8);
        w.Write(36 + dataBytes);
        w.Write("WAVEfmt "u8);
        w.Write(16);
        w.Write((short)1);       // PCM
        w.Write((short)2);       // channels
        w.Write(rate);
        w.Write(rate * 4);       // byte rate
        w.Write((short)4);       // block align
        w.Write((short)16);      // bits
        w.Write("data"u8);
        w.Write(dataBytes);
        foreach (short s in stereo)
        {
            w.Write(s);
        }
        return ms.ToArray();
    }

    private static void TonePcmWav()
    {
        const float rate = 3000f;
        using var engine = new Engine();
        var block = new float[600];

        using (Voice tone = engine.Haptics.PlayTone(Tone.Steady(Wave.Sine, 60f, 0.1f, gain: 0.5f, pan: -1f)))
        {
            Check(engine.Render(block, rate), "tone renders");
            Check(Energy(block, 0) > 0f && Energy(block, 1) == 0f, "tone panned left stays left");
        }

        engine.Haptics.StopAll();
        engine.Render(block, rate);
        Check(engine.Haptics.ActiveVoices == 0, "StopAll leaves no active voices");

        var pcm = new float[200];
        for (int i = 0; i < pcm.Length; i += 2)
        {
            pcm[i] = 0.25f;
            pcm[i + 1] = -0.25f;
        }
        using (Voice v = engine.Haptics.PlayPcm(pcm, 1000))
        {
            Check(v.IsPlaying, "PCM plays");
            Check(engine.Render(block, rate) && Energy(block, 0) > 0f, "PCM renders signal");
        }

        var samples = new short[200];
        for (int i = 0; i < samples.Length; i++)
        {
            samples[i] = (short)(i % 2 == 0 ? 8000 : -8000);
        }
        using (Voice v = engine.Haptics.PlayWav(MakeWav(1000, samples)))
        {
            Check(v.IsPlaying, "WAV plays");
        }
        engine.Haptics.SetMasterGain(0.5f);
    }

    private static void SessionReports()
    {
        using var session = new Session(Transport.Bluetooth);
        var buf = new byte[Session.MaxReport];

        int n = session.Poll(buf);
        Check(n == 78 && buf[0] == 0x31, $"first poll gives a 78-byte 0x31 report (got {n} bytes, id 0x{buf[0]:X2})");
        Check(session.Poll(buf) == 0, "second poll gives 0 bytes");

        session.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(4, 6, 6));
        n = session.Poll(buf);
        Check(n == 78 && buf[3 + 10] == 0x25, $"weapon trigger report has 0x25 at byte 13 (got {n} bytes, 0x{buf[13]:X2})");

        using (session.Haptics.UiTick())
        {
            Check(session.WantsTick, "session wants a tick while haptics play");
            Check(session.Tick(), "tick asks to keep ticking");
            n = session.Poll(buf);
            Check(n == 142 && buf[0] == 0x32, $"tick gives a 142-byte 0x32 report (got {n} bytes, id 0x{buf[0]:X2})");
        }

        Check(session.Input.LeftStick.X == 0f, "idle session input has a centred stick");
    }

    private static void InvalidArguments()
    {
        ExpectThrows("invalid trigger parameters throw Ds5Exception",
            () => TriggerEffect.Feedback(30, 8).Encode());
        Check(TriggerEffect.Feedback(3, 8).Encode()[0] == 0x21, "valid feedback trigger encodes to 0x21");

        using var session = new Session(Transport.Usb);
        ExpectThrows("session rejects invalid trigger parameters",
            () => session.SetTrigger(TriggerSide.Left, TriggerEffect.Weapon(0, 0, 0)));
        ExpectThrows("unknown effect throws", () => session.Haptics.PlayEffect((Effect)999));
        ExpectThrows("NaN tone decay throws",
            () => session.Haptics.PlayTone(Tone.Steady(Wave.Sine, 60f, 0.1f, decaySeconds: float.NaN)));
    }

    private static void ExpectThrows(string what, Action action)
    {
        try
        {
            action();
            Check(false, what + " (nothing thrown)");
        }
        catch (Ds5Exception e)
        {
            Check(e.Status == Status.InvalidArgument && e.Message.Length > 0, $"{what}: {e.Status}: {e.Message}");
        }
    }

    private static void Handles()
    {
        using var missing = new Controller(IntPtr.Zero);
        Check(!missing.SameAs(missing), "null native controller handles never match");

        var engine = new Engine();
        Haptics haptics = engine.Haptics;
        engine.Dispose();
        engine.Dispose();
        Check(true, "double Dispose is harmless");
        bool threw = false;
        try { haptics.StopAll(); } catch (ObjectDisposedException) { threw = true; }
        Check(threw, "using a released front end throws ObjectDisposedException");
    }
}
