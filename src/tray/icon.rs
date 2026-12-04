//! Procedurally drawn tray icon (no image assets needed).

use tray_icon::Icon;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Off,
    On,
    Connected,
}

/// Procedurally drawn icon: coloured disc with the Bluetooth rune.
pub fn icon(look: Look) -> Icon {
    const N: usize = 64;
    let bg: [u8; 3] = match look {
        Look::Off => [110, 110, 115],
        Look::On | Look::Connected => [40, 120, 230],
    };
    // Rune polyline in a 0..1 box.
    let pts = [(0.30, 0.32), (0.68, 0.66), (0.50, 0.84), (0.50, 0.16), (0.68, 0.34), (0.30, 0.68)];
    let seg_dist = |px: f32, py: f32, a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt()
    };
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (px, py) = ((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32);
            let r = ((px - 0.5).powi(2) + (py - 0.5).powi(2)).sqrt();
            let disc = (0.48 - r) * N as f32 + 0.5;
            let mut c = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
            let mut a = disc.clamp(0.0, 1.0);
            let d = pts.windows(2).map(|w| seg_dist(px, py, w[0], w[1])).fold(f32::MAX, f32::min);
            let rune = ((0.045 - d) * N as f32 + 0.5).clamp(0.0, 1.0);
            for ch in &mut c {
                *ch = *ch * (1.0 - rune) + 255.0 * rune;
            }
            if look == Look::Connected {
                let gd = ((px - 0.80).powi(2) + (py - 0.80).powi(2)).sqrt();
                let ring = ((0.20 - gd) * N as f32 + 0.5).clamp(0.0, 1.0);
                let dot = ((0.15 - gd) * N as f32 + 0.5).clamp(0.0, 1.0);
                for ch in &mut c {
                    *ch *= 1.0 - ring; // dark ring separating the dot
                }
                let g = [52.0, 199.0, 89.0];
                for i in 0..3 {
                    c[i] = c[i] * (1.0 - dot) + g[i] * dot;
                }
                a = a.max(ring);
            }
            let o = (y * N + x) * 4;
            rgba[o..o + 3].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8]);
            rgba[o + 3] = (a * 255.0) as u8;
        }
    }
    Icon::from_rgba(rgba, N as u32, N as u32).expect("valid icon")
}
