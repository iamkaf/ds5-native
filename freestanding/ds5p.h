/* ds5p.h: the DualSense's protocol in freestanding C.

   The wire formats of crates/ds5-native/src/protocol and the I/O-free
   driver of session.rs, for programs that cannot carry Rust's standard
   library: no OS calls, no allocation, no floating point and no C
   library; the only include is <stdint.h>. It turns bytes into values and
   values into bytes, and leaves the device to its caller, who reads input
   reports, writes output reports and reads two feature reports. Every byte
   it writes is the Rust crate's for the same input: tests/freestanding.rs
   checks them side by side.

   What is here: the Bluetooth CRC, the input report read (buttons, sticks,
   triggers, motion, touch, battery), the adaptive trigger effects, the
   output report written (rumble, triggers, lightbar, player LEDs, mute
   LED, audio routing, power), the Bluetooth haptics report (3 kHz PCM),
   the USB audio stream's layout and 3 kHz haptics upsampled into it, the
   calibration and firmware feature reports, and a session that sends only
   what changed, holds the lights back while a Bluetooth controller plays
   its pairing animation, and streams haptics blocks. Not here: the mixer
   and the effects (haptics/), opening audio devices, Opus, and discovery. */

#ifndef DS5P_H
#define DS5P_H

#include <stdint.h>

#define DS5P_VENDOR    0x054c   /* Sony */
#define DS5P_DUALSENSE 0x0ce6
#define DS5P_EDGE      0x0df2   /* DualSense Edge */

int ds5p_is_dualsense(uint16_t vendor, uint16_t product);

/* ---- the Bluetooth CRC (crc.rs) ---- */

/* Bluetooth reports end in a little-endian CRC-32 (zlib's) over a seed
   byte, which depends on the direction, then the report but its last four
   bytes. */
#define DS5P_SEED_INPUT   0xa1
#define DS5P_SEED_OUTPUT  0xa2
#define DS5P_SEED_FEATURE 0xa3

uint32_t ds5p_crc32(uint8_t seed, const uint8_t *p, uint32_t n);
void     ds5p_seal(uint8_t seed, uint8_t *report, uint32_t n);          /* the CRC into the last 4 of n bytes */
int      ds5p_verify(uint8_t seed, const uint8_t *report, uint32_t n);  /* 1 if the CRC holds */

/* ---- input (input.rs) ---- */

/* USB sends report 0x01, 64 bytes; Bluetooth 0x31, 78, with a sequence
   byte first and a CRC last, or, until a feature report is read, a reduced
   0x01 of 10 bytes: sticks, buttons and triggers. */
#define DS5P_INPUT_USB     64
#define DS5P_INPUT_BT      78
#define DS5P_INPUT_REDUCED 10
#define DS5P_TOUCH_W       1920   /* the touchpad, in its units */
#define DS5P_TOUCH_H       1080

#define DS5P_SQUARE   (1u << 0)
#define DS5P_CROSS    (1u << 1)
#define DS5P_CIRCLE   (1u << 2)
#define DS5P_TRIANGLE (1u << 3)
#define DS5P_L1       (1u << 4)
#define DS5P_R1       (1u << 5)
#define DS5P_L2       (1u << 6)    /* pulled past its threshold */
#define DS5P_R2       (1u << 7)
#define DS5P_CREATE   (1u << 8)
#define DS5P_OPTIONS  (1u << 9)
#define DS5P_L3       (1u << 10)
#define DS5P_R3       (1u << 11)
#define DS5P_PS       (1u << 12)
#define DS5P_TOUCHPAD (1u << 13)   /* the touchpad, pressed */
#define DS5P_MUTE     (1u << 14)
#define DS5P_UP       (1u << 15)
#define DS5P_RIGHT    (1u << 16)
#define DS5P_DOWN     (1u << 17)
#define DS5P_LEFT     (1u << 18)
#define DS5P_EDGE_FN_LEFT      (1u << 19)
#define DS5P_EDGE_FN_RIGHT     (1u << 20)
#define DS5P_EDGE_PADDLE_LEFT  (1u << 21)
#define DS5P_EDGE_PADDLE_RIGHT (1u << 22)

#define DS5P_DISCHARGING 0
#define DS5P_CHARGING    1
#define DS5P_FULL        2
#define DS5P_CHARGE_ERROR 3        /* paused: temperature or voltage out of range */
#define DS5P_CHARGE_UNKNOWN 4      /* a state not known here; charge_raw has it */

