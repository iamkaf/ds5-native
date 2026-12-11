/* ds5p.c: the DualSense's protocol in freestanding C (ds5p.h). Each part
   follows its Rust file, named above it, line for line where it can. Its
   own names begin ds5p__, so a program may include this file whole. */

#include "ds5p.h"

int ds5p_is_dualsense(uint16_t vendor, uint16_t product)
{
    return vendor == DS5P_VENDOR && (product == DS5P_DUALSENSE || product == DS5P_EDGE);
}

static void ds5p__put16(uint8_t *p, uint32_t v) { p[0] = (uint8_t)v, p[1] = (uint8_t)(v >> 8); }
static int16_t ds5p__le16(const uint8_t *p) { return (int16_t)(p[0] | p[1] << 8); }
static uint32_t ds5p__le32(const uint8_t *p) { return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }

/* ---- crc.rs: bit by bit, which is a kilobyte smaller than its table ---- */

static uint32_t ds5p__crc_update(uint32_t crc, const uint8_t *p, uint32_t n)
{
    while (n--) {
        crc ^= *p++;
        for (int k = 0; k < 8; k++) crc = crc >> 1 ^ (0xedb88320u & -(crc & 1));
    }
    return crc;
}

uint32_t ds5p_crc32(uint8_t seed, const uint8_t *p, uint32_t n)
{
    return ~ds5p__crc_update(ds5p__crc_update(~0u, &seed, 1), p, n);
}

void ds5p_seal(uint8_t seed, uint8_t *report, uint32_t n)
{
    uint32_t crc = ds5p_crc32(seed, report, n - 4);
    ds5p__put16(report + n - 4, crc);
    ds5p__put16(report + n - 2, crc >> 16);
}

int ds5p_verify(uint8_t seed, const uint8_t *report, uint32_t n)
{
    return n >= 5 && ds5p_crc32(seed, report, n - 4) == ds5p__le32(report + n - 4);
}

/* ---- input.rs ---- */

static uint32_t ds5p__buttons(uint8_t b0, uint8_t b1, uint8_t b2)
{
    static const uint8_t hat[8] = { 1, 1 | 2, 2, 4 | 2, 4, 4 | 8, 8, 1 | 8 };   /* up, right, down, left */
    uint32_t out = (b0 >> 4) | (uint32_t)b1 << 4 | (uint32_t)(b2 & 7) << 12 | (uint32_t)(b2 >> 4) << 19;
    if ((b0 & 15) < 8) out |= (uint32_t)hat[b0 & 15] << 15;
    return out;
}

static void ds5p__touch(const uint8_t *b, struct ds5p_touch *t)
{
    t->active = !(b[0] & 0x80);
    t->id = b[0] & 0x7f;
    t->x = (uint16_t)(b[1] | (b[2] & 15) << 8);
    t->y = (uint16_t)(b[2] >> 4 | b[3] << 4);
}

static void ds5p__payload(const uint8_t *p, struct ds5p_input *s)
{
    uint8_t level = p[52] & 15, state = p[52] >> 4;
    s->lx = p[0], s->ly = p[1], s->rx = p[2], s->ry = p[3];
    s->l2 = p[4], s->r2 = p[5];
    s->counter = p[6];
    s->buttons = ds5p__buttons(p[7], p[8], p[9]);
    s->full = 1;
    for (int i = 0; i < 3; i++) s->gyro[i] = ds5p__le16(p + 15 + 2 * i), s->accel[i] = ds5p__le16(p + 21 + 2 * i);
    s->timestamp = ds5p__le32(p + 27);
    ds5p__touch(p + 32, &s->touch[0]);
    ds5p__touch(p + 36, &s->touch[1]);
    s->trigger_status[0] = p[41], s->trigger_status[1] = p[42];
    s->charge_raw = state;
    s->charge = state <= 2 ? state : state == 10 || state == 11 || state == 15 ? DS5P_CHARGE_ERROR
                                                                             : DS5P_CHARGE_UNKNOWN;
    s->battery = s->charge == DS5P_FULL ? 100 : level * 10 + 5 > 100 ? 100 : (uint8_t)(level * 10 + 5);
    s->headphones = p[53] & 1;
    s->mic = p[53] >> 1 & 1;
    s->muted = p[53] >> 2 & 1;
}

