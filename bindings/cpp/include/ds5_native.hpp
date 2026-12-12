// ds5-native C++17 wrapper.
//
// Header-only RAII layer over the C API in ds5_native.h. Link the ds5native library.
//
//  - Every handle type is move-only and releases its native handle in the destructor.
//    A moved-from object is empty: querying methods return neutral values, methods that
//    need a handle throw ds5::error (status INVALID_ARGUMENT), nothing crashes.
//  - Failed calls throw ds5::error carrying the ds5_status and ds5_last_error() text.
//  - Thread safety follows the C API: everything is thread-safe except Session, which
//    belongs to one thread at a time. A single wrapper object is not synchronized against
//    being moved or destroyed while another thread uses it.
//  - Device types (Controller, Hub) throw ds5::error with status UNSUPPORTED in builds
//    without device support (WebAssembly).
//
// Licensed under MIT OR Apache-2.0.
#ifndef DS5_NATIVE_HPP
#define DS5_NATIVE_HPP

#include <array>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <initializer_list>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#include "ds5_native.h"

namespace ds5 {

// ---------------------------------------------------------------------------------------------
// Errors and version

enum class Status : int {
    Ok = DS5_OK,
    NotFound = DS5_ERR_NOT_FOUND,
    Permission = DS5_ERR_PERMISSION,
    Io = DS5_ERR_IO,
    InvalidArgument = DS5_ERR_INVALID_ARGUMENT,
    Unsupported = DS5_ERR_UNSUPPORTED,
    Internal = DS5_ERR_INTERNAL,
};

/// Thrown when a call fails. what() is the library's message for the failure.
class error : public std::runtime_error {
public:
    explicit error(Status status, const std::string& message)
        : std::runtime_error(message.empty() ? "ds5-native error " + std::to_string(static_cast<int>(status))
                                              : message),
          status_(status) {}

    /// Builds an error from a failed C call, reading ds5_last_error() on this thread.
    static error from_last(ds5_status status) {
        return error(static_cast<Status>(status), ds5_last_error());
    }

