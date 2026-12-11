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
    shadow(pm, x, y, w, h, r, sc);
    stroke_rrect(pm, x - 1.0, y - 1.0, w + 2.0, h + 2.0, r + 1.0, 1.0, 0x000000, 70);
    let Some(path) = rrect(x, y, w, h, r) else { return };
    fill(pm, bd, &path, x, y, w, h, sc, tint);
    // One hairline of one physical pixel, which also follows the rounded corners.
    stroke_rrect(pm, x, y, w, h, r, 1.0, layer(), la(30));
}

/// The panel's shadow: fourteen soft layers, each drawn round the panel only (the glass covers
/// all of the inside; a hole 2 pixels in from its edge keeps that soft edge on its shadow). It
/// depends on nothing but the panel's size, so it is drawn once into a picture of its own and
/// laid down from there: drawn every frame it was most of a frame of the toolbar at the larger
/// sizes (fourteen fills the size of the panel and more).
fn shadow(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, sc: f32) {
    thread_local! {
        // (a few: the toolbar, its row, the colour panel and a tooltip are on screen together)
        static KEPT: std::cell::RefCell<Vec<([i32; 6], Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let reach = 28.0 * sc;
    let (ox, oy) = ((x - reach).floor(), (y - reach).floor());
    let (fx, fy) = (x - reach - ox, y - reach - oy);
    let q = |v: f32| (v * 64.0).round() as i32;
    let key = [q(w), q(h), q(r), q(sc), q(fx), q(fy)];
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if let Some(i) = k.iter().position(|(kk, _)| *kk == key) {
            let e = k.remove(i);
            k.insert(0, e);
        } else {
            let (pw, ph) = ((w + 2.0 * reach + 2.0).ceil() as u32, (h + 2.0 * reach + 8.0 * sc + 2.0).ceil() as u32);
            let Some(mut pix) = Pixmap::new(pw.max(1), ph.max(1)) else { return };
            {
                let mut p = pix.as_mut();
                let (x, y) = (reach + fx, reach + fy);
                let hole = rrect(x + 2.0, y + 2.0, (w - 4.0).max(0.1), (h - 4.0).max(0.1), (r - 2.0).max(0.01));
                for i in (1..=14).rev() {
                    let g = i as f32 * 2.0 * sc;
                    let f = 1.0 - i as f32 / 15.0;
                    let a = (14.0 * f * f).round().max(1.0) as u8;
                    match (rrect(x - g, y - g + 8.0 * sc, w + 2.0 * g, h + 2.0 * g, r + g), &hole) {
                        (Some(outer), Some(hole)) => {
                            let mut pb = PathBuilder::new();
                            pb.push_path(&outer);
                            pb.push_path(hole);
                            if let Some(ring) = pb.finish() {
                                p.fill_path(&ring, &paint(0x000000, a), FillRule::EvenOdd, Transform::identity(), None);
                            }
                        }
                        _ => fill_rrect(&mut p, x - g, y - g + 8.0 * sc, w + 2.0 * g, h + 2.0 * g, r + g, 0x000000, a),
                    }
                }
            }
            k.insert(0, (key, pix));
            // (a few, and at most 24 MB: a window whose height glides asks for a new size every
            // frame, and eight pictures of a large window held 58 MB for the whole run)
            k.truncate(8);
            // (the one just drawn always stays, however large)
            let (mut bytes, mut first) = (0usize, true);
            k.retain(|(_, p)| {
                let keep = first || bytes + p.data().len() <= 24 << 20;
                first = false;
                if keep {
                    bytes += p.data().len();
                }
                keep
            });
        }
        if let Some((_, pix)) = k.first() {
            pm.draw_pixmap(ox as i32, oy as i32, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    });
}

/// The glass itself in any shape (`path`), without the shadow and the edge: the blurred backdrop
/// `bd` (taken at (x, y), w by h) under the tint. The round menu is drawn with this.
pub fn fill(pm: &mut PixmapMut, bd: Option<&Pixmap>, path: &Path, x: f32, y: f32, w: f32, h: f32, sc: f32, tint: u8) {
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
            pm.fill_path(path, &p, FillRule::Winding, Transform::identity(), None);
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
                pm.fill_path(path, &avg, FillRule::Winding, Transform::identity(), None);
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
            pm.fill_path(path, &paint(glass_rgb(), tint as u8), FillRule::Winding, Transform::identity(), None);
        }
        None => pm.fill_path(path, &paint(solid_rgb(), 255), FillRule::Winding, Transform::identity(), None),
    }
}