struct ds5p_touch {
    uint8_t  active;               /* a finger is down */
    uint8_t  id;                   /* goes up with each new touch */
    uint16_t x, y;                 /* 0 to DS5P_TOUCH_W - 1 and _H - 1 */
};

struct ds5p_input {
    uint8_t  lx, ly, rx, ry;       /* 0 left or up, 255 right or down, about 128 centred */
    uint8_t  l2, r2;               /* 0 to 255 */
    uint8_t  counter;              /* the controller's, one more each report */
    uint8_t  full;                 /* a full report; a reduced one leaves the rest at rest */
    uint32_t buttons;              /* DS5P_*, the d-pad as four */
    int16_t  gyro[3];              /* raw: pitch, yaw, roll (ds5p_gyro16) */
    int16_t  accel[3];             /* raw: x, y, z (ds5p_accel8192) */
    uint32_t timestamp;            /* the motion sensors' clock, 1/3 us a unit; it wraps */
    struct ds5p_touch touch[2];
    uint8_t  trigger_status[2];    /* the right's, then the left's, raw */
    uint8_t  battery;              /* 0 to 100, in tens */
    uint8_t  charge;               /* DS5P_DISCHARGING ... */
    uint8_t  charge_raw;           /* the state's nibble */
    uint8_t  headphones, mic, muted;   /* the jack's headphones and microphone; the mic muted */
};

#define DS5P_OK        0
#define DS5P_UNKNOWN  -1           /* not an input report known here */
#define DS5P_TRUNCATED -2
#define DS5P_BADCRC   -3
#define DS5P_MICAUDIO -4           /* microphone audio, which shares 0x31 with the pad's state */

/* Any input report, USB or Bluetooth, full or reduced, its ID first, into
   *s: DS5P_OK, or an error and *s as it was. */
int ds5p_parse(const uint8_t *report, uint32_t n, struct ds5p_input *s);

/* ---- adaptive triggers (trigger.rs) ---- */

/* Each trigger takes an 11-byte block: a mode and its parameters. Travel
   is ten zones, 0 released to 9 pulled, strengths 1 to 8. Each returns 0,
   or -1 when a parameter is out of range, leaving out as it was; an effect
   that makes no force (a strength of 0) encodes as off, as the console's
   SDK does. The encodings follow John "Nielk1" Klein's notes. */
#define DS5P_TRIGGER 11

int ds5p_trigger_off(uint8_t out[DS5P_TRIGGER]);
int ds5p_trigger_feedback(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t strength);
int ds5p_trigger_weapon(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t strength);
int ds5p_trigger_vibration(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t amplitude, uint8_t frequency);
int ds5p_trigger_multi_feedback(uint8_t out[DS5P_TRIGGER], const uint8_t zones[10]);
int ds5p_trigger_slope(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t start_strength,
                       uint8_t end_strength);
int ds5p_trigger_multi_vibration(uint8_t out[DS5P_TRIGGER], uint8_t frequency, const uint8_t amplitude[10]);
int ds5p_trigger_bow(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t strength, uint8_t snap);
int ds5p_trigger_galloping(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t first_foot,
                           uint8_t second_foot, uint8_t frequency);
int ds5p_trigger_machine(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t amplitude_a,
                         uint8_t amplitude_b, uint8_t frequency, uint8_t period);

/* ---- output (output.rs) ---- */

/* USB sends report 0x02, 48 bytes (64 for an Edge); Bluetooth 0x31, 78,
   with a sequence, a tag and a CRC. Both carry one 47-byte block. Each
   group in it has a flag, and the controller applies only the flagged
   ones, so a group the program does not own is left to the system. */
#define DS5P_COMMON     47
#define DS5P_OUTPUT_USB 48
#define DS5P_OUTPUT_EDGE 64
#define DS5P_OUTPUT_BT  78

#define DS5P_OWN_LIGHTBAR 0x01u    /* which groups of ds5p_output are set; the rest are the system's */
#define DS5P_OWN_LEDS     0x02u
#define DS5P_OWN_BRIGHTNESS 0x04u
#define DS5P_OWN_MUTE     0x08u
#define DS5P_OWN_AUDIO    0x10u
#define DS5P_OWN_POWER    0x20u

