"""Recomputes the paper's numbers. Standard library only, no controller. Run: python3 scripts/check.py"""
import json, math, pathlib, random, statistics as st, struct, zlib
here = pathlib.Path(__file__).resolve().parent.parent
D = json.loads((here / "data/measurements.json").read_text())

def crc(seed, data): return zlib.crc32(bytes([seed]) + data)
def haptics_report(seq, counter, depth, frames):
    """Report 0x32: 32 stereo frames of floats in -1..1."""
    r = bytearray(142)
    r[0] = 0x32; r[1] = (seq & 15) << 4
    r[2:11] = bytes([0x91, 7, 0xFE, 0, 0, 0, 0, depth, counter & 255])
    r[11:13] = bytes([0x92, 64])
    r[13:77] = b"".join(struct.pack("bb", *(max(-127, min(127, round(x * 127))) for x in f)) for f in frames)
    r[138:142] = struct.pack("<I", crc(0xA2, bytes(r[:138])))
    return bytes(r)

print("== CRC")
print("crc(A2, '123456789') = %08X" % crc(0xA2, b"123456789"))
silent = haptics_report(0, 0, 0xFF, [(0, 0)] * 32)
print("silent 0x32, depth FF, ends", silent[-4:].hex(" "))
sine = [(math.sin(2 * math.pi * 60 * n / 3000),) * 2 for n in range(32)]
print("60 Hz, depth 10:", haptics_report(0, 0, 0x10, sine).hex(" ", 1)[:3 * 29], "...", haptics_report(0, 0, 0x10, sine)[-4:].hex(" "))

print("\n== Trigger: weapon start 2, end 6, strength 8")
def weapon(s, e, k): 
    z = 1 << s | 1 << e
    return bytes([0x25, z & 255, z >> 8, k - 1] + [0] * 7)
def feedback(start, k):
    zones = strength = 0
    for i in range(start, 10): zones |= 1 << i; strength |= (k - 1) << 3 * i
    return bytes([0x21]) + struct.pack("<HI", zones, strength) + bytes(4)
print(weapon(2, 6, 8).hex(" ")); print("feedback from zone 4, strength 5:", feedback(4, 5).hex(" "))

print("\n== Rates")
print("reports per second", 3000 / 32, " period ms", 32 / 3)
print("bytes/s, BT haptics report", 142 * 3000 / 32, " haptics payload only", 3000 * 2)
print("bytes/s, USB 4 ch 16-bit 48 kHz", 48000 * 4 * 2, " two haptic channels", 48000 * 2 * 2)

print("\n== Depth byte against onset")
pts = []
for k, v in D["depth_onset_ms"].items():
    if k == "how": continue
    ok = [x for x in v if x is not None and x > 5]     # 2.0 and 1.4 ms are false triggers
    print(k, v, "median of valid", st.median(ok) if ok else None)
    pts += [(int(k, 16), x) for x in ok]
def fit(p):
    mx, my = st.mean(x for x, _ in p), st.mean(y for _, y in p)
    b = sum((x - mx) * (y - my) for x, y in p) / sum((x - mx) ** 2 for x, _ in p)
    return my - b * mx, b
a, b = fit(pts)
print("fit all %d: %.1f ms + %.3f ms per step; worst miss %.1f ms" % (len(pts), a, b, max(abs(y - a - b * x) for x, y in pts)))
a2, b2 = fit([p for p in pts if p[0] < 0xFF]); print("without 0xFF: %.1f + %.3f; predicts 0xFF at %.0f ms" % (a2, b2, a2 + 255 * b2))
for k, v in D["depth_steady"].items():
    if k != "how": print(k, "%.0f mg" % (v["median_raw"] / 8.192), "weak %d/%d" % (v["weak"], v["windows"]))

print("\n== Ratios")
f = D["first_probe_mg"]
print("141-byte report: %.1f %%" % (100 * f["sine_60_as_141_byte_report"] / f["sine_60"]))
print("150 Hz vs 60 Hz, same amplitude: %.2f" % (f["sine_150"] / f["sine_60"]))
s = D["selftest_mg"]
for k, v in s.items():
    if k != "how": print(k, "150/60 per unit of drive: %.2f" % (v["hd150"] / (v["hd60"] / 0.8)), " both/left/right", v["hd60"], v["left"], v["right"])
r = D["after_rumble_mg"]
for k in ("zeros_with_flags", "flags_cleared"): print(k, r[k]["before"], r[k]["after"], "second half mean %.1f" % st.mean(r[k]["after"][4:]))
print("exclusive shows motion over ms:", [(l.find("#") * 20, (l.rfind("#") + 1) * 20) for l in D["exclusive_mode_timeline"]["exclusive"]],
      "shared", [(l.find("#") * 20, (l.rfind("#") + 1) * 20) for l in D["exclusive_mode_timeline"]["shared"]])

print("\n== Noise drawn per output sample, RMS left in 30-300 Hz")
def band(x, rate):
    # one-pole high-pass 30 Hz, two-pole low-pass 300 Hz. Same filters for every rate.
    lp = 0.0; y1 = y2 = 0.0; e = 0.0
    ah, al = 1 - math.exp(-2 * math.pi * 30 / rate), 1 - math.exp(-2 * math.pi * 300 / rate)
    for v in x:
        lp += ah * (v - lp); h = v - lp
        y1 += al * (h - y1); y2 += al * (y1 - y2); e += y2 * y2
    return math.sqrt(e / len(x))
rng = random.Random(1); T = 6
n3 = [rng.uniform(-1, 1) for _ in range(3000 * T)]
n48 = [rng.uniform(-1, 1) for _ in range(48000 * T)]
held = [v for v in n3 for _ in range(16)]
A, B, C = band(held, 48000), band(n48, 48000), band(n3, 3000)
print("held at 3 kHz, 48 kHz out: %.4f   fresh each 48 kHz sample: %.4f   ratio %.2f (sqrt 16 = 4)" % (A, B, A / B))
print("3 kHz stream itself, filtered at 3 kHz: %.4f" % C)
for q in (60, 150, 300): print("aliasing: %d Hz looks like %d Hz at 251 reports/s" % (q, abs(q - 251 * round(q / 251))))
print("8-bit: smallest step 1/127 = %.2f %%, %.1f dB below full scale" % (100 / 127, 20 * math.log10(127)))