    Status status() const noexcept { return status_; }
    ds5_status c_status() const noexcept { return static_cast<ds5_status>(status_); }

private:
    Status status_;
};

namespace detail {
inline void check(ds5_status status) {
    if (status != DS5_OK) throw error::from_last(status);
}
[[noreturn]] inline void invalid(const char* message) {
    throw error(Status::InvalidArgument, message);
}
inline std::uint8_t u8(int value, const char* what) {
    if (value < 0 || value > 255) throw error(Status::InvalidArgument, std::string(what) + " is outside 0..255");
    return static_cast<std::uint8_t>(value);
}
}  // namespace detail

struct Version {
    unsigned major, minor, patch;
    std::string str() const {
        return std::to_string(major) + "." + std::to_string(minor) + "." + std::to_string(patch);
    }
};

/// The version of the loaded library.
inline Version version() {
    const std::uint32_t v = ds5_version();
    return Version{v >> 16, (v >> 8) & 0xffu, v & 0xffu};
}

// ---------------------------------------------------------------------------------------------
// Enums

enum class Button : std::uint32_t {
    None = 0,
    Square = DS5_BUTTON_SQUARE,
    Cross = DS5_BUTTON_CROSS,
    Circle = DS5_BUTTON_CIRCLE,
    Triangle = DS5_BUTTON_TRIANGLE,
    L1 = DS5_BUTTON_L1,
    R1 = DS5_BUTTON_R1,
    L2 = DS5_BUTTON_L2,
    R2 = DS5_BUTTON_R2,
    Create = DS5_BUTTON_CREATE,
    Options = DS5_BUTTON_OPTIONS,
    L3 = DS5_BUTTON_L3,
    R3 = DS5_BUTTON_R3,
    Ps = DS5_BUTTON_PS,
    Touchpad = DS5_BUTTON_TOUCHPAD,
    Mute = DS5_BUTTON_MUTE,
    Up = DS5_BUTTON_UP,
    Right = DS5_BUTTON_RIGHT,
    Down = DS5_BUTTON_DOWN,
    Left = DS5_BUTTON_LEFT,
    EdgeFnLeft = DS5_BUTTON_EDGE_FN_LEFT,
    EdgeFnRight = DS5_BUTTON_EDGE_FN_RIGHT,
    EdgePaddleLeft = DS5_BUTTON_EDGE_PADDLE_LEFT,
    EdgePaddleRight = DS5_BUTTON_EDGE_PADDLE_RIGHT,
};

constexpr Button operator|(Button a, Button b) noexcept {
    return static_cast<Button>(static_cast<std::uint32_t>(a) | static_cast<std::uint32_t>(b));
}
constexpr Button operator&(Button a, Button b) noexcept {
    return static_cast<Button>(static_cast<std::uint32_t>(a) & static_cast<std::uint32_t>(b));
}
constexpr Button operator^(Button a, Button b) noexcept {
    return static_cast<Button>(static_cast<std::uint32_t>(a) ^ static_cast<std::uint32_t>(b));
}
constexpr Button operator~(Button a) noexcept {
    return static_cast<Button>(~static_cast<std::uint32_t>(a));
}
constexpr Button& operator|=(Button& a, Button b) noexcept { return a = a | b; }
constexpr Button& operator&=(Button& a, Button b) noexcept { return a = a & b; }
constexpr Button& operator^=(Button& a, Button b) noexcept { return a = a ^ b; }
/// True if any bit of `mask` is set in `buttons`.
constexpr bool any(Button buttons, Button mask) noexcept { return (buttons & mask) != Button::None; }

enum class TriggerSide : int { Left = DS5_TRIGGER_LEFT, Right = DS5_TRIGGER_RIGHT };
enum class Transport : int { Usb = DS5_TRANSPORT_USB, Bluetooth = DS5_TRANSPORT_BLUETOOTH };
enum class Model : std::uint32_t { DualSense = 0, DualSenseEdge = 1 };
enum class HapticsPath : std::uint32_t { Bluetooth = 0, UsbAudio = 1, RumbleFallback = 2, None = 3 };
enum class ChargeState : std::uint8_t { Discharging = 0, Charging = 1, Full = 2, Error = 3, Unknown = 4 };
enum class MuteLed : std::uint8_t { Off = 0, On = 1, Pulse = 2 };

enum class Effect : std::uint32_t {
    Footstep = DS5_EFFECT_FOOTSTEP,
    Impact = DS5_EFFECT_IMPACT,
    Hit = DS5_EFFECT_HIT,
    Explosion = DS5_EFFECT_EXPLOSION,
    Gunshot = DS5_EFFECT_GUNSHOT,
    AutomaticFire = DS5_EFFECT_AUTOMATIC_FIRE,
    Reload = DS5_EFFECT_RELOAD,
    DryFire = DS5_EFFECT_DRY_FIRE,
    Rain = DS5_EFFECT_RAIN,
    Wind = DS5_EFFECT_WIND,
    Thunder = DS5_EFFECT_THUNDER,
    Earthquake = DS5_EFFECT_EARTHQUAKE,
    Engine = DS5_EFFECT_ENGINE,
    Road = DS5_EFFECT_ROAD,
    Heartbeat = DS5_EFFECT_HEARTBEAT,
    UiTick = DS5_EFFECT_UI_TICK,
    UiConfirm = DS5_EFFECT_UI_CONFIRM,
    UiError = DS5_EFFECT_UI_ERROR,
};

enum class Surface : std::uint32_t {
    Concrete = DS5_SURFACE_CONCRETE,
    Wood = DS5_SURFACE_WOOD,
    Metal = DS5_SURFACE_METAL,
    Grass = DS5_SURFACE_GRASS,
    Gravel = DS5_SURFACE_GRAVEL,
    Sand = DS5_SURFACE_SAND,
    Snow = DS5_SURFACE_SNOW,
    Water = DS5_SURFACE_WATER,
    Mud = DS5_SURFACE_MUD,
    Ice = DS5_SURFACE_ICE,
    Glass = DS5_SURFACE_GLASS,
    Leaves = DS5_SURFACE_LEAVES,
    DrySoil = DS5_SURFACE_DRY_SOIL,
};

enum class Foot : std::uint32_t { Left = 0, Right = 1 };

enum class Gun : std::uint32_t {
    Pistol = DS5_GUN_PISTOL,
    Rifle = DS5_GUN_RIFLE,
    Shotgun = DS5_GUN_SHOTGUN,
    Smg = DS5_GUN_SMG,
    Sniper = DS5_GUN_SNIPER,
};

enum class Wave : std::uint32_t {
    Sine = DS5_WAVE_SINE,
    Square = DS5_WAVE_SQUARE,
    Triangle = DS5_WAVE_TRIANGLE,
    Saw = DS5_WAVE_SAW,
    Noise = DS5_WAVE_NOISE,
};

/// Every library effect, for iteration.
inline constexpr std::array<Effect, 18> all_effects = {
    Effect::Footstep, Effect::Impact,   Effect::Hit,        Effect::Explosion,  Effect::Gunshot,
    Effect::AutomaticFire, Effect::Reload, Effect::DryFire, Effect::Rain,       Effect::Wind,
    Effect::Thunder,  Effect::Earthquake, Effect::Engine,   Effect::Road,       Effect::Heartbeat,
    Effect::UiTick,   Effect::UiConfirm, Effect::UiError,
};

// ---------------------------------------------------------------------------------------------
// Input

struct Stick {
    float x;  ///< -1 (left) .. 1 (right)
    float y;  ///< -1 (up) .. 1 (down)
};

struct Touch {
    bool active;
    std::uint8_t id;
    std::uint16_t x;  ///< 0..1919
    std::uint16_t y;  ///< 0..1079
};

/// A snapshot of the controller's input. Same layout as ds5_input.
class Input {
public:
    Input() noexcept : raw_{} {}
    explicit Input(const ds5_input& raw) noexcept : raw_(raw) {}