int ds5p_parse(const uint8_t *r, uint32_t n, struct ds5p_input *s)
{
    if (!n) return DS5P_TRUNCATED;
    if (r[0] == 0x31 && n >= DS5P_INPUT_BT) {
        if (!ds5p_verify(DS5P_SEED_INPUT, r, DS5P_INPUT_BT)) return DS5P_BADCRC;
        if (r[1] & 2) return DS5P_MICAUDIO;
        ds5p__payload(r + 2, s);
        return DS5P_OK;
    }
    if (r[0] == 0x01 && n >= DS5P_INPUT_USB) {
        ds5p__payload(r + 1, s);
        return DS5P_OK;
    }
    if (r[0] == 0x01 && n >= DS5P_INPUT_REDUCED) {
        const uint8_t *p = r + 1;
        *s = (struct ds5p_input){ 0 };
        s->lx = p[0], s->ly = p[1], s->rx = p[2], s->ry = p[3];
        s->buttons = ds5p__buttons(p[4], p[5], p[6] & 3);
        s->counter = p[6] >> 2;
        s->l2 = p[7], s->r2 = p[8];
        return DS5P_OK;
    }
    return r[0] == 0x01 || r[0] == 0x31 ? DS5P_TRUNCATED : DS5P_UNKNOWN;
}

/* ---- trigger.rs ---- */

#define DS5P__MODE_OFF       0x05
#define DS5P__MODE_FEEDBACK  0x21
#define DS5P__MODE_BOW       0x22
#define DS5P__MODE_GALLOPING 0x23
#define DS5P__MODE_WEAPON    0x25
#define DS5P__MODE_VIBRATION 0x26
#define DS5P__MODE_MACHINE   0x27

static void ds5p__block(uint8_t out[DS5P_TRIGGER], uint8_t mode)
{
    for (int i = 0; i < DS5P_TRIGGER; i++) out[i] = 0;
    out[0] = mode;
}

int ds5p_trigger_off(uint8_t out[DS5P_TRIGGER])
{
    ds5p__block(out, DS5P__MODE_OFF);
    return 0;
}

static int ds5p__zones(uint8_t out[DS5P_TRIGGER], const uint8_t z[10], uint8_t mode)
{
    uint32_t active = 0, values = 0;
    for (int i = 0; i < 10; i++)
        if (z[i] > 8) return -1;
    for (int i = 0; i < 10; i++)
        if (z[i]) active |= 1u << i, values |= (uint32_t)((z[i] - 1) & 7) << 3 * i;
    if (!active) return ds5p_trigger_off(out);
    ds5p__block(out, mode);
    ds5p__put16(out + 1, active);
    ds5p__put16(out + 3, values);
    ds5p__put16(out + 5, values >> 16);
    return 0;
}

static void ds5p__start_stop(uint8_t *out, uint8_t start, uint8_t end) { ds5p__put16(out, 1u << start | 1u << end); }

static void ds5p__fill(uint8_t z[10], uint8_t from, uint8_t v)
{
    for (int i = 0; i < 10; i++) z[i] = i >= from ? v : 0;
}

int ds5p_trigger_feedback(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t strength)
{
    uint8_t z[10];
    if (start > 9 || strength > 8) return -1;
    ds5p__fill(z, start, strength);
    return ds5p__zones(out, z, DS5P__MODE_FEEDBACK);
}

int ds5p_trigger_weapon(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t strength)
{
    if (start < 2 || start > 7 || end <= start || end > 8 || strength > 8) return -1;
    if (!strength) return ds5p_trigger_off(out);
    ds5p__block(out, DS5P__MODE_WEAPON);
    ds5p__start_stop(out + 1, start, end);
    out[3] = strength - 1;
    return 0;
}

