/*
 * ds5-native C API.
 *
 * Native Sony DualSense support: HD haptics, adaptive triggers, motion, touch, lights and audio
 * over USB and Bluetooth. https://github.com/iamkaf/ds5-native
 *
 * Conventions
 * - Functions returning ds5_status report failure with a non-zero code; ds5_last_error() then
 *   describes it (thread-local, valid until the next call on the same thread).
 * - Every handle returned through an out-pointer is owned by the caller and released with the
 *   matching *_free function. Handles are independent: freeing one never invalidates another.
 * - All functions are thread-safe unless noted. Session functions are not: use one session
 *   from one thread at a time.
 * - Device functions (controllers, hubs, speaker, microphone) are unavailable in the
 *   WebAssembly build; the engine, session and protocol functions are available everywhere.
 *
 * Licensed under MIT OR Apache-2.0.
 */
#ifndef DS5_NATIVE_H
#define DS5_NATIVE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------------------------ */
/* Basics                                                                                      */

/* (major << 16) | (minor << 8) | patch of the library. */
uint32_t ds5_version(void);

typedef enum ds5_status {
    DS5_OK = 0,
    DS5_ERR_NOT_FOUND = 1,         /* no controller connected */
    DS5_ERR_PERMISSION = 2,        /* the OS denied access (Linux: install the udev rule) */
    DS5_ERR_IO = 3,                /* any other device error */
    DS5_ERR_INVALID_ARGUMENT = 4,  /* null pointer, out-of-range value, bad data */
    DS5_ERR_UNSUPPORTED = 5,       /* not available in this build or on this platform */
    DS5_ERR_INTERNAL = 6           /* a bug; please report it */
} ds5_status;

/* Message for the last failed call on this thread, or "" if none. Never NULL. */
const char *ds5_last_error(void);

/* ------------------------------------------------------------------------------------------ */
/* Input                                                                                       */

enum {
    DS5_BUTTON_SQUARE = 1u << 0,
    DS5_BUTTON_CROSS = 1u << 1,
    DS5_BUTTON_CIRCLE = 1u << 2,
    DS5_BUTTON_TRIANGLE = 1u << 3,
    DS5_BUTTON_L1 = 1u << 4,
    DS5_BUTTON_R1 = 1u << 5,
    DS5_BUTTON_L2 = 1u << 6,
    DS5_BUTTON_R2 = 1u << 7,
    DS5_BUTTON_CREATE = 1u << 8,
    DS5_BUTTON_OPTIONS = 1u << 9,
    DS5_BUTTON_L3 = 1u << 10,
    DS5_BUTTON_R3 = 1u << 11,
    DS5_BUTTON_PS = 1u << 12,
    DS5_BUTTON_TOUCHPAD = 1u << 13,
    DS5_BUTTON_MUTE = 1u << 14,
    DS5_BUTTON_UP = 1u << 15,
    DS5_BUTTON_RIGHT = 1u << 16,
    DS5_BUTTON_DOWN = 1u << 17,
    DS5_BUTTON_LEFT = 1u << 18,
    DS5_BUTTON_EDGE_FN_LEFT = 1u << 19,
    DS5_BUTTON_EDGE_FN_RIGHT = 1u << 20,
    DS5_BUTTON_EDGE_PADDLE_LEFT = 1u << 21,
    DS5_BUTTON_EDGE_PADDLE_RIGHT = 1u << 22
};

typedef struct ds5_touch {
    uint8_t active; /* 1 while a finger is down */
    uint8_t id;     /* increments with each new touch */
    uint16_t x;     /* 0..1919 */
    uint16_t y;     /* 0..1079 */
} ds5_touch;

typedef struct ds5_input {
    uint8_t left_x, left_y, right_x, right_y; /* 0..255, 128 centre, y down */
    uint8_t l2, r2;                           /* analog triggers 0..255 */
    uint8_t counter;                          /* increments every report */
    uint8_t full;                             /* 0 for reduced Bluetooth reports (no motion/touch) */
    uint32_t buttons;                         /* DS5_BUTTON_* */
    int16_t gyro_raw[3];                      /* pitch, yaw, roll */
    int16_t accel_raw[3];                     /* x, y, z */
    float gyro_dps[3];                        /* calibrated, degrees per second */
    float accel_g[3];                         /* calibrated, g */
    uint32_t sensor_timestamp;                /* 3 ticks per microsecond, wraps */
    ds5_touch touches[2];
    uint8_t battery_percent;                  /* 0..100 */
    uint8_t charge_state;                     /* 0 discharging, 1 charging, 2 full, 3 error, 4 unknown */
    uint8_t headphones;                       /* 1 if plugged in */
    uint8_t external_mic;                     /* 1 if a headset mic is plugged in */
    uint8_t mic_muted;                        /* 1 if muted */
    uint8_t trigger_status[2];                /* raw: [0] right, [1] left */
    uint8_t reserved;
} ds5_input;