    const ds5_input& raw() const noexcept { return raw_; }
    ds5_input& raw() noexcept { return raw_; }

    Button buttons() const noexcept { return static_cast<Button>(raw_.buttons); }
    /// True if every bit of `mask` is held.
    bool pressed(Button mask) const noexcept { return (buttons() & mask) == mask && mask != Button::None; }

    /// Sticks normalized to -1..1 with the centre (128) at 0. Positive y is down.
    Stick left_stick() const noexcept { return {axis(raw_.left_x), axis(raw_.left_y)}; }
    Stick right_stick() const noexcept { return {axis(raw_.right_x), axis(raw_.right_y)}; }
    /// Analog triggers, 0..1.
    float l2() const noexcept { return raw_.l2 / 255.0f; }
    float r2() const noexcept { return raw_.r2 / 255.0f; }

    /// True unless this is a reduced Bluetooth report (no motion or touch data).
    bool full() const noexcept { return raw_.full != 0; }
    std::uint8_t counter() const noexcept { return raw_.counter; }

    /// Calibrated angular velocity (pitch, yaw, roll) in degrees per second.
    std::array<float, 3> gyro_dps() const noexcept { return {raw_.gyro_dps[0], raw_.gyro_dps[1], raw_.gyro_dps[2]}; }
    /// Calibrated acceleration (x, y, z) in g.
    std::array<float, 3> accel_g() const noexcept { return {raw_.accel_g[0], raw_.accel_g[1], raw_.accel_g[2]}; }
    std::uint32_t sensor_timestamp() const noexcept { return raw_.sensor_timestamp; }

    /// Touch point 0 or 1.
    Touch touch(std::size_t index) const noexcept {
        const ds5_touch& t = raw_.touches[index < 2 ? index : 1];
        return {t.active != 0, t.id, t.x, t.y};
    }
    std::array<Touch, 2> touches() const noexcept { return {touch(0), touch(1)}; }

    int battery_percent() const noexcept { return raw_.battery_percent; }
    ChargeState charge_state() const noexcept {
        return raw_.charge_state <= 4 ? static_cast<ChargeState>(raw_.charge_state) : ChargeState::Unknown;
    }
    bool headphones() const noexcept { return raw_.headphones != 0; }
    bool external_mic() const noexcept { return raw_.external_mic != 0; }
    bool mic_muted() const noexcept { return raw_.mic_muted != 0; }

private:
    static float axis(std::uint8_t v) noexcept {
        const float f = (static_cast<float>(v) - 128.0f) / 127.0f;
        return f < -1.0f ? -1.0f : f;
    }
    ds5_input raw_;
};
static_assert(sizeof(Input) == sizeof(ds5_input), "Input must have the layout of ds5_input");
static_assert(std::is_standard_layout<Input>::value, "Input must be standard-layout");

// ---------------------------------------------------------------------------------------------
// Adaptive triggers and audio config

/// An adaptive trigger effect. Build one with a factory; parameter ranges are checked by the
/// library when the effect is encoded or applied (ds5::error, INVALID_ARGUMENT). Arguments
/// outside 0..255 throw immediately.
class TriggerEffect {
public:
    TriggerEffect() noexcept : raw_{} {}  // Off

