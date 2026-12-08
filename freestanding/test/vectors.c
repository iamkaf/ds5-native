/* vectors.c: ds5p.c driven line by line, for tests/freestanding.rs, which
   asks the Rust crate the same questions and compares the answers. A
   hosted program: it reads commands on stdin and answers each with one line.

     crc SEED HEX               the CRC, 8 hex digits
     parse HEX                  "err N", or "ok" and the state's fields
     trig NAME N...             the trigger block, or "err"
     enc V2 RELEASE NOW PREV    the common block; PREV "-" for none
     usb EDGE HEX | bt SEQ HEX  a common block wrapped
     hap SEQ COUNTER DEPTH MIC HEX   the haptics report of 64 samples
     q S                        ds5p_quantize
     unew RATE                  a new upsampler: "."
     up N HEX|-                 N frames at 3 kHz (4N bytes of 16-bit samples, or silence) upsampled:
                                the frames out as bytes, or "-"
     cal HEX RAW                "err", or the gyro's and the accelerometer's three axes for RAW
     fw HEX                     the update version, or -1
     snew BT EDGE | sdepth D | sext ON | sfw HEX | sout STATE | sin TIMESTAMP | sresend
                                the session: each answers "."
     stick ACTIVE PLAYING HEX|- a block's time (128 bytes of 16-bit samples): "t" and ds5p_tick's
     sdrain                     every report ds5p_poll makes, on one line, or "-"

   A STATE is 21 numbers, a trigger block as hex: low high LEFT RIGHT own r
   g b leds instant brightness mute path mic_input headphone_volume
   speaker_volume mic_volume preamp mic_muted grips triggers. */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../ds5p.h"

static char *tok(void) { return strtok(0, " \n"); }
static long num(void) { return strtol(tok(), 0, 0); }

static uint32_t hex(const char *s, uint8_t *out)
{
    uint32_t n = 0;
    while (s[0] && s[1]) {   /* "-" is none */
        unsigned v;
        sscanf(s, "%2x", &v);
        out[n++] = (uint8_t)v;
        s += 2;
    }
    return n;
}

static void put(const uint8_t *p, uint32_t n)
{
    for (uint32_t i = 0; i < n; i++) printf("%02x", p[i]);
}

static void state(struct ds5p_output *o)
{
    o->low = (uint8_t)num(), o->high = (uint8_t)num();
    hex(tok(), o->left);
    hex(tok(), o->right);
    uint8_t *f[] = { &o->own, &o->r, &o->g, &o->b, &o->leds, &o->instant, &o->brightness, &o->mute, &o->path,
                     &o->mic_input, &o->headphone_volume, &o->speaker_volume, &o->mic_volume, &o->preamp,
                     &o->mic_muted, &o->grips, &o->triggers };
    for (unsigned i = 0; i < sizeof f / sizeof *f; i++) *f[i] = (uint8_t)num();
}

