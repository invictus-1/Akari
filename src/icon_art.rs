// The app icon, drawn in code so every size is crisp: a dark rounded tile (surface-1, line
// border) with three lit LEDs — channel red, green, blue — and a soft glow under each.
// Shared by build.rs (the .ico embedded in the executables) and the programs (tray, window).

/// RGBA pixels, `size`×`size`, top row first.
pub fn draw_icon(size: u32) -> Vec<u8> {
    let n = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let leds: [(f32, [f32; 3]); 3] = [
        (0.27, [1.0, 0.231, 0.306]), // #FF3B4E
        (0.50, [0.184, 0.878, 0.478]), // #2FE07A
        (0.73, [0.231, 0.510, 1.0]), // #3B82FF
    ];
    let tile = [0.078, 0.090, 0.110]; // #14171C
    let border = [0.165, 0.184, 0.220]; // #2A2F38
    let radius = n * 0.22;
    let led_r = n * if size <= 16 { 0.14 } else { 0.105 };
    let glow_r = n * 0.20;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded-square coverage with a one-pixel antialiased edge.
            let (dx, dy) = ((fx - n / 2.0).abs() - (n / 2.0 - radius), (fy - n / 2.0).abs() - (n / 2.0 - radius));
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius;
            let cover = (0.5 - outside).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let edge = (outside + n * 0.045).clamp(0.0, 1.0); // border band just inside the edge
            let mut c = [0.0f32; 3];
            for i in 0..3 {
                c[i] = tile[i] + (border[i] - tile[i]) * edge;
            }
            for &(cx, rgb) in &leds {
                let d = ((fx - cx * n).powi(2) + (fy - n * 0.5).powi(2)).sqrt();
                let glow = if size > 24 { (1.0 - d / glow_r).clamp(0.0, 1.0).powi(2) * 0.45 } else { 0.0 };
                let dot = (led_r + 0.5 - d).clamp(0.0, 1.0);
                let a = dot.max(glow);
                for i in 0..3 {
                    c[i] = c[i] + (rgb[i] - c[i]) * a;
                }
            }
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (cover * 255.0) as u8]);
        }
    }
    px
}