    static TriggerEffect off() { return TriggerEffect(); }
    /// Constant resistance from `start` (zone 0..9), strength 1..8.
    static TriggerEffect feedback(int start, int strength) { return make(DS5_TRIGGER_FEEDBACK, {start, strength}); }
    /// Click wall between `start` (2..7) and `end`, strength 1..8.
    static TriggerEffect weapon(int start, int end, int strength) {
        return make(DS5_TRIGGER_WEAPON, {start, end, strength});
    }
    /// Vibration from `start` (0..9), amplitude 1..8, frequency in Hz.
    static TriggerEffect vibration(int start, int amplitude, int frequency_hz) {
        return make(DS5_TRIGGER_VIBRATION, {start, amplitude, frequency_hz});
    }
    /// Strength 0..8 for each of the 10 zones.
    static TriggerEffect multi_feedback(const std::array<std::uint8_t, 10>& strengths) {
        TriggerEffect e = make(DS5_TRIGGER_MULTI_FEEDBACK, {});
        for (std::size_t i = 0; i < 10; ++i) e.raw_.zones[i] = strengths[i];
        return e;
    }
    /// Resistance ramping from `start_strength` at `start` to `end_strength` at `end`.
    static TriggerEffect slope(int start, int end, int start_strength, int end_strength) {
        return make(DS5_TRIGGER_SLOPE, {start, end, start_strength, end_strength});
    }
    /// Vibration at `frequency_hz` with amplitude 0..8 for each of the 10 zones.
    static TriggerEffect multi_vibration(int frequency_hz, const std::array<std::uint8_t, 10>& amplitudes) {
        TriggerEffect e = make(DS5_TRIGGER_MULTI_VIBRATION, {frequency_hz});
        for (std::size_t i = 0; i < 10; ++i) e.raw_.zones[i] = amplitudes[i];
        return e;
    }
    static TriggerEffect bow(int start, int end, int strength, int snap_force) {
        return make(DS5_TRIGGER_BOW, {start, end, strength, snap_force});
    }
    static TriggerEffect galloping(int start, int end, int first_foot, int second_foot, int frequency_hz) {
        return make(DS5_TRIGGER_GALLOPING, {start, end, first_foot, second_foot, frequency_hz});
    }
    static TriggerEffect machine(int start, int end, int amplitude_a, int amplitude_b, int frequency_hz,
                                 int period) {
        return make(DS5_TRIGGER_MACHINE, {start, end, amplitude_a, amplitude_b, frequency_hz, period});
    }
    /// The 11 bytes sent as is.
    static TriggerEffect raw(const std::array<std::uint8_t, 11>& block) {
        TriggerEffect e = make(DS5_TRIGGER_RAW, {});
        for (std::size_t i = 0; i < 11; ++i) e.raw_.raw[i] = block[i];
        return e;
    }

    /// Encodes the effect into the controller's 11-byte block. Throws on invalid parameters.
    std::array<std::uint8_t, 11> encode() const {
        std::array<std::uint8_t, 11> out{};
        detail::check(ds5_trigger_encode(&raw_, out.data()));
        return out;
    }

    const ds5_trigger_effect& c() const noexcept { return raw_; }

private:
    static TriggerEffect make(ds5_trigger_mode mode, std::initializer_list<int> params) {
        TriggerEffect e;
        e.raw_.mode = static_cast<std::uint32_t>(mode);
        std::size_t i = 0;
        for (int p : params) e.raw_.p[i++] = detail::u8(p, "trigger parameter");
        return e;
    }
    ds5_trigger_effect raw_;
};

/// Audio routing and volumes. Starts from the library defaults.
struct AudioConfig : ds5_audio_config {
    AudioConfig() noexcept : ds5_audio_config() { ds5_audio_config_default(this); }
};

// ---------------------------------------------------------------------------------------------
// Haptics

/// A tone: an oscillator gliding from freq_start to freq_end, shaped by attack/hold/decay.
struct Tone {
    Wave wave = Wave::Sine;
    float freq_start = 60.0f;  ///< Hz
    float freq_end = 60.0f;    ///< Hz
    float attack = 0.005f;     ///< seconds
    float hold = 0.05f;        ///< seconds at full level
    float decay = 0.1f;        ///< seconds of exponential decay to silence
    float gain = 1.0f;         ///< 0..1
    float pan = 0.0f;          ///< -1 left .. 1 right

    static Tone steady(Wave wave, float freq_hz, float hold_seconds, float gain = 1.0f, float pan = 0.0f) {
        Tone t;
        t.wave = wave;
        t.freq_start = t.freq_end = freq_hz;
        t.hold = hold_seconds;
        t.gain = gain;
        t.pan = pan;
        return t;
    }
    static Tone glide(Wave wave, float from_hz, float to_hz, float hold_seconds, float gain = 1.0f,
                      float pan = 0.0f) {
        Tone t = steady(wave, from_hz, hold_seconds, gain, pan);
        t.freq_end = to_hz;
        return t;
    }
};

namespace detail {
template <class T, void (*Free)(T*)>
struct Deleter {
    void operator()(T* p) const noexcept { Free(p); }
};
template <class T, void (*Free)(T*)>
using Handle = std::unique_ptr<T, Deleter<T, Free>>;
}  // namespace detail

/// A playing sound or effect. Destroying the Voice releases the handle only; the sound keeps
/// playing until it ends or you call stop().
class Voice {
public:
    Voice() noexcept = default;
    Voice(Voice&&) noexcept = default;
    Voice& operator=(Voice&&) noexcept = default;
    Voice(const Voice&) = delete;
    Voice& operator=(const Voice&) = delete;

    explicit operator bool() const noexcept { return static_cast<bool>(h_); }