static int ds5p__vibrate(uint8_t out[DS5P_TRIGGER], const uint8_t z[10], uint8_t frequency)
{
    uint8_t b[DS5P_TRIGGER];
    if (ds5p__zones(b, z, DS5P__MODE_VIBRATION)) return -1;
    if (!frequency) return ds5p_trigger_off(out);
    if (b[0] == DS5P__MODE_VIBRATION) b[9] = frequency;
    for (int i = 0; i < DS5P_TRIGGER; i++) out[i] = b[i];
    return 0;
}

int ds5p_trigger_vibration(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t amplitude, uint8_t frequency)
{
    uint8_t z[10];
    if (start > 9 || amplitude > 8) return -1;
    ds5p__fill(z, start, amplitude);
    return ds5p__vibrate(out, z, frequency);
}

int ds5p_trigger_multi_feedback(uint8_t out[DS5P_TRIGGER], const uint8_t z[10])
{
    return ds5p__zones(out, z, DS5P__MODE_FEEDBACK);
}

/* Rust ramps in f32 and rounds half away from zero; the ramp's values are
   all positive, and a fraction of at most ninths, which f32 holds closely
   enough that the exact sum rounds the same (checked for every slope). */
int ds5p_trigger_slope(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t start_strength,
                       uint8_t end_strength)
{
    uint8_t z[10];
    int n = end - start, d = end_strength - start_strength;
    if (start > 8 || end <= start || end > 9 || start_strength < 1 || start_strength > 8 || end_strength < 1
        || end_strength > 8)
        return -1;
    for (int i = 0; i < 10; i++)
        z[i] = i < start ? 0 : i > end ? end_strength
                                       : (uint8_t)((2 * (start_strength * n + d * (i - start)) + n) / (2 * n));
    return ds5p__zones(out, z, DS5P__MODE_FEEDBACK);
}

int ds5p_trigger_multi_vibration(uint8_t out[DS5P_TRIGGER], uint8_t frequency, const uint8_t amplitude[10])
{
    return ds5p__vibrate(out, amplitude, frequency);
}

int ds5p_trigger_bow(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t strength, uint8_t snap)
{
    if (start > 7 || end <= start || end > 8 || strength > 8 || snap > 8) return -1;
    if (!strength || !snap) return ds5p_trigger_off(out);
    ds5p__block(out, DS5P__MODE_BOW);
    ds5p__start_stop(out + 1, start, end);
    ds5p__put16(out + 3, (uint32_t)(((strength - 1) & 7) | ((snap - 1) & 7) << 3));
    return 0;
}

int ds5p_trigger_galloping(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t first_foot,
                           uint8_t second_foot, uint8_t frequency)
{
    if (start > 8 || end <= start || end > 9 || first_foot > 6 || second_foot <= first_foot || second_foot > 7)
        return -1;
    if (!frequency) return ds5p_trigger_off(out);
    ds5p__block(out, DS5P__MODE_GALLOPING);
    ds5p__start_stop(out + 1, start, end);
    out[3] = (uint8_t)((second_foot & 7) | (first_foot & 7) << 3);
    out[4] = frequency;
    return 0;
}

int ds5p_trigger_machine(uint8_t out[DS5P_TRIGGER], uint8_t start, uint8_t end, uint8_t amplitude_a,
                         uint8_t amplitude_b, uint8_t frequency, uint8_t period)
{
    if (start > 8 || end <= start || end > 9 || amplitude_a > 7 || amplitude_b > 7) return -1;
    if (!frequency) return ds5p_trigger_off(out);
    ds5p__block(out, DS5P__MODE_MACHINE);
    ds5p__start_stop(out + 1, start, end);
    out[3] = (uint8_t)((amplitude_a & 7) | (amplitude_b & 7) << 3);
    out[4] = frequency;
    out[5] = period;
    return 0;
}