struct ds5p_output {
    uint8_t low, high;             /* the rumble: the left, strong motor and the right; any but 0 silences haptics */
    uint8_t left[DS5P_TRIGGER];    /* the triggers' blocks (ds5p_trigger_*) */
    uint8_t right[DS5P_TRIGGER];
    uint8_t own;                   /* DS5P_OWN_* */
    uint8_t r, g, b;               /* the lightbar */
    uint8_t leds, instant;         /* the player LEDs, bit n the nth from the left; switched at once, not faded */
    uint8_t brightness;            /* the LEDs': 0 high, 1 medium, 2 low */
    uint8_t mute;                  /* the mute button's LED: 0 off, 1 on, 2 pulsing */
    uint8_t path;                  /* the audio: 0 headphones, 1 their left to both, 2 and the right to the speaker, 3 speaker */
    uint8_t mic_input;             /* 0 the controller's choice, 1 its own, 2 the headset's */
    uint8_t headphone_volume, speaker_volume, mic_volume, preamp, mic_muted;
    uint8_t grips, triggers;       /* the power cut, 0 none to 7, in eighths */
};

/* The state at rest: triggers off, nothing else owned, as Rust's default. */
void ds5p_output_init(struct ds5p_output *o);
/* The common block for now, flagging only what differs from prev; prev 0
   sends every group now owns. The rumble's flags follow the rumble: set
   while it is not 0, and clear to stop it and give the actuators back to
   haptics. v2: the firmware takes the newer rumble flag (2.21 on);
   release: take the lights over from the firmware's animation. */
void ds5p_encode(const struct ds5p_output *now, const struct ds5p_output *prev, int v2, int release,
                 uint8_t c[DS5P_COMMON]);
uint32_t ds5p_usb_report(const uint8_t c[DS5P_COMMON], int edge, uint8_t *report);   /* its length */
void ds5p_bt_report(const uint8_t c[DS5P_COMMON], uint8_t seq, uint8_t report[DS5P_OUTPUT_BT]);

/* ---- haptics over Bluetooth (bt_audio.rs) ---- */

/* Report 0x32 carries 32 stereo frames of signed 8-bit PCM at 3 kHz, the
   left grip then the right, after a sub-packet that sets the stream up. */
#define DS5P_HAPTICS_RATE  3000
#define DS5P_BLOCK         32      /* frames a report */
#define DS5P_HAPTICS_REPORT 142
#define DS5P_DEPTH_LOW      0x10   /* the controller's buffer: about 28 ms before it plays */
#define DS5P_DEPTH_BALANCED 0x20   /* about 40 ms */
#define DS5P_DEPTH_SAFE     0x40   /* 50 to 75 ms */

/* A 16-bit sample as 8 bits: round(s * 127 / 32768), half away from 0. */
int8_t ds5p_quantize(int16_t s);
/* seq: the 4-bit sequence output reports share; counter: the stream's own. */
void ds5p_haptics_report(const int8_t frames[2 * DS5P_BLOCK], uint8_t seq, uint8_t counter, uint8_t depth,
                         int mic, uint8_t report[DS5P_HAPTICS_REPORT]);

/* ---- haptics over USB (usb_audio.rs) ---- */

/* Over USB the controller is also a sound card: 48 kHz, four channels of
   signed 16-bit PCM, eight bytes a frame, the speaker and the headphone
   jack's left and right, then the left grip's actuator and the right's. A
   host plays haptics there itself, with the session's external set so
   that it sends no rumble for them. */
#define DS5P_USB_RATE     48000
#define DS5P_USB_CHANNELS 4
#define DS5P_USB_HAPTICS  2        /* the left actuator's channel, from 0; the right's is the next */
#define DS5P_USB_FRAME    8        /* bytes a frame */
#define DS5P_UPSAMPLE_MAX 131071   /* the highest device rate an upsampler takes */

/* 3 kHz frames, as Bluetooth carries them, as frames of a device's rate,
   by straight lines between them: each input frame is reached one input
   frame late, so a stream fed block by block is continuous. */
struct ds5p_upsampler {
    uint32_t rate, phase;
    int16_t  last[2];
};

/* From silence, to a device of rate frames a second (above
   DS5P_UPSAMPLE_MAX taken as it). */
void ds5p_upsampler_init(struct ds5p_upsampler *u, uint32_t rate);
/* n frames at 3 kHz, the left actuator then the right (in 0: n frames of
   silence), into out as frames of DS5P_USB_CHANNELS at the device's rate:
   0 on the speaker's channels, the actuators on DS5P_USB_HAPTICS and the
   next. Returns how many; out holds n * rate / 3000 + 1 frames at least. */