    void set_gain(float gain) noexcept { ds5_voice_set_gain(h_.get(), gain); }
    /// -1 left .. 1 right.
    void set_pan(float pan) noexcept { ds5_voice_set_pan(h_.get(), pan); }
    /// Higher priorities can duck lower ones. Defaults to 0.
    void set_priority(std::int32_t priority) noexcept { ds5_voice_set_priority(h_.get(), priority); }
    /// Reduce lower-priority voices by amount (0 off, 1 mute). Ramp times in seconds.
    void set_ducking(float amount, float attack, float release) noexcept {
        ds5_voice_set_ducking(h_.get(), amount, attack, release);
    }
    /// Effect parameter `index` (0..3); see ds5_effect for what each effect uses.
    void set_param(std::uint32_t index, float value) noexcept { ds5_voice_set_param(h_.get(), index, value); }
    /// Fades out over `fade_seconds` (0 stops at once).
    void stop(float fade_seconds = 0.0f) noexcept { ds5_voice_stop(h_.get(), fade_seconds); }
    /// False once the sound has ended, and for an empty Voice.
    bool playing() const noexcept { return ds5_voice_is_playing(h_.get()) != 0; }

private:
    friend class Haptics;
    explicit Voice(ds5_voice* v) noexcept : h_(v) {}
    detail::Handle<ds5_voice, ds5_voice_free> h_;
};

/// A mixer front end: a controller's haptics or speaker, an Engine, or a Session's haptics.
/// Copies of the front end are independent handles to the same mixer.
class Haptics {
public:
    Haptics() noexcept = default;
    Haptics(Haptics&&) noexcept = default;
    Haptics& operator=(Haptics&&) noexcept = default;
    Haptics(const Haptics&) = delete;
    Haptics& operator=(const Haptics&) = delete;

    explicit operator bool() const noexcept { return static_cast<bool>(h_); }

    /// A handle to this mixer that sets priority and ducking before queuing each voice.
    Haptics with_ducking(std::int32_t priority, float amount, float attack, float release) const {
        return wrap(ds5_haptics_with_ducking(h_.get(), priority, amount, attack, release), "haptics");
    }

    /// Plays a library effect; missing arguments use the effect's defaults (see ds5_effect).
    Voice play(Effect effect) { return play(effect, nullptr, 0); }
    Voice play(Effect effect, std::initializer_list<float> args) { return play(effect, args.begin(), args.size()); }
    Voice play(Effect effect, const float* args, std::size_t count) {
        ds5_voice* v = nullptr;
        detail::check(ds5_haptics_play_effect(h_.get(), static_cast<ds5_effect>(static_cast<std::uint32_t>(effect)),
                                              args, count, &v));
        return Voice(v);
    }

    // Typed helpers for the library effects.
    Voice footstep(Surface surface, Foot foot, float weight = 0.8f) {
        return play(Effect::Footstep, {static_cast<float>(surface), static_cast<float>(foot), weight});
    }
    Voice impact(float strength = 1.0f) { return play(Effect::Impact, {strength}); }
    Voice hit(float strength = 1.0f) { return play(Effect::Hit, {strength}); }
    Voice explosion(float strength = 1.0f) { return play(Effect::Explosion, {strength}); }
    Voice gunshot(Gun gun) { return play(Effect::Gunshot, {static_cast<float>(gun)}); }
    /// Loops until stopped. Param 0 changes the rate of fire.
    Voice automatic_fire(Gun gun, float rounds_per_minute = 900.0f) {
        return play(Effect::AutomaticFire, {static_cast<float>(gun), rounds_per_minute});
    }
    Voice reload() { return play(Effect::Reload); }
    Voice dry_fire() { return play(Effect::DryFire); }
    /// Looping effects below run until stopped.
    Voice rain(float intensity = 0.6f) { return play(Effect::Rain, {intensity}); }
    Voice wind(float strength = 0.7f) { return play(Effect::Wind, {strength}); }
    Voice thunder() { return play(Effect::Thunder); }
    Voice earthquake() { return play(Effect::Earthquake); }
    /// Param 0 is the rpm, param 1 the load (0..1).
    Voice engine(float rpm = 1500.0f) { return play(Effect::Engine, {rpm}); }
    /// Speed in m/s, expansion joint spacing in m. Param 0 is the speed.
    Voice road(float speed = 15.0f, float joint_spacing = 3.0f) { return play(Effect::Road, {speed, joint_spacing}); }
    Voice heartbeat(float beats_per_minute = 70.0f) { return play(Effect::Heartbeat, {beats_per_minute}); }
    Voice ui_tick() { return play(Effect::UiTick); }
    Voice ui_confirm() { return play(Effect::UiConfirm); }
    Voice ui_error() { return play(Effect::UiError); }

