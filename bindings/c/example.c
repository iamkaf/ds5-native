/*
 * ds5-native from C.
 *
 *   ./example            open the first controller, light it up, play effects, print input
 *   ./example --offline  exercise the API without a controller (used by CI)
 */
#ifndef _WIN32
#define _POSIX_C_SOURCE 199309L
#endif
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "ds5_native.h"

#ifdef _WIN32
#include <windows.h>
static void sleep_ms(unsigned ms) { Sleep(ms); }
#else
#include <time.h>
static void sleep_ms(unsigned ms) {
    struct timespec ts = {ms / 1000, (long)(ms % 1000) * 1000000L};
    nanosleep(&ts, NULL);
}
#endif

#define CHECK(cond, ...)                          \
    do {                                          \
        if (!(cond)) {                            \
            fprintf(stderr, "FAIL: " __VA_ARGS__); \
            fprintf(stderr, "\n");                \
            return 1;                             \
        }                                         \
    } while (0)

static int offline(void) {
    uint32_t v = ds5_version();
    printf("ds5-native %u.%u.%u\n", v >> 16, (v >> 8) & 0xff, v & 0xff);

    /* Render a right footstep offline and check it lands on the right. */
    ds5_engine *engine = ds5_engine_new();
    ds5_haptics *h = ds5_engine_haptics(engine);
    float args[3] = {DS5_SURFACE_GRAVEL, 1.0f, 1.0f};
    ds5_voice *voice = NULL;
    CHECK(ds5_haptics_play_effect(h, DS5_EFFECT_FOOTSTEP, args, 3, &voice) == DS5_OK, "%s",
          ds5_last_error());
    static float frames[3000 * 2];
    ds5_engine_render(engine, frames, 3000, 3000.0f);
    double left = 0, right = 0;
    for (int i = 0; i < 3000; i++) {
        left += frames[2 * i] < 0 ? -frames[2 * i] : frames[2 * i];
        right += frames[2 * i + 1] < 0 ? -frames[2 * i + 1] : frames[2 * i + 1];
    }
    CHECK(right > left * 1.2, "right footstep not on the right (%f vs %f)", left, right);
    CHECK(!ds5_voice_is_playing(voice), "footstep did not finish");
    ds5_voice_free(voice);

    /* A right-side kick halves a left-side bed for one frame. */
    const float bed[] = {0.5f, 0.0f}, kick[] = {0.0f, 0.25f};
    CHECK(ds5_haptics_play_pcm(h, bed, 1, 3000, 1, NULL) == DS5_OK, "bed");
    CHECK(ds5_haptics_play_pcm(h, kick, 1, 3000, 0, &voice) == DS5_OK, "kick");
    ds5_voice_set_priority(voice, 1);
    ds5_voice_set_ducking(voice, 0.5f, 0.0f, 0.0f);
    ds5_engine_render(engine, frames, 2, 3000.0f);
    CHECK(frames[0] == 0.25f && frames[1] == 0.25f && frames[2] == 0.5f, "duck and release");
    ds5_voice_free(voice);

    ds5_haptics *kicks = ds5_haptics_with_ducking(h, 1, 0.5f, 0.0f, 0.0f);
    CHECK(ds5_haptics_play_pcm(kicks, kick, 1, 3000, 0, NULL) == DS5_OK, "configured kick");
    ds5_haptics_free(kicks);
    ds5_engine_render(engine, frames, 2, 3000.0f);
    CHECK(frames[0] == 0.25f && frames[2] == 0.5f, "duck from the first frame");

    /* Errors carry a message. */
    CHECK(ds5_haptics_play_effect(h, (ds5_effect)999, NULL, 0, NULL) == DS5_ERR_INVALID_ARGUMENT,
          "bad effect accepted");
    CHECK(strlen(ds5_last_error()) > 0, "no error message");

    /* A trigger effect encodes; a bad one is refused. */
    ds5_trigger_effect weapon;
    memset(&weapon, 0, sizeof weapon);
    weapon.mode = DS5_TRIGGER_WEAPON;
    weapon.p[0] = 4; weapon.p[1] = 6; weapon.p[2] = 6;
    uint8_t block[11];
    CHECK(ds5_trigger_encode(&weapon, block) == DS5_OK && block[0] == 0x25, "weapon encoding");
    weapon.p[0] = 1;
    CHECK(ds5_trigger_encode(&weapon, block) == DS5_ERR_INVALID_ARGUMENT, "bad weapon accepted");

    /* The session builds Bluetooth reports. */
    ds5_session *s = ds5_session_new(DS5_TRANSPORT_BLUETOOTH);
    uint8_t report[DS5_MAX_REPORT];
    CHECK(ds5_session_poll(s, report, sizeof report) == 78 && report[0] == 0x31, "state report");
    CHECK(ds5_session_poll(s, report, sizeof report) == 0, "nothing else to send");
    ds5_haptics *sh = ds5_session_haptics(s);
    ds5_haptics_play_effect(sh, DS5_EFFECT_UI_TICK, NULL, 0, NULL);
    CHECK(ds5_session_tick(s) == 1, "tick");
    CHECK(ds5_session_poll(s, report, sizeof report) == 142 && report[0] == 0x32, "haptics report");

    ds5_haptics_free(sh);
    ds5_session_free(s);
    ds5_haptics_free(h);
    ds5_engine_free(engine);
    printf("offline checks passed\n");
    return 0;
}

static int with_controller(void) {
    ds5_controller *pad = NULL;
    ds5_status st = ds5_controller_open_first(&pad);
    if (st != DS5_OK) {
        fprintf(stderr, "no controller: %s\n", ds5_last_error());
        return 1;
    }
    ds5_info info;
    if (ds5_controller_info(pad, &info) == DS5_OK) {
        printf("%s over %s, firmware %02x.%02x\n", info.model ? "DualSense Edge" : "DualSense",
               info.transport ? "Bluetooth" : "USB", info.firmware >> 8, info.firmware & 0xff);
    }
    ds5_controller_set_lightbar(pad, 255, 80, 0);
    ds5_controller_set_player_leds(pad, 0x04, 0);

    ds5_trigger_effect pistol;
    memset(&pistol, 0, sizeof pistol);
    pistol.mode = DS5_TRIGGER_WEAPON;
    pistol.p[0] = 4; pistol.p[1] = 6; pistol.p[2] = 6;
    ds5_controller_set_trigger(pad, DS5_TRIGGER_RIGHT, &pistol);

    ds5_haptics *h = ds5_controller_haptics(pad);
    for (int i = 0; i < 4; i++) {
        float args[3] = {DS5_SURFACE_GRAVEL, (float)(i % 2), 0.8f};
        ds5_haptics_play_effect(h, DS5_EFFECT_FOOTSTEP, args, 3, NULL);
        sleep_ms(450);
    }
    ds5_haptics_play_effect(h, DS5_EFFECT_EXPLOSION, NULL, 0, NULL);

    for (int i = 0; i < 30; i++) {
        ds5_input in;
        ds5_controller_input(pad, &in);
        printf("\rL(%3u,%3u) R2 %3u buttons %08x battery %3u%%", in.left_x, in.left_y, in.r2,
               in.buttons, in.battery_percent);
        fflush(stdout);
        sleep_ms(100);
    }
    printf("\n");
    ds5_haptics_free(h);
    ds5_controller_free(pad);
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "--offline") == 0) return offline();
    return with_controller();
}