/* ------------------------------------------------------------------------------------------ */
/* Adaptive triggers                                                                           */

typedef enum ds5_trigger { DS5_TRIGGER_LEFT = 0, DS5_TRIGGER_RIGHT = 1 } ds5_trigger;

typedef enum ds5_trigger_mode {
    DS5_TRIGGER_OFF = 0,
    DS5_TRIGGER_FEEDBACK = 1,        /* p0 start zone 0..9, p1 strength 1..8 */
    DS5_TRIGGER_WEAPON = 2,          /* p0 start 2..7, p1 end, p2 strength 1..8 */
    DS5_TRIGGER_VIBRATION = 3,       /* p0 start 0..9, p1 amplitude 1..8, p2 frequency Hz */
    DS5_TRIGGER_MULTI_FEEDBACK = 4,  /* zones[10]: strength 0..8 per zone */
    DS5_TRIGGER_SLOPE = 5,           /* p0 start, p1 end, p2 start strength, p3 end strength */
    DS5_TRIGGER_MULTI_VIBRATION = 6, /* p0 frequency Hz, zones[10]: amplitude 0..8 */
    DS5_TRIGGER_BOW = 7,             /* p0 start, p1 end, p2 strength, p3 snap force */
    DS5_TRIGGER_GALLOPING = 8,       /* p0 start, p1 end, p2 first foot, p3 second foot, p4 frequency */
    DS5_TRIGGER_MACHINE = 9,         /* p0 start, p1 end, p2 amplitude A, p3 amplitude B, p4 frequency, p5 period */
    DS5_TRIGGER_RAW = 10             /* raw[11] sent as is */
} ds5_trigger_mode;

typedef struct ds5_trigger_effect {
    uint32_t mode;    /* ds5_trigger_mode */
    uint8_t p[6];     /* parameters, see ds5_trigger_mode */
    uint8_t zones[10];
    uint8_t raw[11];
    uint8_t reserved;
} ds5_trigger_effect;

/* Encodes an effect into the controller's 11-byte block. */
ds5_status ds5_trigger_encode(const ds5_trigger_effect *effect, uint8_t out[11]);

/* ------------------------------------------------------------------------------------------ */
/* Output state                                                                                */

/* Defaults: headphones, auto mic, headphone 0x7C, speaker 0x64, mic 0x40, preamp 2, unmuted.
   Start from ds5_audio_config_default and change what you need; a zeroed struct means zero
   volume everywhere. */
typedef struct ds5_audio_config {
    uint8_t output;           /* 0 headphones, 1 left to both phones, 2 phones + speaker, 3 speaker */
    uint8_t mic_input;        /* 0 auto, 1 internal, 2 headset */
    uint8_t headphone_volume; /* 0..0x7F */
    uint8_t speaker_volume;   /* about 0x3D..0x64 */
    uint8_t mic_volume;       /* 0..0x40 */
    uint8_t speaker_preamp;   /* 0..7 */
    uint8_t mic_muted;        /* 1 to mute the microphone in hardware */
    uint8_t reserved;
} ds5_audio_config;

void ds5_audio_config_default(ds5_audio_config *out);

/* ------------------------------------------------------------------------------------------ */
/* Haptics and audio                                                                           */

/* A mixer front end: the controller's haptics, its speaker, or an offline engine. */
typedef struct ds5_haptics ds5_haptics;
/* A playing sound or effect. Releasing the handle does not stop it. */
typedef struct ds5_voice ds5_voice;

