// QuietFlow's icon, drawn with code (no image file needed). Used by build.rs for the program's
// .ico and by the app for its window icon and sidebar logo. Only uses the standard library.

/// RGBA pixels of the icon at `size` × `size`: a dark rounded square with five voice bars,
/// the middle one coral.
#[allow(dead_code)]
pub fn render_icon(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let ss = 4u32; // 4×4 samples per pixel for smooth edges
    let radius = s * 0.23;
    let heights = [0.30f32, 0.52, 0.74, 0.52, 0.30];
    let bar_w = (s * 0.09).max(1.0);
    let gap = s * 0.055;
    let total = 5.0 * bar_w + 4.0 * gap;
    let x0 = (s - total) / 2.0;
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut hits) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let fx = x as f32 + (sx as f32 + 0.5) / ss as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / ss as f32;
                    if !in_round_rect(fx, fy, 0.0, 0.0, s, s, radius) {
                        continue;
                    }
                    // Background: deep indigo at the top-left fading to near-black.
                    let t = ((fx + fy) / (2.0 * s)).min(1.0);
                    let mut c = (lerp(46.0, 22.0, t), lerp(42.0, 21.0, t), lerp(78.0, 20.0, t));
                    for (i, hf) in heights.iter().enumerate() {
                        let bx = x0 + i as f32 * (bar_w + gap);
                        let bh = s * hf;
                        let by = (s - bh) / 2.0;
                        if in_round_rect(fx, fy, bx, by, bar_w, bh, bar_w / 2.0) {
                            c = if i == 2 { (240.0, 78.0, 67.0) } else { (255.0, 255.0, 255.0) };
                        }
                    }
                    r += c.0;
                    g += c.1;
                    b += c.2;
                    hits += 1.0;
                }
            }
            if hits > 0.0 {
                let i = ((y * size + x) * 4) as usize;
                px[i] = (r / hits) as u8;
                px[i + 1] = (g / hits) as u8;
                px[i + 2] = (b / hits) as u8;
                px[i + 3] = (hits / (ss * ss) as f32 * 255.0) as u8;
            }
        }
    }
    px
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Is the point inside the rounded rectangle? (Written without clamp(), which panics if its
/// bounds cross through rounding.)
fn in_round_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    if px < x || px > x + w || py < y || py > y + h {
        return false;
    }
    let r = r.min(w / 2.0).min(h / 2.0);
    let cx = if px < x + r { x + r } else if px > x + w - r { x + w - r } else { px };
    let cy = if py < y + r { y + r } else if py > y + h - r { y + h - r } else { py };
    let (dx, dy) = (px - cx, py - cy);
    dx * dx + dy * dy <= r * r
}