/* ---- output.rs ---- */

void ds5p_output_init(struct ds5p_output *o)
{
    *o = (struct ds5p_output){ 0 };
    ds5p_trigger_off(o->left);
    ds5p_trigger_off(o->right);
}

static int ds5p__same(const uint8_t *a, const uint8_t *b, int n)
{
    while (n--)
        if (*a++ != *b++) return 0;
    return 1;
}

/* Group g is owned by now, and is new: Rust's ds5p__owned(). */
static int ds5p__owned(const struct ds5p_output *now, const struct ds5p_output *prev, uint8_t g, int differ)
{
    return now->own & g && (!prev || !(prev->own & g) || differ);
}

void ds5p_encode(const struct ds5p_output *now, const struct ds5p_output *prev, int v2, int release,
                 uint8_t c[DS5P_COMMON])
{
    struct ds5p_output rest;
    const struct ds5p_output *p = prev;
    if (!p) ds5p_output_init(&rest), p = &rest;
    for (int i = 0; i < DS5P_COMMON; i++) c[i] = 0;

    if (now->low || now->high) {
        c[0] |= 0x02;                               /* haptics select */
        if (v2) c[38] |= 0x04;
        else c[0] |= 0x01;
        c[2] = now->high;
        c[3] = now->low;
    }
    if (now->own & DS5P_OWN_AUDIO) {
        int any = !prev || !(prev->own & DS5P_OWN_AUDIO);
        if (any || p->headphone_volume != now->headphone_volume) c[0] |= 0x10;
        if (any || p->speaker_volume != now->speaker_volume) c[0] |= 0x20;
        if (any || p->mic_volume != now->mic_volume) c[0] |= 0x40;
        if (any || p->path != now->path || p->mic_input != now->mic_input) c[0] |= 0x80;
        if (any || p->preamp != now->preamp) c[1] |= 0x80;
        if (any || p->mic_muted != now->mic_muted) c[1] |= 0x02;
        c[4] = now->headphone_volume > 0x7f ? 0x7f : now->headphone_volume;
        c[5] = now->speaker_volume;
        c[6] = now->mic_volume > 0x40 ? 0x40 : now->mic_volume;
        c[7] = (uint8_t)(now->path << 4 | now->mic_input);
        c[37] = now->preamp & 7;
        if (now->mic_muted) c[9] |= 0x10;
    }
    if (ds5p__owned(now, prev, DS5P_OWN_MUTE, p->mute != now->mute)) c[1] |= 0x01;
    c[8] = now->own & DS5P_OWN_MUTE ? now->mute : 0;
    if (!prev || !ds5p__same(now->right, p->right, DS5P_TRIGGER)) c[0] |= 0x04;
    if (!prev || !ds5p__same(now->left, p->left, DS5P_TRIGGER)) c[0] |= 0x08;
    for (int i = 0; i < DS5P_TRIGGER; i++) c[10 + i] = now->right[i], c[21 + i] = now->left[i];
    if (ds5p__owned(now, prev, DS5P_OWN_POWER, p->grips != now->grips || p->triggers != now->triggers)) c[1] |= 0x40;
    if (now->own & DS5P_OWN_POWER) c[36] = (uint8_t)((now->grips & 7) | (now->triggers & 7) << 4);
    if (ds5p__owned(now, prev, DS5P_OWN_LEDS, p->leds != now->leds || p->instant != now->instant)) c[1] |= 0x10;
    if (ds5p__owned(now, prev, DS5P_OWN_BRIGHTNESS, p->brightness != now->brightness)) c[38] |= 0x01;
    c[42] = now->own & DS5P_OWN_BRIGHTNESS ? now->brightness : 0;
    if (now->own & DS5P_OWN_LEDS) c[43] = (uint8_t)((now->leds & 0x1f) | (now->instant ? 0x20 : 0));
    if (ds5p__owned(now, prev, DS5P_OWN_LIGHTBAR, p->r != now->r || p->g != now->g || p->b != now->b)) c[1] |= 0x04;
    if (release) c[1] |= 0x08;
    if (now->own & DS5P_OWN_LIGHTBAR) c[44] = now->r, c[45] = now->g, c[46] = now->b;
}