typedef enum ds5_effect {
    DS5_EFFECT_FOOTSTEP = 0,       /* args: surface (ds5_surface), foot (0 left, 1 right), weight 0..1 */
    DS5_EFFECT_IMPACT = 1,         /* args: strength 0..1 */
    DS5_EFFECT_HIT = 2,            /* args: strength 0..1 */
    DS5_EFFECT_EXPLOSION = 3,      /* args: strength 0..1 */
    DS5_EFFECT_GUNSHOT = 4,        /* args: gun (ds5_gun) */
    DS5_EFFECT_AUTOMATIC_FIRE = 5, /* args: gun, rounds per minute. param 0: rounds per minute */
    DS5_EFFECT_RELOAD = 6,
    DS5_EFFECT_DRY_FIRE = 7,
    DS5_EFFECT_RAIN = 8,           /* args: intensity 0..1. param 0: intensity scale */
    DS5_EFFECT_WIND = 9,           /* args: strength 0..1. param 0: strength scale */
    DS5_EFFECT_THUNDER = 10,
    DS5_EFFECT_EARTHQUAKE = 11,    /* param 0: strength scale */
    DS5_EFFECT_ENGINE = 12,        /* args: rpm. param 0: rpm, param 1: load 0..1 */
    DS5_EFFECT_ROAD = 13,          /* args: speed m/s, joint spacing m. param 0: speed */
    DS5_EFFECT_HEARTBEAT = 14,     /* args: beats per minute. param 0: bpm */
    DS5_EFFECT_UI_TICK = 15,
    DS5_EFFECT_UI_CONFIRM = 16,
    DS5_EFFECT_UI_ERROR = 17,
    DS5_EFFECT_OSCILLATOR = 18     /* args: wave (ds5_wave, not noise), Hz. param 0: Hz, param 1: level 0..1 */
} ds5_effect;

typedef enum ds5_surface {
    DS5_SURFACE_CONCRETE = 0, DS5_SURFACE_WOOD, DS5_SURFACE_METAL, DS5_SURFACE_GRASS,
    DS5_SURFACE_GRAVEL, DS5_SURFACE_SAND, DS5_SURFACE_SNOW, DS5_SURFACE_WATER, DS5_SURFACE_MUD,
    DS5_SURFACE_ICE, DS5_SURFACE_GLASS, DS5_SURFACE_LEAVES, DS5_SURFACE_DRY_SOIL
} ds5_surface;

typedef enum ds5_gun {
    DS5_GUN_PISTOL = 0, DS5_GUN_RIFLE, DS5_GUN_SHOTGUN, DS5_GUN_SMG, DS5_GUN_SNIPER
} ds5_gun;

typedef enum ds5_wave { DS5_WAVE_SINE = 0, DS5_WAVE_SQUARE, DS5_WAVE_TRIANGLE, DS5_WAVE_SAW, DS5_WAVE_NOISE } ds5_wave;

/* A tone: an oscillator gliding from freq_start to freq_end, shaped by attack/hold/decay. */
typedef struct ds5_tone {
    uint32_t wave;    /* ds5_wave */
    float freq_start; /* Hz */
    float freq_end;   /* Hz; equal to freq_start for a steady tone */
    float attack;     /* seconds */
    float hold;       /* seconds at full level */
    float decay;      /* seconds of exponential decay to silence */
    float gain;       /* 0..1 */
    float pan;        /* -1 left .. 1 right */
} ds5_tone;

/* A new handle to the same mixer. Voices played through it have these settings from
 * the first frame. Times are in seconds. Release the handle with ds5_haptics_free. */
ds5_haptics *ds5_haptics_with_ducking(const ds5_haptics *h, int32_t priority, float amount,
                                       float attack, float release);

/* Plays a library effect with up to `nargs` arguments (missing ones use defaults). */
ds5_status ds5_haptics_play_effect(ds5_haptics *h, ds5_effect effect, const float *args,
                                   size_t nargs, ds5_voice **voice);
/* Plays a tone. */
ds5_status ds5_haptics_play_tone(ds5_haptics *h, const ds5_tone *tone, ds5_voice **voice);
/* Plays interleaved stereo float frames (left, right) at `rate` Hz; copies the data. */
ds5_status ds5_haptics_play_pcm(ds5_haptics *h, const float *frames, size_t frame_count,
                                uint32_t rate, int loop, ds5_voice **voice);
/* Plays a WAV file from memory (PCM 8/16/24/32-bit or float; 4-channel files use channels 3-4). */
ds5_status ds5_haptics_play_wav(ds5_haptics *h, const uint8_t *data, size_t len, int loop,
                                ds5_voice **voice);
void ds5_haptics_stop_all(ds5_haptics *h);
void ds5_haptics_set_master_gain(ds5_haptics *h, float gain);
size_t ds5_haptics_active_voices(const ds5_haptics *h);
void ds5_haptics_free(ds5_haptics *h);

