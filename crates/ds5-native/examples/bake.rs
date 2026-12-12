//! Renders the effect library to WAV files without a controller, to listen to, plot or
//! import into an editor: `cargo run --example bake -- out_dir`.
//!
//! Files are 48 kHz stereo float, left and right grips on the two channels.

use std::io::Write;

use ds5_native::haptics::effects::{self, Foot, Gun, Surface};
use ds5_native::haptics::{Source, SourceExt, render_offline};

fn write_wav(path: &std::path::Path, frames: &[[f32; 2]], rate: u32) -> std::io::Result<()> {
    let data_len = (frames.len() * 8) as u32;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * 8).to_le_bytes())?;
    f.write_all(&8u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for fr in frames {
        f.write_all(&fr[0].to_le_bytes())?;
        f.write_all(&fr[1].to_le_bytes())?;
    }
    f.flush()
}

fn main() -> std::io::Result<()> {
    let dir =
        std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "haptics-wav".into()));
    std::fs::create_dir_all(&dir)?;
    let effects: Vec<(&str, Box<dyn Source>, f32)> = vec![
        ("footstep-concrete", effects::footstep(Surface::Concrete, Foot::Left, 1.0), 1.0),
        ("footstep-gravel", effects::footstep(Surface::Gravel, Foot::Right, 1.0), 1.0),
        ("footstep-metal", effects::footstep(Surface::Metal, Foot::Left, 1.0), 1.0),
        ("footstep-snow", effects::footstep(Surface::Snow, Foot::Right, 1.0), 1.0),
        ("footstep-ice", effects::footstep(Surface::Ice, Foot::Left, 1.0), 1.0),
        ("footstep-glass", effects::footstep(Surface::Glass, Foot::Right, 1.0), 1.0),
        ("footstep-leaves", effects::footstep(Surface::Leaves, Foot::Left, 1.0), 1.0),
        ("footstep-dry-soil", effects::footstep(Surface::DrySoil, Foot::Right, 1.0), 1.0),
        ("impact", effects::impact(1.0).boxed(), 1.0),
        ("explosion", effects::explosion(1.0).boxed(), 3.0),
        ("gunshot-rifle", effects::gunshot(Gun::Rifle).boxed(), 1.0),
        ("automatic-fire", effects::automatic_fire(Gun::Smg, 900.0).boxed(), 1.5),
        ("reload", effects::reload().boxed(), 1.5),
        ("rain", effects::rain(0.6).boxed(), 3.0),
        ("engine", effects::engine(2500.0).boxed(), 2.0),
        ("heartbeat", effects::heartbeat(70.0).boxed(), 3.0),
        ("wind", effects::wind(0.8).boxed(), 3.0),
        ("thunder", effects::thunder().boxed(), 4.0),
    ];
    for (name, source, seconds) in effects {
        let frames = render_offline(source, 48_000, seconds);
        let path = dir.join(format!("{name}.wav"));
        write_wav(&path, &frames, 48_000)?;
        println!("{}", path.display());
    }
    Ok(())
}
