// ds5-native from C++.
//
//   ./example            open the first controller, light it up, play effects, print input
//   ./example --offline  exercise the API without a controller (used by CI)
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <iostream>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "ds5_native.hpp"

namespace {

int failures = 0;

void check(bool ok, const std::string& what) {
    if (ok) {
        std::printf("ok    %s\n", what.c_str());
    } else {
        ++failures;
        std::fprintf(stderr, "FAIL  %s\n", what.c_str());
    }
}

template <class F>
void expect_error(const std::string& what, F&& f) {
    try {
        f();
        check(false, what + " (nothing thrown)");
    } catch (const ds5::error& e) {
        check(e.status() == ds5::Status::InvalidArgument && std::strlen(e.what()) > 0,
              what + ": " + e.what());
    }
}

float energy(const std::vector<float>& frames, std::size_t channel) {
    float sum = 0;
    for (std::size_t i = channel; i < frames.size(); i += 2) sum += std::fabs(frames[i]);
    return sum;
}

// Renders one second at a time until the voice ends or `seconds` have passed.
bool render_until_done(ds5::Engine& engine, ds5::Voice& voice, int seconds, float rate, float& total) {
    std::vector<float> block(static_cast<std::size_t>(rate) * 2);
    for (int s = 0; s < seconds; ++s) {
        engine.render(block, rate);
        total += energy(block, 0) + energy(block, 1);
        if (!voice.playing()) return true;
    }
    return false;
}

void effects() {
    const float rate = 3000.0f;
    for (ds5::Effect effect : ds5::all_effects) {
        const std::string name = "effect " + std::to_string(static_cast<unsigned>(effect));
        ds5::Engine engine;
        ds5::Haptics haptics = engine.haptics();
        ds5::Voice voice = haptics.play(effect);
        check(voice.playing(), name + " starts playing");

        float total = 0;
        if (render_until_done(engine, voice, 12, rate, total)) {
            check(true, name + " finishes on its own");
        } else {
            voice.stop(0.05f);
            check(render_until_done(engine, voice, 3, rate, total), name + " (looping) ends after stop");
        }
        check(total > 0.0f, name + " produces signal");
    }
}

void footsteps() {
    const float rate = 3000.0f;
    for (ds5::Foot foot : {ds5::Foot::Right, ds5::Foot::Left}) {
        ds5::Engine engine;
        ds5::Haptics haptics = engine.haptics();
        ds5::Voice v = haptics.footstep(ds5::Surface::Gravel, foot, 1.0f);
        std::vector<float> buf(3000 * 2);
        engine.render(buf, rate);
        const float l = energy(buf, 0), r = energy(buf, 1);
        const bool right = foot == ds5::Foot::Right;
        check(right ? r > l : l > r, std::string(right ? "right" : "left") +
                                         " footstep is stronger on its own side (L " + std::to_string(l) +
                                         ", R " + std::to_string(r) + ")");
    }
}

std::vector<std::uint8_t> make_wav(std::uint32_t rate, const std::vector<std::int16_t>& stereo) {
    std::vector<std::uint8_t> w;
    auto u32 = [&](std::uint32_t v) { for (int i = 0; i < 4; ++i) w.push_back(static_cast<std::uint8_t>(v >> (8 * i))); };
    auto u16 = [&](std::uint16_t v) { for (int i = 0; i < 2; ++i) w.push_back(static_cast<std::uint8_t>(v >> (8 * i))); };
    auto tag = [&](const char* t) { w.insert(w.end(), t, t + 4); };
    const std::uint32_t bytes = static_cast<std::uint32_t>(stereo.size() * 2);
    tag("RIFF"); u32(36 + bytes); tag("WAVE"); tag("fmt "); u32(16);
    u16(1); u16(2); u32(rate); u32(rate * 4); u16(4); u16(16);
    tag("data"); u32(bytes);
    for (std::int16_t s : stereo) u16(static_cast<std::uint16_t>(s));
    return w;
}

void ducking() {
    ds5::Engine engine;
    auto h = engine.haptics();
    h.pcm({0.5f, 0.0f}, 3000, true);
    auto kick = h.pcm({0.0f, 0.25f}, 3000);
    kick.set_priority(1);
    kick.set_ducking(0.5f, 0.0f, 0.0f);
    std::vector<float> block(4);
    engine.render(block, 3000.0f);
    check(block[0] == 0.25f && block[1] == 0.25f && block[2] == 0.5f, "kick ducks the bed and releases it");
    h.with_ducking(1, 0.5f, 0.0f, 0.0f).pcm({0.0f, 0.25f}, 3000);
    engine.render(block, 3000.0f);
    check(block[0] == 0.25f && block[2] == 0.5f, "duck from the first frame");
}

void tone_pcm_wav() {
    const float rate = 3000.0f;
    ds5::Engine engine;
    ds5::Haptics haptics = engine.haptics();
    std::vector<float> block(600);

    {
        ds5::Voice tone = haptics.tone(ds5::Tone::steady(ds5::Wave::Sine, 60.0f, 0.1f, 0.5f, -1.0f));
        check(engine.render(block, rate), "tone renders");
        check(energy(block, 0) > 0.0f && energy(block, 1) == 0.0f, "tone panned left stays left");
    }
    haptics.stop_all();
    engine.render(block, rate);
    check(haptics.active_voices() == 0, "stop_all leaves no active voices");

    std::vector<float> pcm(200);
    for (std::size_t i = 0; i < pcm.size(); i += 2) { pcm[i] = 0.25f; pcm[i + 1] = -0.25f; }
    {
        ds5::Voice v = haptics.pcm(pcm, 1000);
        check(v.playing(), "pcm plays");
        check(engine.render(block, rate) && energy(block, 0) > 0.0f, "pcm renders signal");
    }
    expect_error("odd pcm size", [&] { haptics.pcm(std::vector<float>(3), 1000); });

    std::vector<std::int16_t> samples(200);
    for (std::size_t i = 0; i < samples.size(); ++i) samples[i] = i % 2 == 0 ? 8000 : -8000;
    {
        ds5::Voice v = haptics.wav(make_wav(1000, samples));
        check(v.playing(), "wav plays");
    }
    haptics.set_master_gain(0.5f);
}

void session() {
    ds5::Session s(ds5::Transport::Bluetooth);
    std::vector<std::uint8_t> r = s.poll();
    check(r.size() == 78 && r[0] == 0x31, "first poll gives a 78-byte 0x31 report (got " + std::to_string(r.size()) + ")");
    check(s.poll().empty(), "second poll gives nothing");

    s.set_trigger(ds5::TriggerSide::Right, ds5::TriggerEffect::weapon(4, 6, 6));
    r = s.poll();
    check(r.size() == 78 && r[3 + 10] == 0x25, "weapon trigger report has 0x25 at byte 13");

    {
        ds5::Haptics h = s.haptics();
        ds5::Voice tick = h.ui_tick();
        check(s.wants_tick(), "session wants a tick while haptics play");
        check(s.tick(), "tick asks to keep ticking");
        r = s.poll();
        check(r.size() == 142 && r[0] == 0x32, "tick gives a 142-byte 0x32 report (got " + std::to_string(r.size()) + ")");
    }
    check(s.input().left_stick().x == 0.0f, "idle session input has a centred stick");

    std::uint8_t small[10];
    expect_error("poll with a small buffer", [&] { s.poll(small, sizeof small); });
}

void invalid_arguments() {
    expect_error("invalid feedback trigger", [] { ds5::TriggerEffect::feedback(30, 8).encode(); });
    check(ds5::TriggerEffect::feedback(3, 8).encode()[0] == 0x21, "valid feedback trigger encodes to 0x21");
    check(ds5::TriggerEffect::weapon(4, 6, 6).encode()[0] == 0x25, "valid weapon trigger encodes to 0x25");
    expect_error("trigger parameter out of byte range", [] { ds5::TriggerEffect::feedback(300, 8); });

    ds5::Session s(ds5::Transport::Usb);
    expect_error("session rejects invalid trigger", [&] {
        s.set_trigger(ds5::TriggerSide::Left, ds5::TriggerEffect::weapon(0, 0, 0));
    });
    expect_error("NaN tone decay", [&] {
        ds5::Haptics h = s.haptics();
        ds5::Tone t = ds5::Tone::steady(ds5::Wave::Sine, 60.0f, 0.1f);
        t.decay = std::nanf("");
        h.tone(t);
    });
}

void moved_from() {
    ds5::Engine e1;
    ds5::Engine e2 = std::move(e1);
    std::vector<float> buf(20);
    check(!e1.render(buf, 3000.0f), "moved-from engine renders nothing");
    expect_error("moved-from engine has no haptics", [&] { e1.haptics(); });

    ds5::Haptics h = e2.haptics();
    ds5::Haptics h2 = std::move(h);
    expect_error("moved-from haptics refuses to play", [&] { h.explosion(); });
    h.stop_all();
    check(h.active_voices() == 0 && !h, "moved-from haptics is empty");

    ds5::Voice v = h2.engine(900.0f);
    ds5::Voice v2 = std::move(v);
    v.set_gain(0.5f);
    v.stop();
    check(!v.playing() && !v && v2.playing(), "moved-from voice is inert, new owner plays");
    v2 = ds5::Voice();  // assigning over a live voice releases it
    h2.stop_all();

    ds5::Session s1(ds5::Transport::Usb);
    ds5::Session s2 = std::move(s1);
    check(!s1.tick() && !s1.wants_tick() && s1.input().buttons() == ds5::Button::None, "moved-from session is inert");
    expect_error("moved-from session cannot set triggers", [&] { s1.set_trigger(ds5::TriggerSide::Left, ds5::TriggerEffect::off()); });

    ds5::Controller c;
    check(!c && !c.is_connected(), "empty controller is not connected");
    c.set_lightbar(1, 2, 3);
    expect_error("empty controller has no info", [&] { c.info(); });
    std::uint64_t cursor = 0;
    check(c.read_inputs(cursor).empty(), "empty controller has no inputs");
}

void input_helpers() {
    ds5_input raw{};
    raw.left_x = 255; raw.left_y = 0; raw.r2 = 255;
    raw.buttons = DS5_BUTTON_CROSS | DS5_BUTTON_L1;
    ds5::Input in(raw);
    check(in.pressed(ds5::Button::Cross) && !in.pressed(ds5::Button::Circle), "pressed()");
    check(in.pressed(ds5::Button::Cross | ds5::Button::L1), "pressed() with a mask");
    check(in.left_stick().x == 1.0f && in.left_stick().y == -1.0f && in.r2() == 1.0f, "normalized sticks and triggers");
    check((in.buttons() & ~ds5::Button::Cross) == ds5::Button::L1, "button bit operations");
}

int offline() {
    const ds5::Version v = ds5::version();
    std::printf("ds5-native %s\n", v.str().c_str());
    check(v.major + v.minor + v.patch != 0, "version is non-zero");

    effects();
    footsteps();
    ducking();
    tone_pcm_wav();
    session();
    invalid_arguments();
    moved_from();
    input_helpers();

    if (failures == 0) {
        std::printf("offline checks passed\n");
        return 0;
    }
    std::fprintf(stderr, "%d offline check(s) failed\n", failures);
    return 1;
}

int with_controller() {
    ds5::Controller pad;
    try {
        pad = ds5::Controller::open_first();
    } catch (const ds5::error& e) {
        std::fprintf(stderr, "no controller: %s\n", e.what());
        if (e.status() == ds5::Status::Permission) std::fprintf(stderr, "on Linux, install the udev rule\n");
        return 1;
    }

    const ds5::Info info = pad.info();
    std::printf("%s over %s, firmware %02x.%02x\n",
                info.model == ds5::Model::DualSenseEdge ? "DualSense Edge" : "DualSense",
                info.transport == ds5::Transport::Bluetooth ? "Bluetooth" : "USB", info.firmware >> 8,
                info.firmware & 0xff);

    pad.set_lightbar(255, 80, 0);
    pad.set_player_leds(0x04);
    pad.set_trigger(ds5::TriggerSide::Right, ds5::TriggerEffect::weapon(4, 6, 6));

    ds5::Haptics h = pad.haptics();
    for (int i = 0; i < 4; ++i) {
        h.footstep(ds5::Surface::Gravel, i % 2 ? ds5::Foot::Right : ds5::Foot::Left, 0.8f);
        std::this_thread::sleep_for(std::chrono::milliseconds(450));
    }
    h.explosion();

    for (int i = 0; i < 30; ++i) {
        const ds5::Input in = pad.input();
        const ds5::Stick l = in.left_stick();
        std::printf("\rL(%5.2f,%5.2f) R2 %4.2f buttons %08x battery %3d%%", l.x, l.y, in.r2(),
                    static_cast<unsigned>(in.buttons()), in.battery_percent());
        std::fflush(stdout);
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
    std::printf("\n");
    return 0;
}

}  // namespace

int main(int argc, char** argv) {
    try {
        if (argc > 1 && std::strcmp(argv[1], "--offline") == 0) return offline();
        return with_controller();
    } catch (const std::exception& e) {
        std::fprintf(stderr, "error: %s\n", e.what());
        return 1;
    }
}
