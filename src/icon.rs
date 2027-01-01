//! Akari's icon as pixels, for the window. Windows itself takes it from the program (`build.rs`).
//! `design/icon/icon.py` draws it.

const ICO: &[u8] = include_bytes!("../assets/akari.ico");

/// RGBA pixels, `size` by `size`, top row first. Only the sizes up to 128 that the file has.
pub fn pixels(size: u32) -> Option<Vec<u8>> {
    let long = |at: usize| ICO.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let n = size as usize;
    let at = (0..ICO[4] as usize).map(|i| 6 + 16 * i).find(|&e| n <= 128 && ICO[e] as usize == n)?;
    let from = long(at + 12)? + 40;
    let bgra = ICO.get(from..from + n * n * 4)?;
    Some(bgra.chunks_exact(n * 4).rev().flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]])).collect())
}

#[cfg(test)]
#[test]
fn the_icon_can_be_read() {
    for n in [16, 64, 128] {
        let p = pixels(n).unwrap();
        assert_eq!(p.len(), (n * n * 4) as usize);
        let at = |x: u32, y: u32| &p[((y * n + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0)[3], 0, "the corner is clear");
        assert!(at(n / 2, n / 2)[0] > 200 && at(n / 2, n / 2)[2] < 200, "the lantern is warm");
        let (top, bottom) = (at(n / 2, n / 9), at(n / 2, n - 1 - n / 9));
        assert!(top[0] > top[1] && bottom[1] > bottom[0], "red is at the top, green at the bottom");
    }
    assert!(pixels(256).is_none() && pixels(17).is_none());
}
