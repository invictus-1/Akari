//! Renders every effect to a BMP for a look without touching hardware: one band per effect,
//! position across (a 60-LED strip), time down (12 s at 30 fps).
//!   cargo run --release --example effect_sheet -- out.bmp [#color] [#color2]

use akari_core::effects::{Effect, Kind, parse_hex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "effects.bmp".into());
    let color = args.get(1).and_then(|s| parse_hex(s)).unwrap_or([0x9B, 0x30, 0xFF]);
    let color2 = args.get(2).and_then(|s| parse_hex(s)).unwrap_or([0x3B, 0x82, 0xFF]);
    let (leds, cell, rows, gap) = (60usize, 8usize, 360usize, 12usize);
    let (w, h) = (Kind::ALL.len() * (leds * cell + gap) - gap, rows);
    let mut px = vec![[16u8; 3]; w * h];
    for (k, kind) in Kind::ALL.iter().enumerate() {
        let e = Effect { kind: *kind, color, color2, speed: 1.0, brightness: 1.0 };
        for y in 0..rows {
            let t = y as f64 / 30.0;
            // The temperature band: cool at the top, hot at the bottom.
            akari_core::effects::set_heat(y as f32 / (rows - 1) as f32);
            for i in 0..leds {
                let c = e.sample((i as f32 + 0.5) / leds as f32, 0.5, t);
                for dx in 0..cell - 1 {
                    px[y * w + k * (leds * cell + gap) + i * cell + dx] = c;
                }
            }
        }
    }
    let row = (w * 3).div_ceil(4) * 4;
    let mut f = Vec::with_capacity(54 + row * h);
    f.extend_from_slice(b"BM");
    f.extend_from_slice(&((54 + row * h) as u32).to_le_bytes());
    f.extend_from_slice(&[0; 4]);
    f.extend_from_slice(&54u32.to_le_bytes());
    f.extend_from_slice(&40u32.to_le_bytes());
    f.extend_from_slice(&(w as i32).to_le_bytes());
    f.extend_from_slice(&(-(h as i32)).to_le_bytes());
    f.extend_from_slice(&[1, 0, 24, 0]);
    f.extend_from_slice(&[0; 24]);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = px[y * w + x];
            f.extend_from_slice(&[b, g, r]);
        }
        f.resize(54 + (y + 1) * row, 0);
    }
    std::fs::write(&out, f).expect("write the sheet");
    println!("{out}: {} effects, left to right: {}", Kind::ALL.len(), Kind::ALL.map(|k| k.name()).join(", "));
}
