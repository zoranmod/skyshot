//! The see-through material from Skyfold: what is behind shows through, blurred, under a dark
//! tint with a hairline edge and a soft shadow. Also the layered-window surface it is shown on.

use crate::draw::*;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use tiny_skia::*;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

const DOWN: usize = 4;

/// A blurred, quarter-size copy of the rectangle (x, y, w, h) of a BGRA image.
pub fn backdrop(src: &[u8], sw: usize, sh: usize, x: i32, y: i32, w: i32, h: i32) -> Option<Pixmap> {
    if w <= 0 || h <= 0 || sw == 0 || sh == 0 {
        return None;
    }
    let (bw, bh) = ((w as usize).div_ceil(DOWN), (h as usize).div_ceil(DOWN));
    let mut a = vec![[0u32; 3]; bw * bh];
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
            a[by * bw + bx] = [acc[0] / 8, acc[1] / 8, acc[2] / 8];
        }
    }
    // Three box passes each way come close to a Gaussian.
    let r = 5i32;
    let mut b = a.clone();
    for _ in 0..3 {
        for yy in 0..bh {
            for xx in 0..bw {
                let mut acc = [0u32; 3];
                for d in -r..=r {
                    let p = a[yy * bw + (xx as i32 + d).clamp(0, bw as i32 - 1) as usize];
                    acc[0] += p[0];
                    acc[1] += p[1];
                    acc[2] += p[2];
                }
                let n = (2 * r + 1) as u32;
                b[yy * bw + xx] = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        }
        for yy in 0..bh {
            for xx in 0..bw {
                let mut acc = [0u32; 3];
                for d in -r..=r {
                    let p = b[(yy as i32 + d).clamp(0, bh as i32 - 1) as usize * bw + xx];
                    acc[0] += p[0];
                    acc[1] += p[1];
                    acc[2] += p[2];
                }
                let n = (2 * r + 1) as u32;
                a[yy * bw + xx] = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        }
    }
    let mut data = Vec::with_capacity(bw * bh * 4);
    for p in &a {
        data.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, 255]);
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
            // Over a bright page the tint gets denser, so the text keeps its contrast.
            let d = bd.data();
            let n = (d.len() / 4).max(1) as u32;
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

/// A premultiplied BGRA surface for a layered (per-pixel alpha) window.
pub struct Layer {
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
}

impl Layer {
    pub fn new(w: i32, h: i32) -> Option<Layer> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bi: BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, dib);
            Some(Layer { dc, dib, old, bits: bits as *mut u8, w, h })
        }
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }

    /// Shows the surface as the window's content, with the window at (x, y) on the screen.
    /// `alpha` fades the whole surface (255 = as drawn).
    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        unsafe {
            GdiFlush();
            let dst = POINT { x, y };
            let size = SIZE { cx: self.w, cy: self.h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 1 };
            UpdateLayeredWindow(hwnd, null_mut(), &dst, &size, self.dc, &src, 0, &blend, ULW_ALPHA);
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.dib);
            DeleteDC(self.dc);
        }
    }
}