uint32_t ds5p_usb_report(const uint8_t c[DS5P_COMMON], int edge, uint8_t *r)
{
    uint32_t n = edge ? DS5P_OUTPUT_EDGE : DS5P_OUTPUT_USB;
    for (uint32_t i = 0; i < n; i++) r[i] = 0;
    r[0] = 0x02;
    for (int i = 0; i < DS5P_COMMON; i++) r[1 + i] = c[i];
    return n;
}

void ds5p_bt_report(const uint8_t c[DS5P_COMMON], uint8_t seq, uint8_t r[DS5P_OUTPUT_BT])
{
    for (int i = 0; i < DS5P_OUTPUT_BT; i++) r[i] = 0;
    r[0] = 0x31;
    r[1] = (uint8_t)((seq & 15) << 4);
    r[2] = 0x10;
    for (int i = 0; i < DS5P_COMMON; i++) r[3 + i] = c[i];
    ds5p_seal(DS5P_SEED_OUTPUT, r, DS5P_OUTPUT_BT);
}

/* ---- bt_audio.rs ---- */

int8_t ds5p_quantize(int16_t s)
{
    int32_t v = s * 127;
    return (int8_t)((v + (v < 0 ? -16384 : 16384)) / 32768);
}

void ds5p_haptics_report(const int8_t frames[2 * DS5P_BLOCK], uint8_t seq, uint8_t counter, uint8_t depth,
                         int mic, uint8_t r[DS5P_HAPTICS_REPORT])
{
    static const uint8_t head[11] = { 0x32, 0, 0x91, 0x07, 0xfe, 0, 0, 0, 0, 0, 0 };
    for (int i = 0; i < DS5P_HAPTICS_REPORT; i++) r[i] = i < 11 ? head[i] : 0;
    r[1] = (uint8_t)((seq & 15) << 4);
    r[4] = mic ? 0xff : 0xfe;
    r[9] = depth;
    r[10] = counter;
    r[11] = 0x92;
    r[12] = 2 * DS5P_BLOCK;
    for (int i = 0; i < 2 * DS5P_BLOCK; i++) r[13 + i] = (uint8_t)frames[i];
    ds5p_seal(DS5P_SEED_OUTPUT, r, DS5P_HAPTICS_REPORT);
}

/* ---- usb_audio.rs ---- */

void ds5p_upsampler_init(struct ds5p_upsampler *u, uint32_t rate)
{
    u->rate = rate > DS5P_UPSAMPLE_MAX ? DS5P_UPSAMPLE_MAX : rate;
    u->phase = 0;
    u->last[0] = u->last[1] = 0;
}

uint32_t ds5p_upsample(struct ds5p_upsampler *u, const int16_t *in, uint32_t n, int16_t *out)
{
    uint32_t k = 0;
    for (uint32_t i = 0; i < n; i++) {
        int16_t f[2] = { in ? in[2 * i] : 0, in ? in[2 * i + 1] : 0 };
        while (u->phase < u->rate) {
            int32_t t = (int32_t)((u->phase << 15) / u->rate);   /* the way from last to f, in 15 bits */
            int16_t *o = out + DS5P_USB_CHANNELS * k++;
            for (int c = 0; c < DS5P_USB_CHANNELS; c++) o[c] = 0;
            for (int c = 0; c < 2; c++) o[DS5P_USB_HAPTICS + c] = (int16_t)(u->last[c] + (f[c] - u->last[c]) * t / 32768);
            u->phase += DS5P_HAPTICS_RATE;
        }
        u->phase -= u->rate;
        u->last[0] = f[0], u->last[1] = f[1];
    }
    return k;
}