    Voice tone(const Tone& tone) {
        ds5_tone t{};
        t.wave = static_cast<std::uint32_t>(tone.wave);
        t.freq_start = tone.freq_start;
        t.freq_end = tone.freq_end;
        t.attack = tone.attack;
        t.hold = tone.hold;
        t.decay = tone.decay;
        t.gain = tone.gain;
        t.pan = tone.pan;
        ds5_voice* v = nullptr;
        detail::check(ds5_haptics_play_tone(h_.get(), &t, &v));
        return Voice(v);
    }

    /// Plays interleaved stereo float frames (left, right) at `rate` Hz; the data is copied.
    Voice pcm(const float* frames, std::size_t frame_count, std::uint32_t rate, bool loop = false) {
        ds5_voice* v = nullptr;
        detail::check(ds5_haptics_play_pcm(h_.get(), frames, frame_count, rate, loop ? 1 : 0, &v));
        return Voice(v);
    }
    /// `interleaved` holds (left, right) pairs; its size must be even.
    Voice pcm(const std::vector<float>& interleaved, std::uint32_t rate, bool loop = false) {
        if (interleaved.size() % 2 != 0) detail::invalid("pcm data must hold whole stereo frames");
        return pcm(interleaved.data(), interleaved.size() / 2, rate, loop);
    }

    /// Plays a WAV file from memory (PCM 8/16/24/32-bit or float; 4-channel files use channels 3-4).
    Voice wav(const std::uint8_t* data, std::size_t len, bool loop = false) {
        ds5_voice* v = nullptr;
        detail::check(ds5_haptics_play_wav(h_.get(), data, len, loop ? 1 : 0, &v));
        return Voice(v);
    }
    Voice wav(const std::vector<std::uint8_t>& data, bool loop = false) { return wav(data.data(), data.size(), loop); }

    void stop_all() noexcept { ds5_haptics_stop_all(h_.get()); }
    void set_master_gain(float gain) noexcept { ds5_haptics_set_master_gain(h_.get(), gain); }
    std::size_t active_voices() const noexcept { return ds5_haptics_active_voices(h_.get()); }

private:
    friend class Engine;
    friend class Session;
    friend class Controller;
    explicit Haptics(ds5_haptics* h) noexcept : h_(h) {}
    static Haptics wrap(ds5_haptics* h, const char* what, bool owner_valid = false) {
        if (!h) {
            throw error(owner_valid ? Status::Unsupported : Status::InvalidArgument,
                        std::string(what) + (owner_valid ? " is not available" : ": the object is empty"));
        }
        return Haptics(h);
    }
    detail::Handle<ds5_haptics, ds5_haptics_free> h_;
};

/// Renders haptics without a controller: previews, tests, custom outputs.
class Engine {
public:
    Engine() : h_(ds5_engine_new()) {
        if (!h_) detail::invalid("could not create the engine");
    }
    Engine(Engine&&) noexcept = default;
    Engine& operator=(Engine&&) noexcept = default;
    Engine(const Engine&) = delete;
    Engine& operator=(const Engine&) = delete;

    /// A new front end for playing into this engine.
    Haptics haptics() { return Haptics::wrap(ds5_engine_haptics(h_.get()), "engine"); }

    /// Renders `frame_count` interleaved stereo frames at `rate` Hz. True if anything plays.
    bool render(float* frames, std::size_t frame_count, float rate) noexcept {
        return ds5_engine_render(h_.get(), frames, frame_count, rate) != 0;
    }
    /// Fills the whole vector (size / 2 frames).
    bool render(std::vector<float>& interleaved, float rate) noexcept {
        return render(interleaved.data(), interleaved.size() / 2, rate);
    }

private:
    detail::Handle<ds5_engine, ds5_engine_free> h_;
};

// ---------------------------------------------------------------------------------------------
// Session

/// Microseconds between tick() calls while haptics play.
inline constexpr std::chrono::microseconds session_tick_interval{DS5_SESSION_TICK_US};
/// The buffer size poll() needs.
inline constexpr std::size_t max_report = DS5_MAX_REPORT;

/// The driver without I/O, for hosts with their own HID layer. Not thread-safe.
class Session {
public:
    explicit Session(Transport transport)
        : h_(ds5_session_new(static_cast<ds5_transport>(static_cast<int>(transport)))) {
        if (!h_) detail::invalid("could not create the session");
    }
    Session(Session&&) noexcept = default;
    Session& operator=(Session&&) noexcept = default;
    Session(const Session&) = delete;
    Session& operator=(const Session&) = delete;

    /// Feature reports to read right after opening: 0x05 (41 bytes), 0x20 (64), 0x09 (20).
    void handle_feature(const std::uint8_t* report, std::size_t len) noexcept {
        ds5_session_handle_feature(h_.get(), report, len);
    }
    void handle_feature(const std::vector<std::uint8_t>& report) noexcept {
        handle_feature(report.data(), report.size());
    }
    /// An input report, report ID first. Throws on a malformed report.
    void handle_input(const std::uint8_t* report, std::size_t len) {
        detail::check(ds5_session_handle_input(h_.get(), report, len));
    }
    void handle_input(const std::vector<std::uint8_t>& report) { handle_input(report.data(), report.size()); }