uint32_t ds5p_upsample(struct ds5p_upsampler *u, const int16_t *in, uint32_t n, int16_t *out);

/* ---- feature reports (feature.rs) ---- */

/* Read 0x05 (41 bytes) and 0x20 (64) after opening, the ID in the
   buffer's first byte; reading 0x05 also switches a Bluetooth controller to
   full input reports. Over Bluetooth each ends in a CRC
   (DS5P_SEED_FEATURE). */
#define DS5P_FEATURE_CALIBRATION 0x05
#define DS5P_FEATURE_CALIBRATION_SIZE 41
#define DS5P_FEATURE_FIRMWARE 0x20
#define DS5P_FEATURE_FIRMWARE_SIZE 64

/* The motion sensors' calibration, as whole numbers: degrees a second =
   raw * gyro_num / gyro_den; g = (raw - accel_bias) * 2 / accel_range. */
struct ds5p_calibration {
    int32_t gyro_num[3], gyro_den[3];
    int32_t accel_bias[3], accel_range[3];
};

void ds5p_calibration_init(struct ds5p_calibration *c);   /* nominal: what a controller with none gets */
/* 0, or -1 and *c as it was. Axes with nonsense keep their nominal values. */
int  ds5p_calibration(const uint8_t *report, uint32_t n, struct ds5p_calibration *c);
int16_t ds5p_gyro16(const struct ds5p_calibration *c, int axis, int16_t raw);      /* degrees a second times 16 */
int16_t ds5p_accel8192(const struct ds5p_calibration *c, int axis, int16_t raw);   /* g times 8192 */
/* The update version, 0x0630 for 06.30, or -1. 0x0215 and later take the
   newer rumble flag. */
int32_t ds5p_firmware(const uint8_t *report, uint32_t n);

/* ---- a session (session.rs) ---- */

/* One controller's driver without I/O. Set out as the program wants it,
   give it each input report's state, and call ds5p_poll after each change
   and each haptics block until it returns 0, writing each report it makes.
   Bluetooth streams haptics, one block each 32 frames of time while it
   streams (ds5p_tick); USB plays them as rumble instead, each block's peak
   on its side, unless the host plays them on the controller's audio device
   (external, as Rust's SessionHaptics::External): then ds5p_tick does
   nothing, and the rumble is only what out asks for. */
struct ds5p_session {
    struct ds5p_output out;        /* what the program wants: change it freely */
    struct ds5p_output sent;       /* what the controller was last sent */
    uint8_t  bt, edge;             /* Bluetooth; an Edge, whose USB report is longer */
    uint8_t  v2;                   /* the newer rumble flag (1 until the firmware says) */
    uint8_t  depth;                /* DS5P_DEPTH_*, DS5P_DEPTH_LOW unless set */
    uint8_t  has_sent, released;   /* sent holds something; the lights are taken over */
    uint8_t  seq, counter, streaming, pending;
    uint8_t  fb_low, fb_high;      /* USB: the last block's rumble */
    uint8_t  external;             /* USB: the host plays the haptics (DS5P_USB_*); 0 unless set */
    uint32_t timestamp;            /* the last input's motion clock, 0 before one and after ds5p_resend */
    uint32_t silent, tail;         /* blocks with nothing playing so far; after how many it stops (24) */
    int16_t  block[2 * DS5P_BLOCK];
};

void ds5p_session_init(struct ds5p_session *s, int bt, int edge);
void ds5p_session_input(struct ds5p_session *s, const struct ds5p_input *in);
/* One block's time: its 32 frames (0 for silence), whether anything was
   playing as it began, and whether it still plays at its end. Returns
   whether to go on ticking; a Bluetooth stream sends 24 silent blocks after
   the last sound, then stops. */
int ds5p_tick(struct ds5p_session *s, const int16_t frames[2 * DS5P_BLOCK], int active, int playing);
/* The next report to send into report (DS5P_HAPTICS_REPORT bytes at
   least): its length, or 0 when there is nothing to send. */
uint32_t ds5p_poll(struct ds5p_session *s, uint8_t *report);
/* Forget what was sent, so the next poll sends every owned group: call it
   after a reconnection. Over Bluetooth the lights then wait again, as in a
   new session, for an input given after it that shows the pairing
   animation over. */
void ds5p_resend(struct ds5p_session *s);

#endif
