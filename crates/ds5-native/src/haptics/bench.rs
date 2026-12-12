//! cargo test --release -p ds5-native --lib bench_mixer -- --ignored --nocapture
//! Set DS5_BENCH_HASHES=1 to compare every buffer on the same platform and
//! toolchain (libm results can differ).

use super::effects::{self, Foot, Gun, Surface};
use super::{Haptics, NOISE_REFERENCE, SourceExt, synth};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

// Count only this test thread's allocations. The default realloc and alloc_zeroed
// implementations also go through alloc.
thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// SAFETY: All allocations and frees use System with the original layout.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.set(ALLOCS.get().wrapping_add(1));
        // SAFETY: The caller supplies a valid, nonzero layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The allocation came from System with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn voices(h: &Haptics) {
    for i in 0..64 {
        let voice = h.play(synth::sine(40.0 + 3.0 * i as f32));
        voice.set_pan(i as f32 / 32.0 - 1.0);
        voice.set_gain(0.075);
    }
}

fn ducking(h: &Haptics) {
    for i in 0..16 {
        h.play(synth::triangle(50.0 + i as f32)).set_gain(0.08);
    }
    for i in 0..8 {
        h.with_ducking(1 + i % 3, 0.8, 0.003, 0.06)
            .play(synth::ping(65.0, 0.09).delay(0.05 * i as f32));
    }
}

fn footsteps(h: &Haptics) {
    for (i, &surface) in Surface::ALL.iter().enumerate() {
        let foot = if i % 2 == 0 { Foot::Left } else { Foot::Right };
        h.play(effects::footstep(surface, foot, 0.8).delay(0.025 * i as f32));
    }
}

fn named(h: &Haptics) {
    h.play(effects::impact(0.9));
    h.play(effects::hit(0.7));
    h.play(effects::explosion(1.0));
    h.play(effects::gunshot(Gun::Rifle));
    h.play(effects::automatic_fire(Gun::Smg, 900.0));
    h.play(effects::reload());
    h.play(effects::dry_fire());
    h.play(effects::rain(0.8));
    h.play(effects::wind(0.6));
    h.play(effects::thunder());
    h.play(effects::earthquake());
    h.play(effects::engine(2400.0));
    h.play(effects::road(25.0, 3.0));
    h.play(effects::heartbeat(100.0));
    h.play(effects::ui_tick());
    h.play(effects::ui_confirm());
    h.play(effects::ui_error());
    h.play(effects::oscillator(synth::Wave::Sine, 60.0));
}

fn measure(name: &str, setup: fn(&Haptics), rate: usize, block: usize) {
    // Half a second, rounded up to whole transport buffers. Keep every frame
    // so setup, hashing and comparisons are all outside the timed section.
    let frames = (rate / 2).next_multiple_of(block);
    let mut out = vec![[0.0; 2]; frames];
    let mut reference = Vec::new();
    let mut times = [0.0; 15];
    for run in 0..=times.len() {
        let (h, mut mixer) = Haptics::new();
        NOISE_REFERENCE.set(Some((0x1234_5678, false)));
        setup(&h);
        NOISE_REFERENCE.set(None);

        let before = ALLOCS.get();
        let start = Instant::now();
        for chunk in out.chunks_exact_mut(block) {
            mixer.render(chunk, rate as f32);
        }
        let elapsed = start.elapsed();
        assert_eq!(ALLOCS.get(), before, "allocation while rendering {name}");
        let hashes: Vec<_> = out
            .chunks_exact(block)
            .map(|chunk| {
                chunk.iter().flatten().fold(0xcbf29ce484222325u64, |hash, sample| {
                    (hash ^ u64::from(sample.to_bits())).wrapping_mul(0x100000001b3)
                })
            })
            .collect();
        if run == 0 {
            reference = hashes;
        } else {
            assert_eq!(hashes, reference);
            times[run - 1] = elapsed.as_secs_f64() * 1e9 / frames as f64;
        }
    }
    if std::env::var_os("DS5_BENCH_HASHES").is_some() {
        println!("buffers {rate} {name} {reference:016x?}");
    }
    times.sort_unstable_by(f64::total_cmp);
    let hash = reference.iter().fold(0u64, |h, x| h.rotate_left(7) ^ x);
    println!("{rate:5} Hz {name:10} {:7.2} ns/frame  {hash:016x}", times[times.len() / 2]);
}

#[test]
#[ignore = "offline timing benchmark"]
fn bench_mixer() {
    println!();
    // Bluetooth haptics, Bluetooth speaker (same mixer), USB audio.
    for (rate, block) in [(3000, 32), (45000, 200), (48000, 240)] {
        measure("64 voices", voices, rate, block);
        measure("ducking", ducking, rate, block);
        measure("footsteps", footsteps, rate, block);
        measure("effects", named, rate, block);
    }
}