    Input input() const noexcept {
        Input in;
        ds5_session_input(h_.get(), &in.raw());
        return in;
    }

    /// Advances haptics by one tick. True while the host should keep ticking.
    bool tick() noexcept { return ds5_session_tick(h_.get()) != 0; }
    bool wants_tick() const noexcept { return ds5_session_wants_tick(h_.get()) != 0; }

    /// Writes the next report (report ID first) into `out`; returns its length, or 0 when there
    /// is nothing to send. `cap` must be at least max_report, otherwise this throws.
    std::size_t poll(std::uint8_t* out, std::size_t cap) {
        if (!out || cap < max_report) detail::invalid("poll needs a buffer of at least max_report bytes");
        return ds5_session_poll(h_.get(), out, cap);
    }
    /// The next report, or an empty vector when there is nothing to send.
    std::vector<std::uint8_t> poll() {
        std::array<std::uint8_t, DS5_MAX_REPORT> buf;
        const std::size_t n = poll(buf.data(), buf.size());
        return std::vector<std::uint8_t>(buf.begin(), buf.begin() + static_cast<std::ptrdiff_t>(n));
    }

    /// A new front end for the session's haptics.
    Haptics haptics() { return Haptics::wrap(ds5_session_haptics(h_.get()), "session"); }

    void set_lightbar(std::uint8_t r, std::uint8_t g, std::uint8_t b) noexcept {
        ds5_session_set_lightbar(h_.get(), r, g, b);
    }
    void set_player_leds(std::uint8_t mask, bool instant = false) noexcept {
        ds5_session_set_player_leds(h_.get(), mask, instant ? 1 : 0);
    }
    void set_mute_led(MuteLed mode) noexcept { ds5_session_set_mute_led(h_.get(), static_cast<std::uint8_t>(mode)); }
    void set_rumble(std::uint8_t low, std::uint8_t high) noexcept { ds5_session_set_rumble(h_.get(), low, high); }
    void set_trigger(TriggerSide side, const TriggerEffect& effect) {
        detail::check(ds5_session_set_trigger(h_.get(), static_cast<ds5_trigger>(static_cast<int>(side)), &effect.c()));
    }
    void set_audio(const AudioConfig& audio) noexcept { ds5_session_set_audio(h_.get(), &audio); }

private:
    detail::Handle<ds5_session, ds5_session_free> h_;
};

// ---------------------------------------------------------------------------------------------
// Devices

struct Info {
    Transport transport;
    Model model;
    std::optional<std::array<std::uint8_t, 6>> mac;  ///< Bluetooth address, display order
    std::uint16_t firmware;                          ///< e.g. 0x0630 for 06.30; 0 if unknown
    HapticsPath haptics_path;
};

/// A connected controller. Releasing it does not turn the lights or triggers off.
class Controller {
public:
    /// An empty handle.
    Controller() noexcept = default;
    Controller(Controller&&) noexcept = default;
    Controller& operator=(Controller&&) noexcept = default;
    Controller(const Controller&) = delete;
    Controller& operator=(const Controller&) = delete;

    /// Opens the first connected controller. Throws NotFound without one, Permission if denied.
    static Controller open_first() {
        ds5_controller* c = nullptr;
        detail::check(ds5_controller_open_first(&c));
        return Controller(c);
    }
    /// Like open_first(), with input grabbed from the desktop (Linux; no-op elsewhere).
    static Controller open_first_grabbed() {
        ds5_controller* c = nullptr;
        detail::check(ds5_controller_open_first_grabbed(&c));
        return Controller(c);
    }

    explicit operator bool() const noexcept { return static_cast<bool>(h_); }
    bool is_connected() const noexcept { return ds5_controller_is_connected(h_.get()) != 0; }

    Info info() const {
        ds5_info i{};
        detail::check(ds5_controller_info(h_.get(), &i));
        Info out{static_cast<Transport>(i.transport), static_cast<Model>(i.model), std::nullopt, i.firmware,
                 static_cast<HapticsPath>(i.haptics_path)};
        if (i.has_mac) out.mac = std::array<std::uint8_t, 6>{i.mac[0], i.mac[1], i.mac[2], i.mac[3], i.mac[4], i.mac[5]};
        return out;
    }

    /// The latest input state.
    Input input() const noexcept {
        Input in;
        ds5_controller_input(h_.get(), &in.raw());
        return in;
    }