/* `voice` may be NULL in the play functions when no handle is needed. */
void ds5_voice_set_gain(ds5_voice *v, float gain);
void ds5_voice_set_pan(ds5_voice *v, float pan);
/* Higher priorities can duck lower ones. Defaults to 0. */
void ds5_voice_set_priority(ds5_voice *v, int32_t priority);
/* Reduce lower-priority voices by amount (0 off, 1 mute). Ramp times in seconds. */
void ds5_voice_set_ducking(ds5_voice *v, float amount, float attack, float release);
/* index 0..3. Until a parameter is first set the effect plays as created (rates and speeds
 * from its arguments, scales and levels at 1); after that the value means what it says, 0
 * included. Non-finite values are ignored. */
void ds5_voice_set_param(ds5_voice *v, uint32_t index, float value);
void ds5_voice_stop(ds5_voice *v, float fade_seconds);
int ds5_voice_is_playing(const ds5_voice *v);
void ds5_voice_free(ds5_voice *v);

/* ------------------------------------------------------------------------------------------ */
/* Offline engine: render haptics without a controller (previews, tests, custom outputs)      */

typedef struct ds5_engine ds5_engine;

ds5_engine *ds5_engine_new(void);
/* A front end for playing into this engine (free it with ds5_haptics_free). */
ds5_haptics *ds5_engine_haptics(ds5_engine *e);
/* Renders `frame_count` interleaved stereo frames at `rate` Hz. Returns 1 if anything plays. */
int ds5_engine_render(ds5_engine *e, float *frames, size_t frame_count, float rate);
void ds5_engine_free(ds5_engine *e);

/* ------------------------------------------------------------------------------------------ */
/* Session: the driver without I/O, for hosts with their own HID layer (WebHID, engines)      */

typedef struct ds5_session ds5_session;

typedef enum ds5_transport { DS5_TRANSPORT_USB = 0, DS5_TRANSPORT_BLUETOOTH = 1 } ds5_transport;

/* Microseconds between ds5_session_tick calls while haptics play (10667). */
#define DS5_SESSION_TICK_US 10667
/* Size of the buffer ds5_session_poll needs. */
#define DS5_MAX_REPORT 547

/* Not thread-safe: use one session from one thread at a time. */
ds5_session *ds5_session_new(ds5_transport transport);
void ds5_session_free(ds5_session *s);
/* Feature reports to read right after opening, with sizes: 0x05 (41), 0x20 (64), 0x09 (20). */
void ds5_session_handle_feature(ds5_session *s, const uint8_t *report, size_t len);
/* An input report, report ID first. */
ds5_status ds5_session_handle_input(ds5_session *s, const uint8_t *report, size_t len);
void ds5_session_input(const ds5_session *s, ds5_input *out);
/* Advances haptics by one tick; returns 1 while the host should keep ticking. */
int ds5_session_tick(ds5_session *s);
/* 1 if haptics need ticking now. */
int ds5_session_wants_tick(const ds5_session *s);
/* Writes the next report (report ID first) into `out`; returns its length, or 0 when there is
   nothing to send. `cap` must be at least DS5_MAX_REPORT (otherwise 0 is returned and
   ds5_last_error explains). Call after each tick and after output changes. */
size_t ds5_session_poll(ds5_session *s, uint8_t *out, size_t cap);
/* Copies the last haptics block rendered by ds5_session_tick (up to `cap` interleaved stereo
   frames, 32 at most) for visualization; returns the frame count. */
size_t ds5_session_last_block(const ds5_session *s, float *out, size_t cap);
/* A front end for the session's haptics (free with ds5_haptics_free). */
ds5_haptics *ds5_session_haptics(ds5_session *s);
void ds5_session_set_lightbar(ds5_session *s, uint8_t r, uint8_t g, uint8_t b);
void ds5_session_set_player_leds(ds5_session *s, uint8_t mask, int instant);
void ds5_session_set_mute_led(ds5_session *s, uint8_t mode); /* 0 off, 1 on, 2 pulse */
void ds5_session_set_rumble(ds5_session *s, uint8_t low, uint8_t high);
ds5_status ds5_session_set_trigger(ds5_session *s, ds5_trigger which,
                                   const ds5_trigger_effect *effect);
