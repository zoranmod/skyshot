//! The see-through material from Skyfold: what is behind shows through, blurred, under a dark
//! tint with a hairline edge and a soft shadow.

use crate::draw::*;
use tiny_skia::*;

// (the layered-window surface the glass is shown on, on Windows)
#[cfg(windows)]
pub use crate::win::layer::Layer;

const DOWN: usize = 4;

/// A blurred, quarter-size copy of the rectangle (x, y, w, h) of a BGRA image.
pub fn backdrop(src: &[u8], sw: usize, sh: usize, x: i32, y: i32, w: i32, h: i32) -> Option<Pixmap> {
    if w <= 0 || h <= 0 || sw == 0 || sh == 0 {
        return None;
    }
    let (bw, bh) = ((w as usize).div_ceil(DOWN), (h as usize).div_ceil(DOWN));
    let mut a = vec![[0f32; 3]; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let mut acc = [0u32; 3];
            for (oy, ox) in [(0usize, 0usize), (0, 2), (2, 0), (2, 2), (1, 1), (3, 3), (1, 3), (3, 1)] {
                let px = (x + (bx * DOWN + ox) as i32).clamp(0, sw as i32 - 1) as usize;
                let py = (y + (by * DOWN + oy) as i32).clamp(0, sh as i32 - 1) as usize;
                let i = (py * sw + px) * 4;
                acc[0] += src[i] as u32;
                acc[1] += src[i + 1] as u32;
                acc[2] += src[i + 2] as u32;
            }
            a[by * bw + bx] = [acc[0] as f32 / 8.0, acc[1] as f32 / 8.0, acc[2] as f32 / 8.0];
        }
    }
    // Three box passes each way come close to a Gaussian. A large surface is blurred more: over
    // a whole window, desktop icons and edges behind it would otherwise stay as smudges. (A
    // running sum: the cost does not grow with the radius. Fractions are kept, so that smooth
    // backgrounds do not come out in steps.)
    let r = (bw.min(bh) as i32 / 7).clamp(5, 22);
    let n = (2 * r + 1) as f32;
    let mut line = vec![[0f32; 3]; bw.max(bh)];
    for _ in 0..3 {
        for (len, stride, starts) in [(bw, 1usize, bh), (bh, bw, bw)] {
            for k in 0..starts {
                let base = if stride == 1 { k * bw } else { k };
                let at = |i: i32| a[base + (i.clamp(0, len as i32 - 1) as usize) * stride];
                let mut acc = [0f32; 3];
                for d in -r..=r {
                    let p = at(d);
                    acc = [acc[0] + p[0], acc[1] + p[1], acc[2] + p[2]];
                }
                for i in 0..len as i32 {
                    line[i as usize] = [acc[0] / n, acc[1] / n, acc[2] / n];
                    let (out, inn) = (at(i - r), at(i + r + 1));
                    acc = [acc[0] - out[0] + inn[0], acc[1] - out[1] + inn[1], acc[2] - out[2] + inn[2]];
                }
                for i in 0..len {
                    a[base + i * stride] = line[i];
                }
            }
        }
    }
    // (rounded with a little noise, different for each pixel: no bands on a smooth background)
    let mut data = Vec::with_capacity(bw * bh * 4);
    for (i, p) in a.iter().enumerate() {
        let h = (i as u32).wrapping_mul(2654435761).rotate_left(13).wrapping_mul(0x9E3779B1);
        let noise = (h >> 24) as f32 / 255.0;
        let q = |v: f32| (v + noise).floor().clamp(0.0, 255.0) as u8;
        data.extend_from_slice(&[q(p[0]), q(p[1]), q(p[2]), 255]);
    }
    Pixmap::from_vec(data, IntSize::from_wh(bw as u32, bh as u32)?)
}