int main(void)
{
    static char line[1 << 16];
    static uint8_t b[1 << 15];
    static int16_t up[1 << 16];
    struct ds5p_session s;
    struct ds5p_upsampler u;
    ds5p_session_init(&s, 0, 0);
    ds5p_upsampler_init(&u, DS5P_USB_RATE);
    while (fgets(line, sizeof line, stdin)) {
        char *c = strtok(line, " \n");
        if (!c) continue;
        if (!strcmp(c, "crc")) {
            uint8_t seed = (uint8_t)num();
            char *h = tok();
            uint32_t n = h ? hex(h, b) : 0;
            printf("%08x\n", ds5p_crc32(seed, b, n));
        } else if (!strcmp(c, "parse")) {
            char *h = tok();
            uint32_t n = h && strcmp(h, "-") ? hex(h, b) : 0;
            struct ds5p_input in;
            memset(&in, 0x5a, sizeof in);
            int e = ds5p_parse(b, n, &in);
            if (e) {
                printf("err %d\n", e);
                continue;
            }
            printf("ok %u %u %u %u %u %u %u %u %u", in.lx, in.ly, in.rx, in.ry, in.l2, in.r2, in.counter, in.full,
                   in.buttons);
            for (int i = 0; i < 3; i++) printf(" %d", in.gyro[i]);
            for (int i = 0; i < 3; i++) printf(" %d", in.accel[i]);
            printf(" %u", in.timestamp);
            for (int i = 0; i < 2; i++)
                printf(" %u %u %u %u", in.touch[i].active, in.touch[i].id, in.touch[i].x, in.touch[i].y);
            printf(" %u %u %u %u %u %u %u %u\n", in.trigger_status[0], in.trigger_status[1], in.battery, in.charge,
                   in.charge == DS5P_CHARGE_UNKNOWN ? in.charge_raw : 0, in.headphones, in.mic, in.muted);
        } else if (!strcmp(c, "trig")) {
            char *name = tok();
            uint8_t a[12] = { 0 }, out[DS5P_TRIGGER];
            int e = -1;
            for (int i = 0; i < 12; i++) {
                char *t = tok();
                if (!t) break;
                a[i] = (uint8_t)strtol(t, 0, 0);
            }
            if (!strcmp(name, "off")) e = ds5p_trigger_off(out);
            else if (!strcmp(name, "feedback")) e = ds5p_trigger_feedback(out, a[0], a[1]);
            else if (!strcmp(name, "weapon")) e = ds5p_trigger_weapon(out, a[0], a[1], a[2]);
            else if (!strcmp(name, "vibration")) e = ds5p_trigger_vibration(out, a[0], a[1], a[2]);
            else if (!strcmp(name, "multi_feedback")) e = ds5p_trigger_multi_feedback(out, a);
            else if (!strcmp(name, "slope")) e = ds5p_trigger_slope(out, a[0], a[1], a[2], a[3]);
            else if (!strcmp(name, "multi_vibration")) e = ds5p_trigger_multi_vibration(out, a[0], a + 1);
            else if (!strcmp(name, "bow")) e = ds5p_trigger_bow(out, a[0], a[1], a[2], a[3]);
            else if (!strcmp(name, "galloping")) e = ds5p_trigger_galloping(out, a[0], a[1], a[2], a[3], a[4]);
            else if (!strcmp(name, "machine")) e = ds5p_trigger_machine(out, a[0], a[1], a[2], a[3], a[4], a[5]);
            if (e) printf("err\n");
            else put(out, DS5P_TRIGGER), printf("\n");
        } else if (!strcmp(c, "enc")) {
            int v2 = (int)num(), release = (int)num();
            struct ds5p_output now, prev;
            uint8_t out[DS5P_COMMON];
            state(&now);
            char *p = tok();
            int has = strcmp(p, "-") != 0;
            if (has) {
                prev.low = (uint8_t)strtol(p, 0, 0);
                /* the rest of PREV after its first number */
                prev.high = (uint8_t)num();
                hex(tok(), prev.left);
                hex(tok(), prev.right);
                uint8_t *f[] = { &prev.own, &prev.r, &prev.g, &prev.b, &prev.leds, &prev.instant, &prev.brightness,
                                 &prev.mute, &prev.path, &prev.mic_input, &prev.headphone_volume,
                                 &prev.speaker_volume, &prev.mic_volume, &prev.preamp, &prev.mic_muted, &prev.grips,
                                 &prev.triggers };
                for (unsigned i = 0; i < sizeof f / sizeof *f; i++) *f[i] = (uint8_t)num();
            }
            ds5p_encode(&now, has ? &prev : 0, v2, release, out);
            put(out, DS5P_COMMON), printf("\n");
        } else if (!strcmp(c, "usb")) {
            int edge = (int)num();
            uint8_t cb[DS5P_COMMON];
            hex(tok(), cb);
            uint32_t n = ds5p_usb_report(cb, edge, b);
            put(b, n), printf("\n");
        } else if (!strcmp(c, "bt")) {
            uint8_t seq = (uint8_t)num(), cb[DS5P_COMMON];
            hex(tok(), cb);
            ds5p_bt_report(cb, seq, b);
            put(b, DS5P_OUTPUT_BT), printf("\n");
        } else if (!strcmp(c, "hap")) {
            uint8_t seq = (uint8_t)num(), counter = (uint8_t)num(), depth = (uint8_t)num();
            int mic = (int)num();
            int8_t f[2 * DS5P_BLOCK];
            hex(tok(), (uint8_t *)f);
            ds5p_haptics_report(f, seq, counter, depth, mic, b);
            put(b, DS5P_HAPTICS_REPORT), printf("\n");
        } else if (!strcmp(c, "q")) {
            printf("%d\n", ds5p_quantize((int16_t)num()));
        } else if (!strcmp(c, "unew")) {
            ds5p_upsampler_init(&u, (uint32_t)strtoul(tok(), 0, 0));
            printf(".\n");
        } else if (!strcmp(c, "up")) {
            uint32_t n = (uint32_t)num();
            char *h = tok();
            int16_t f[2 * 512];
            int has = strcmp(h, "-") != 0;
            if (has) {
                hex(h, b);
                for (uint32_t i = 0; i < 2 * n; i++) f[i] = (int16_t)(b[2 * i] | b[2 * i + 1] << 8);
            }
            uint32_t k = ds5p_upsample(&u, has ? f : 0, n, up);
            if (!k) printf("-");
            for (uint32_t i = 0; i < k * DS5P_USB_CHANNELS; i++) printf("%02x%02x", up[i] & 255, (uint16_t)up[i] >> 8);
            printf("\n");
        } else if (!strcmp(c, "cal")) {
            uint32_t n = hex(tok(), b);
            int16_t raw = (int16_t)num();
            struct ds5p_calibration cal;
            if (ds5p_calibration(b, n, &cal)) {
                printf("err\n");
                continue;
            }
            for (int i = 0; i < 3; i++) printf("%d ", ds5p_gyro16(&cal, i, raw));
            for (int i = 0; i < 3; i++) printf("%d%s", ds5p_accel8192(&cal, i, raw), i < 2 ? " " : "\n");
        } else if (!strcmp(c, "fw")) {
            uint32_t n = hex(tok(), b);
            printf("%d\n", ds5p_firmware(b, n));
        } else if (!strcmp(c, "snew")) {
            int bt = (int)num(), edge = (int)num();
            ds5p_session_init(&s, bt, edge);
            printf(".\n");
        } else if (!strcmp(c, "sdepth")) {
            s.depth = (uint8_t)num();
            printf(".\n");
        } else if (!strcmp(c, "sext")) {
            s.external = (uint8_t)num();
            printf(".\n");
        } else if (!strcmp(c, "sfw")) {
            uint32_t n = hex(tok(), b);
            int32_t v = ds5p_firmware(b, n);
            if (v >= 0) s.v2 = v >= 0x0215;
            printf(".\n");
        } else if (!strcmp(c, "sout")) {
            state(&s.out);
            printf(".\n");
        } else if (!strcmp(c, "sin")) {
            struct ds5p_input in = { 0 };
            in.timestamp = (uint32_t)strtoul(tok(), 0, 0);
            ds5p_session_input(&s, &in);
            printf(".\n");
        } else if (!strcmp(c, "sresend")) {
            ds5p_resend(&s);
            printf(".\n");
        } else if (!strcmp(c, "stick")) {
            int active = (int)num(), playing = (int)num();
            char *h = tok();
            int16_t f[2 * DS5P_BLOCK];
            int has = strcmp(h, "-") != 0;
            if (has) {
                hex(h, b);
                for (int i = 0; i < 2 * DS5P_BLOCK; i++) f[i] = (int16_t)(b[2 * i] | b[2 * i + 1] << 8);
            }
            printf("t %d\n", ds5p_tick(&s, has ? f : 0, active, playing));
        } else if (!strcmp(c, "sdrain")) {
            uint32_t n;
            int any = 0;
            while ((n = ds5p_poll(&s, b))) {
                if (any++) printf(" ");
                put(b, n);
                if (any > 64) break;
            }
            printf("%s\n", any ? "" : "-");
        } else {
            printf("?\n");
        }
    }
    return 0;
}