    /// Copies the reports received since `cursor` into `out` (oldest first), advances the
    /// cursor and returns the count. Start with cursor 0: the first call moves it to the newest
    /// report and returns 0. Up to 512 reports are kept.
    std::size_t read_inputs(std::uint64_t& cursor, Input* out, std::size_t cap) const noexcept {
        // Input is standard-layout with ds5_input as its only member.
        return ds5_controller_read_inputs(h_.get(), &cursor, reinterpret_cast<ds5_input*>(out), cap);
    }
    /// Everything received since `cursor`, up to 512 reports.
    std::vector<Input> read_inputs(std::uint64_t& cursor) const {
        std::vector<Input> out(512);
        out.resize(read_inputs(cursor, out.data(), out.size()));
        return out;
    }

    void set_lightbar(std::uint8_t r, std::uint8_t g, std::uint8_t b) noexcept {
        ds5_controller_set_lightbar(h_.get(), r, g, b);
    }
    void set_player_leds(std::uint8_t mask, bool instant = false) noexcept {
        ds5_controller_set_player_leds(h_.get(), mask, instant ? 1 : 0);
    }
    void set_mute_led(MuteLed mode) noexcept { ds5_controller_set_mute_led(h_.get(), static_cast<std::uint8_t>(mode)); }
    void set_rumble(std::uint8_t low, std::uint8_t high) noexcept { ds5_controller_set_rumble(h_.get(), low, high); }
    void set_trigger(TriggerSide side, const TriggerEffect& effect) {
        detail::check(ds5_controller_set_trigger(h_.get(), static_cast<ds5_trigger>(static_cast<int>(side)), &effect.c()));
    }
    void set_audio(const AudioConfig& audio) noexcept { ds5_controller_set_audio(h_.get(), &audio); }

    /// New front ends for the controller's haptics and speaker.
    Haptics haptics() { return Haptics::wrap(ds5_controller_haptics(h_.get()), "controller haptics", bool(h_)); }
    Haptics speaker() { return Haptics::wrap(ds5_controller_speaker(h_.get()), "controller speaker", bool(h_)); }

    /// Microphone: mono 48 kHz floats.
    void mic_start() noexcept { ds5_controller_mic_start(h_.get()); }
    void mic_stop() noexcept { ds5_controller_mic_stop(h_.get()); }
    std::size_t mic_read(float* out, std::size_t cap) noexcept { return ds5_controller_mic_read(h_.get(), out, cap); }
    /// Up to `max_samples` samples received so far.
    std::vector<float> mic_read(std::size_t max_samples = 4800) {
        std::vector<float> out(max_samples);
        out.resize(mic_read(out.data(), out.size()));
        return out;
    }

private:
    friend class Hub;
    explicit Controller(ds5_controller* c) noexcept : h_(c) {}
    detail::Handle<ds5_controller, ds5_controller_free> h_;
};

enum class HubEventKind : std::uint32_t {
    Connected = DS5_HUB_CONNECTED,
    Reconnected = DS5_HUB_RECONNECTED,
    Disconnected = DS5_HUB_DISCONNECTED,
    OpenFailed = DS5_HUB_OPEN_FAILED,
};

struct HubEvent {
    HubEventKind kind;
    bool permission_denied = false;  ///< OpenFailed: access was denied
    /// Set for Connected, Reconnected and Disconnected; empty for OpenFailed.
    Controller controller;
    /// OpenFailed: the library's message.
    std::string message;
};

/// Watches for controllers in the background.
class Hub {
public:
    Hub() {
        ds5_hub* h = nullptr;
        detail::check(ds5_hub_new(&h));
        h_.reset(h);
    }
    Hub(Hub&&) noexcept = default;
    Hub& operator=(Hub&&) noexcept = default;
    Hub(const Hub&) = delete;
    Hub& operator=(const Hub&) = delete;

    /// The next event, if any.
    std::optional<HubEvent> poll_event() {
        ds5_hub_event ev{};
        if (!ds5_hub_poll_event(h_.get(), &ev)) return std::nullopt;
        HubEvent out{static_cast<HubEventKind>(ev.kind), ev.permission_denied != 0, Controller(ev.controller), {}};
        if (out.kind == HubEventKind::OpenFailed) out.message = ds5_last_error();
        return out;
    }

    /// The currently connected controllers (up to 32).
    std::vector<Controller> connected() {
        std::array<ds5_controller*, 32> raw{};
        const std::size_t n = ds5_hub_connected(h_.get(), raw.data(), raw.size());
        std::vector<Controller> out;
        out.reserve(n);
        for (std::size_t i = 0; i < n; ++i) out.push_back(Controller(raw[i]));
        return out;
    }

private:
    detail::Handle<ds5_hub, ds5_hub_free> h_;
};

}  // namespace ds5

#endif  // DS5_NATIVE_HPP