/// A glass panel: shadow, the blurred backdrop, Skyfold's dark tint, a light hairline.
///
/// `tint` is how dense the dark layer is (185 on the desktop; more over bright pages).
pub fn panel(pm: &mut PixmapMut, bd: Option<&Pixmap>, x: f32, y: f32, w: f32, h: f32, r: f32, sc: f32, tint: u8) {
    // A soft shadow that fades out with no visible edge, and a thin contact line.
    for i in (1..=14).rev() {
        let g = i as f32 * 2.0 * sc;
        let f = 1.0 - i as f32 / 15.0;
        let a = (14.0 * f * f).round().max(1.0) as u8;
        fill_rrect(pm, x - g, y - g + 8.0 * sc, w + 2.0 * g, h + 2.0 * g, r + g, 0x000000, a);
    }
    stroke_rrect(pm, x - 1.0, y - 1.0, w + 2.0, h + 2.0, r + 1.0, 1.0, 0x000000, 70);
    let Some(path) = rrect(x, y, w, h, r) else { return };
    match bd {
        Some(bd) => {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.shader = Pattern::new(
                bd.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.0,
                Transform::from_scale(DOWN as f32, DOWN as f32).post_translate(x, y),
            );
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            let d = bd.data();
            let n = (d.len() / 4).max(1) as u32;
            // A large surface is calmed: its colours are pulled towards their average, so that
            // a bright window or a strong colour behind it shows as a hint and not as a cloud.
            // A small panel keeps what is behind it. (Measured in units, not pixels: the same
            // on every screen.)
            let keep = (1.0 - (w.min(h) / sc - 192.0) / 288.0).clamp(0.22, 1.0);
            if keep < 1.0 {
                let mut m = [0u64; 3];
                for q in d.as_chunks::<4>().0 {
                    m = [m[0] + q[0] as u64, m[1] + q[1] as u64, m[2] + q[2] as u64];
                }
                let mut avg = Paint::default();
                avg.anti_alias = true;
                avg.set_color_rgba8((m[0] / n as u64) as u8, (m[1] / n as u64) as u8, (m[2] / n as u64) as u8, ((1.0 - keep) * 255.0) as u8);
                pm.fill_path(&path, &avg, FillRule::Winding, Transform::identity(), None);
            }
            // Over a bright page the tint gets denser, so the text keeps its contrast.
            let lum = d.as_chunks::<4>().0.iter().map(|p| (p[0] as u32 + p[1] as u32 * 2 + p[2] as u32) / 4).sum::<u32>() / n;
            // (the light theme does the opposite: denser over a dark page)
            let lum = if theme() == 1 { 255 - lum } else { lum };
            let tint = if theme() == 2 {
                // OLED is black glass: only a trace of what is behind shows, on any page.
                238 + 10 * lum / 255
            } else {
                (tint as u32 + (215u32.saturating_sub(tint as u32)) * lum / 255).min(240)
            };
            pm.fill_path(&path, &paint(glass_rgb(), tint as u8), FillRule::Winding, Transform::identity(), None);
        }
        None => pm.fill_path(&path, &paint(solid_rgb(), 255), FillRule::Winding, Transform::identity(), None),
    }
    // One hairline of one physical pixel, which also follows the rounded corners.
    stroke_rrect(pm, x, y, w, h, r, 1.0, layer(), la(30));
}

/// Blurs what is already drawn inside the rectangle (the blur tool).
pub fn blur_rect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32) {
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let (xi, yi, wi, hi) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    let Some(bd) = backdrop(pm.as_ref().data(), pw, ph, xi, yi, wi, hi) else { return };
    let Some(rect) = Rect::from_xywh(xi as f32, yi as f32, wi as f32, hi as f32) else { return };
    let mut p = Paint::default();
    p.shader = Pattern::new(
        bd.as_ref(),
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        1.0,
        Transform::from_scale(DOWN as f32, DOWN as f32).post_translate(xi as f32, yi as f32),
    );
    pm.fill_rect(rect, &p, Transform::identity(), None);
}
