//! What a device already shows, so that only what changed is sent. Now and then a part goes out
//! although it didn't, in case the device has forgotten it.

use super::Color;

#[derive(Default)]
pub struct Changed {
    parts: Vec<Vec<Color>>,
    shown: usize,
}

impl Changed {
    /// Gives `send` the place of the first light of each part of `room` lights, and its colors.
    pub fn show(&mut self, colors: &[Color], room: usize, mut send: impl FnMut(usize, &[Color]) -> Result<(), String>) -> Result<(), String> {
        let room = room.max(1);
        self.parts.resize(colors.len().div_ceil(room), vec![]);
        self.shown = self.shown.wrapping_add(1);
        for (n, part) in colors.chunks(room).enumerate() {
            if self.parts[n] == part && self.shown % 64 != n {
                continue;
            }
            // Forgotten first: after a fault it is sent again.
            self.parts[n].clear();
            send(n * room, part)?;
            self.parts[n] = part.to_vec();
        }
        Ok(())
    }
}

/// Exactly `count` colors: lights without one go dark.
pub fn full(colors: &[Color], count: usize) -> Vec<Color> {
    colors.iter().copied().chain(std::iter::repeat([0; 3])).take(count).collect()
}

/// A single row from left to right.
pub fn row(count: usize) -> Vec<(f32, f32)> {
    (0..count).map(|i| (if count > 1 { i as f32 / (count - 1) as f32 } else { 0.5 }, 0.5)).collect()
}

/// The places of a grid, `columns` wide, where there is a light: each with what is written there.
pub fn grid<T: Copy + PartialEq>(columns: usize, cells: &[T], none: T) -> (Vec<T>, Vec<(f32, f32)>) {
    let part = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
    let rows = cells.len().div_ceil(columns);
    cells.iter().enumerate().filter(|(_, c)| **c != none).map(|(i, c)| (*c, (part(i % columns, columns), part(i / columns, rows)))).unzip()
}