void ds5_session_set_audio(ds5_session *s, const ds5_audio_config *audio);

/* ------------------------------------------------------------------------------------------ */
/* Devices (native builds only)                                                                */

typedef struct ds5_controller ds5_controller;
typedef struct ds5_hub ds5_hub;

typedef struct ds5_info {
    uint32_t transport;      /* ds5_transport */
    uint32_t model;          /* 0 DualSense, 1 DualSense Edge */
    uint8_t mac[6];          /* Bluetooth address, display order */
    uint8_t has_mac;
    uint8_t reserved;
    uint16_t firmware;       /* update version, e.g. 0x0630 for 06.30; 0 if unknown */
    uint32_t haptics_path;   /* 0 Bluetooth, 1 USB audio, 2 rumble fallback, 3 none */
} ds5_info;

/* Opens the first connected controller. */
ds5_status ds5_controller_open_first(ds5_controller **out);
/* Opens the first controller with input grabbed from the desktop (Linux; no-op elsewhere). */
ds5_status ds5_controller_open_first_grabbed(ds5_controller **out);
void ds5_controller_free(ds5_controller *c);
int ds5_controller_is_connected(const ds5_controller *c);
/* Nonzero if both handles share a controller, even after disconnection. Null never matches. */
int ds5_controller_same_as(const ds5_controller *a, const ds5_controller *b);
ds5_status ds5_controller_info(const ds5_controller *c, ds5_info *out);
void ds5_controller_input(const ds5_controller *c, ds5_input *out);
/* Copies the reports received since *cursor into out (oldest first) and advances the cursor;
   returns the count. With *cursor == 0 the cursor is set to the newest report and 0 is
   returned, so the next call returns what arrives after it. Up to 512 reports are kept. */
size_t ds5_controller_read_inputs(const ds5_controller *c, uint64_t *cursor, ds5_input *out,
                                  size_t cap);
void ds5_controller_set_lightbar(ds5_controller *c, uint8_t r, uint8_t g, uint8_t b);
void ds5_controller_set_player_leds(ds5_controller *c, uint8_t mask, int instant);
void ds5_controller_set_mute_led(ds5_controller *c, uint8_t mode);
void ds5_controller_set_rumble(ds5_controller *c, uint8_t low, uint8_t high);
ds5_status ds5_controller_set_trigger(ds5_controller *c, ds5_trigger which,
                                      const ds5_trigger_effect *effect);
void ds5_controller_set_audio(ds5_controller *c, const ds5_audio_config *audio);
/* The controller's haptics and speaker (free each with ds5_haptics_free). Never NULL for a
   valid controller. */
ds5_haptics *ds5_controller_haptics(ds5_controller *c);
ds5_haptics *ds5_controller_speaker(ds5_controller *c);
/* Microphone: mono 48 kHz floats. */
void ds5_controller_mic_start(ds5_controller *c);
void ds5_controller_mic_stop(ds5_controller *c);
size_t ds5_controller_mic_read(ds5_controller *c, float *out, size_t cap);

typedef enum ds5_hub_event_kind {
    DS5_HUB_CONNECTED = 0,
    DS5_HUB_RECONNECTED = 1,
    DS5_HUB_DISCONNECTED = 2,
    DS5_HUB_OPEN_FAILED = 3
} ds5_hub_event_kind;

typedef struct ds5_hub_event {
    uint32_t kind;              /* ds5_hub_event_kind */
    uint32_t permission_denied; /* OPEN_FAILED: 1 if access was denied */
    ds5_controller *controller; /* owned by the caller (free it); set for CONNECTED, RECONNECTED
                                   and DISCONNECTED, NULL for OPEN_FAILED (see ds5_last_error) */
} ds5_hub_event;

/* Starts watching for controllers in the background. */
ds5_status ds5_hub_new(ds5_hub **out);
void ds5_hub_free(ds5_hub *h);
/* Takes the next event; returns 1 if one was written to *out. */
int ds5_hub_poll_event(ds5_hub *h, ds5_hub_event *out);
/* Writes up to `cap` connected controllers (each to be freed); returns how many were written. */
size_t ds5_hub_connected(ds5_hub *h, ds5_controller **out, size_t cap);

/* ------------------------------------------------------------------------------------------ */
/* Memory helpers for hosts without malloc access (the WebAssembly build)                     */

uint8_t *ds5_alloc(size_t len);
void ds5_dealloc(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* DS5_NATIVE_H */