/* ---- feature.rs ---- */

void ds5p_calibration_init(struct ds5p_calibration *c)
{
    for (int i = 0; i < 3; i++) {
        c->gyro_num[i] = 2048, c->gyro_den[i] = 32767;   /* +-2048 degrees a second across the range */
        c->accel_bias[i] = 0, c->accel_range[i] = 16384; /* 8192 a g */
    }
}

int ds5p_calibration(const uint8_t *r, uint32_t n, struct ds5p_calibration *c)
{
    if (n < 35 || r[0] != DS5P_FEATURE_CALIBRATION) return -1;
    int32_t speed2 = ds5p__le16(r + 19) + ds5p__le16(r + 21);
    ds5p_calibration_init(c);
    for (int a = 0; a < 3; a++) {
        int32_t bias = ds5p__le16(r + 1 + 2 * a), plus = ds5p__le16(r + 7 + 4 * a) - bias, minus = ds5p__le16(r + 9 + 4 * a) - bias;
        int32_t den = (plus < 0 ? -plus : plus) + (minus < 0 ? -minus : minus);
        if (den && speed2) c->gyro_num[a] = speed2, c->gyro_den[a] = den;
        plus = ds5p__le16(r + 23 + 4 * a), minus = ds5p__le16(r + 25 + 4 * a);
        if (plus != minus) c->accel_bias[a] = plus - (plus - minus) / 2, c->accel_range[a] = plus - minus;
    }
    return 0;
}

static int16_t ds5p__sat16(int64_t v) { return (int16_t)(v > 32767 ? 32767 : v < -32768 ? -32768 : v); }

int16_t ds5p_gyro16(const struct ds5p_calibration *c, int a, int16_t raw)
{
    return ds5p__sat16((int64_t)raw * c->gyro_num[a] * 16 / c->gyro_den[a]);
}

int16_t ds5p_accel8192(const struct ds5p_calibration *c, int a, int16_t raw)
{
    return ds5p__sat16(((int64_t)raw - c->accel_bias[a]) * 16384 / c->accel_range[a]);
}

int32_t ds5p_firmware(const uint8_t *r, uint32_t n)
{
    return n >= 46 && r[0] == DS5P_FEATURE_FIRMWARE ? (uint16_t)ds5p__le16(r + 44) : -1;
}

/* ---- session.rs ---- */

void ds5p_session_init(struct ds5p_session *s, int bt, int edge)
{
    *s = (struct ds5p_session){ 0 };
    ds5p_output_init(&s->out);
    s->bt = !!bt, s->edge = !!edge;
    s->v2 = 1;
    s->depth = DS5P_DEPTH_LOW;
    s->released = !bt;
    s->tail = 24;
}

void ds5p_session_input(struct ds5p_session *s, const struct ds5p_input *in) { s->timestamp = in->timestamp; }

void ds5p_resend(struct ds5p_session *s) { s->has_sent = 0, s->released = !s->bt, s->timestamp = 0; }

int ds5p_tick(struct ds5p_session *s, const int16_t frames[2 * DS5P_BLOCK], int active, int playing)
{
    int i;
    if (s->external && !s->bt) return 0;            /* USB: the host plays them */
    if (!s->bt) {                                   /* USB: the rumble fallback */
        uint32_t peak[2] = { 0, 0 };
        for (i = 0; i < 2 * DS5P_BLOCK; i++) {
            int32_t v = frames ? frames[i] : 0;
            v = v < 0 ? -v : v;
            if ((uint32_t)v > peak[i & 1]) peak[i & 1] = (uint32_t)v;
        }
        s->fb_low = (uint8_t)(peak[0] * 255 >> 15);
        s->fb_high = (uint8_t)(peak[1] * 255 >> 15);
        return active || s->fb_low || s->fb_high;
    }
    if (active) s->silent = 0, s->streaming = 1;
    for (i = 0; i < 2 * DS5P_BLOCK; i++) s->block[i] = s->streaming && frames ? frames[i] : 0;
    if (!s->streaming) return 0;
    if (!playing) s->silent++;
    s->pending = 1;
    if (s->silent >= s->tail) s->streaming = 0;
    return 1;
}

static int ds5p__same_output(const struct ds5p_output *a, const struct ds5p_output *b)
{
    return ds5p__same((const uint8_t *)a, (const uint8_t *)b, sizeof *a);
}

/* An Option's None is zeros here, as Rust's defaults are: the values of a
   group not owned are cleared, so two states compare as Rust's do. */
static void ds5p__tidy(struct ds5p_output *o)
{
    if (!(o->own & DS5P_OWN_LIGHTBAR)) o->r = o->g = o->b = 0;
    if (!(o->own & DS5P_OWN_LEDS)) o->leds = o->instant = 0;
    if (!(o->own & DS5P_OWN_BRIGHTNESS)) o->brightness = 0;
    if (!(o->own & DS5P_OWN_MUTE)) o->mute = 0;
    if (!(o->own & DS5P_OWN_AUDIO))
        o->path = o->mic_input = o->headphone_volume = o->speaker_volume = o->mic_volume = o->preamp =
            o->mic_muted = 0;
    if (!(o->own & DS5P_OWN_POWER)) o->grips = o->triggers = 0;
}

static uint32_t ds5p__wrap(struct ds5p_session *s, const uint8_t c[DS5P_COMMON], uint8_t *r)
{
    if (!s->bt) return ds5p_usb_report(c, s->edge, r);
    ds5p_bt_report(c, s->seq, r);
    s->seq = (s->seq + 1) & 15;
    return DS5P_OUTPUT_BT;
}

#define DS5P__LIGHTS (DS5P_OWN_LIGHTBAR | DS5P_OWN_LEDS | DS5P_OWN_BRIGHTNESS)

/* Copies the lights' groups of from into to. */
static void ds5p__lights(struct ds5p_output *to, const struct ds5p_output *from)
{
    to->own = (uint8_t)((to->own & ~DS5P__LIGHTS) | (from->own & DS5P__LIGHTS));
    to->r = from->r, to->g = from->g, to->b = from->b;
    to->leds = from->leds, to->instant = from->instant, to->brightness = from->brightness;
}

uint32_t ds5p_poll(struct ds5p_session *s, uint8_t *r)
{
    uint8_t c[DS5P_COMMON];
    struct ds5p_output desired, base;
    if (s->pending) {
        int8_t frames[2 * DS5P_BLOCK];
        s->pending = 0;
        for (int i = 0; i < 2 * DS5P_BLOCK; i++) frames[i] = ds5p_quantize(s->block[i]);
        ds5p_haptics_report(frames, s->seq, s->counter++, s->depth, 0, r);
        s->seq = (s->seq + 1) & 15;
        return DS5P_HAPTICS_REPORT;
    }
    if (s->has_sent) base = s->sent;
    else ds5p_output_init(&base);
    if (!s->released && s->out.own & DS5P__LIGHTS && s->timestamp >= 10200000) {
        s->released = 1;
        ds5p_encode(&base, &base, s->v2, 1, c);
        if (s->has_sent) s->sent.own &= (uint8_t)~DS5P__LIGHTS, ds5p__tidy(&s->sent);
        return ds5p__wrap(s, c, r);
    }
    desired = s->out;
    if (!s->bt && !s->external && !desired.low && !desired.high) desired.low = s->fb_low, desired.high = s->fb_high;
    if (!s->released) ds5p__lights(&desired, &base);
    ds5p__tidy(&desired);
    if (s->has_sent && ds5p__same_output(&s->sent, &desired)) return 0;
    ds5p_encode(&desired, s->has_sent ? &s->sent : 0, s->v2, 0, c);
    s->sent = desired;
    s->has_sent = 1;
    return ds5p__wrap(s, c, r);
}
