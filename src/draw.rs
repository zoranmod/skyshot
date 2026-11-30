//! Drawing with tiny-skia. Buffers are BGRA as Windows wants them, so colours swap R and B.

use tiny_skia::*;

/// The look of every surface: 0 dark, 1 light, 2 OLED (nearly black). Chosen in the tray panel.
static THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_theme(t: u8) {
    THEME.store(t.min(2), std::sync::atomic::Ordering::Relaxed);
}

pub fn theme() -> u8 {
    THEME.load(std::sync::atomic::Ordering::Relaxed)
}

fn pick(dark: u32, light: u32, oled: u32) -> u32 {
    [dark, light, oled][theme() as usize]
}

/// Text.
pub fn ink() -> u32 {
    pick(0xf3f5f8, 0x1a1c21, 0xf5f6f8)
}

/// Text one step quieter (labels of settings).
pub fn soft() -> u32 {
    pick(0xdfe3e9, 0x2a2e35, 0xe3e6ea)
}

/// Secondary text and quiet icons.
pub fn muted() -> u32 {
    pick(0xb3bbc6, 0x566070, 0xb0b7c1)
}

/// Secondary text under the mouse.
pub fn muted_hot() -> u32 {
    pick(0xc5cdd7, 0x394150, 0xc8ced6)
}

/// The quietest text (version, shortcuts).
pub fn faint() -> u32 {
    pick(0x959ca6, 0x6b7480, 0x8e959f)
}

/// Text and icons that cannot be used right now.
pub fn dimmed() -> u32 {
    pick(0x7a8492, 0x9aa2ad, 0x6f7781)
}

/// The icon of the tool in use, on its accent tile.
pub fn tool_ink() -> u32 {
    pick(0xcfe2ff, 0x0b4fae, 0xcfe2ff)
}

/// The colour of the see-through layers laid over the glass (cards, hover, hairlines): light
/// on the dark themes, dark on the light one.
pub fn layer() -> u32 {
    pick(0xffffff, 0x000000, 0xffffff)
}

/// How strong such a layer is: a dark layer needs less than a light one to show the same.
pub fn la(a: u8) -> u8 {
    if theme() == 1 {
        ((a as u32 * 6 / 10).max(5)) as u8
    } else {
        a
    }
}

/// The tint of the glass, and what a panel is filled with where glass is not possible.
pub fn glass_rgb() -> u32 {
    pick(0x1e2127, 0xf3f4f7, 0x000000)
}

pub fn solid_rgb() -> u32 {
    pick(0x2a2e35, 0xf8f9fb, 0x0b0b0c)
}
pub const ACCENT: u32 = 0x4a90ff;
pub const RED: u32 = 0xff453a;

pub fn col(rgb: u32, a: u8) -> Color {
    Color::from_rgba8(
        (rgb & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        ((rgb >> 16) & 0xff) as u8,
        a,
    )
}

pub fn paint(rgb: u32, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(col(rgb, a));
    p.anti_alias = true;
    p
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.01);
    let k = r * 0.5523;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_rrect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: u32, a: u8) {
    if let Some(p) = rrect(x, y, w, h, r) {
        pm.fill_path(&p, &paint(rgb, a), FillRule::Winding, Transform::identity(), None);
    }
}

/// A hairline (or thicker) stroke that sits just inside the given rectangle.
pub fn stroke_rrect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, sw: f32, rgb: u32, a: u8) {
    let h2 = sw / 2.0;
    if let Some(p) = rrect(x + h2, y + h2, w - sw, h - sw, (r - h2).max(0.01)) {
        let stroke = Stroke { width: sw, ..Default::default() };
        pm.stroke_path(&p, &paint(rgb, a), &stroke, Transform::identity(), None);
    }
}

pub fn fill_rect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, rgb: u32, a: u8) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut p = paint(rgb, a);
        p.anti_alias = false;
        pm.fill_rect(r, &p, Transform::identity(), None);
    }
}

pub fn fill_circle(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, rgb: u32, a: u8) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        pm.fill_path(&p, &paint(rgb, a), FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_circle(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, rgb: u32, a: u8) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
        let stroke = Stroke { width: w, ..Default::default() };
        pm.stroke_path(&p, &paint(rgb, a), &stroke, Transform::identity(), None);
    }
}

#[derive(Clone, Copy)]
pub struct Arrow {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub color: u32,
    pub width: f32,
}

/// The shapes besides the rectangle, from the rectangle button's menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShapeKind {
    Ellipse,
    /// A straight line from (l, t) to (r, b), in the direction it was drawn.
    Line,
    /// A see-through marker over text, like a highlighter pen.
    Highlight,
    /// A rectangle filled with the colour: hides what is under it completely.
    Filled,
}

impl ShapeKind {
    /// As `config.shape` counts them (0 is the plain rectangle).
    pub fn from_saved(n: u8) -> Option<ShapeKind> {
        [ShapeKind::Ellipse, ShapeKind::Line, ShapeKind::Highlight, ShapeKind::Filled].get((n as usize).wrapping_sub(1)).copied()
    }
}

/// Something drawn over the screenshot, in the order it was made.
#[derive(Clone)]
pub enum Mark {
    Arrow(Arrow),
    /// A rectangle whose contents are blurred beyond reading.
    Blur { l: f32, t: f32, r: f32, b: f32 },
    /// The outline of a rectangle.
    Rect { l: f32, t: f32, r: f32, b: f32, color: u32, width: f32 },
    /// A numbered step: a filled circle of radius `r` around (x, y) with `n` in it.
    Step { x: f32, y: f32, n: u32, color: u32, r: f32 },
    /// A line of text with its top-left corner at (x, y), `px` pixels high.
    Text { x: f32, y: f32, text: String, color: u32, px: f32 },
    /// One of the other shapes (see `ShapeKind`), in the box (l, t) to (r, b).
    Shape { l: f32, t: f32, r: f32, b: f32, color: u32, width: f32, kind: ShapeKind },
}

/// The radius of a numbered step for a size setting (1 to 30) at a display scaling.
pub fn step_r(size: f32, scale: f32) -> f32 {
    ((9.0 + size * 0.9) * scale).round()
}

/// How high typed text is for a size setting (1 to 30) at a display scaling.
pub fn text_px(size: f32, scale: f32) -> f32 {
    ((10.0 + size * 2.4) * scale).round()
}

impl Mark {
    /// The smallest box around the mark: (left, top, right, bottom).
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        match self {
            Mark::Arrow(a) => (a.x1.min(a.x2), a.y1.min(a.y2), a.x1.max(a.x2), a.y1.max(a.y2)),
            Mark::Blur { l, t, r, b } | Mark::Rect { l, t, r, b, .. } | Mark::Shape { l, t, r, b, .. } => (l.min(*r), t.min(*b), l.max(*r), t.max(*b)),
            Mark::Text { x, y, text, px, .. } => {
                let (w, h) = crate::text::measure_px(text, *px);
                (*x, *y, x + w as f32, y + h as f32)
            }
            Mark::Step { x, y, r, .. } => (x - r, y - r, x + r, y + r),
        }
    }

    /// Whether a click at (x, y) lands on the mark.
    pub fn hit(&self, x: f32, y: f32, tol: f32) -> bool {
        match self {
            Mark::Arrow(a) => {
                let (dx, dy) = (a.x2 - a.x1, a.y2 - a.y1);
                let len2 = (dx * dx + dy * dy).max(1.0);
                let t = (((x - a.x1) * dx + (y - a.y1) * dy) / len2).clamp(0.0, 1.0);
                let (px, py) = (a.x1 + t * dx - x, a.y1 + t * dy - y);
                (px * px + py * py).sqrt() <= tol.max(a.width * 0.9)
            }
            Mark::Shape { l, t, r, b, width, kind: ShapeKind::Line, .. } => {
                let (dx, dy) = (r - l, b - t);
                let len2 = (dx * dx + dy * dy).max(1.0);
                let k = (((x - l) * dx + (y - t) * dy) / len2).clamp(0.0, 1.0);
                let (px, py) = (l + k * dx - x, t + k * dy - y);
                (px * px + py * py).sqrt() <= tol.max(width * 0.9)
            }
            Mark::Rect { width, .. } | Mark::Shape { width, kind: ShapeKind::Ellipse, .. } => {
                // (the outline only: the inside stays free for other things)
                let (l, t, r, b) = self.bbox();
                let m = tol.max(width * 0.5);
                let outer = x >= l - m && x <= r + m && y >= t - m && y <= b + m;
                let inner = x > l + m && x < r - m && y > t + m && y < b - m;
                outer && !inner
            }
            _ => {
                let (l, t, r, b) = self.bbox();
                x >= l && x <= r && y >= t && y <= b
            }
        }
    }

    /// The points a selected mark can be reshaped by.
    pub fn handles(&self) -> Vec<(f32, f32)> {
        match self {
            Mark::Arrow(a) => vec![(a.x1, a.y1), (a.x2, a.y2)],
            Mark::Shape { l, t, r, b, kind: ShapeKind::Line, .. } => vec![(*l, *t), (*r, *b)],
            Mark::Blur { l, t, r, b } | Mark::Rect { l, t, r, b, .. } | Mark::Shape { l, t, r, b, .. } => vec![(*l, *t), (*r, *t), (*l, *b), (*r, *b)],
            Mark::Text { .. } | Mark::Step { .. } => Vec::new(),
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Mark::Arrow(a) => {
                a.x1 += dx;
                a.x2 += dx;
                a.y1 += dy;
                a.y2 += dy;
            }
            Mark::Blur { l, t, r, b } | Mark::Rect { l, t, r, b, .. } | Mark::Shape { l, t, r, b, .. } => {
                *l += dx;
                *r += dx;
                *t += dy;
                *b += dy;
            }
            Mark::Text { x, y, .. } | Mark::Step { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
        }
    }

    /// Moves handle `i` (as numbered by `handles`) to (x, y): turns and stretches an arrow,
    /// resizes a rectangle from that corner.
    pub fn set_handle(&mut self, i: usize, x: f32, y: f32) {
        match self {
            Mark::Arrow(a) => {
                if i == 0 {
                    a.x1 = x;
                    a.y1 = y;
                } else {
                    a.x2 = x;
                    a.y2 = y;
                }
            }
            Mark::Shape { l, t, r, b, kind: ShapeKind::Line, .. } => {
                if i == 0 {
                    (*l, *t) = (x, y);
                } else {
                    (*r, *b) = (x, y);
                }
            }
            Mark::Blur { l, t, r, b } | Mark::Rect { l, t, r, b, .. } | Mark::Shape { l, t, r, b, .. } => {
                if i.is_multiple_of(2) {
                    *l = x;
                } else {
                    *r = x;
                }
                if i < 2 {
                    *t = y;
                } else {
                    *b = y;
                }
            }
            Mark::Text { .. } | Mark::Step { .. } => {}
        }
    }

    pub fn set_color(&mut self, c: u32) {
        match self {
            Mark::Arrow(a) => a.color = c,
            Mark::Rect { color, .. } | Mark::Text { color, .. } | Mark::Step { color, .. } | Mark::Shape { color, .. } => *color = c,
            Mark::Blur { .. } => {}
        }
    }

    /// Applies a size setting (1 to 30): line thickness, or the height of text.
    pub fn set_size(&mut self, size: f32, scale: f32) {
        match self {
            Mark::Arrow(a) => a.width = size * scale,
            Mark::Rect { width, .. } | Mark::Shape { width, .. } => *width = size * scale,
            Mark::Text { px, .. } => *px = text_px(size, scale),
            Mark::Step { r, .. } => *r = step_r(size, scale),
            Mark::Blur { .. } => {}
        }
    }
}

pub fn draw_mark(pm: &mut PixmapMut, m: &Mark, ox: f32, oy: f32) {
    match m {
        Mark::Arrow(a) => draw_arrow(pm, a, ox, oy),
        Mark::Blur { .. } => {
            let (l, t, r, b) = m.bbox();
            crate::glass::blur_rect(pm, l - ox, t - oy, r - l, b - t)
        }
        Mark::Rect { color, width, .. } => {
            // A plain outline with square corners, centred on the dragged edge.
            let (l, t, r, b) = m.bbox();
            let sw = (width * 0.6).max(1.0);
            let mut pb = PathBuilder::new();
            pb.move_to(l - ox, t - oy);
            pb.line_to(r - ox, t - oy);
            pb.line_to(r - ox, b - oy);
            pb.line_to(l - ox, b - oy);
            pb.close();
            if let Some(p) = pb.finish() {
                let stroke = Stroke { width: sw, line_join: LineJoin::Miter, ..Default::default() };
                pm.stroke_path(&p, &paint(*color, 255), &stroke, Transform::identity(), None);
            }
        }
        Mark::Step { x, y, n, color, r } => {
            // The number is white, or dark on a light colour, and sits in the middle.
            let (cx, cy) = (x - ox, y - oy);
            fill_circle(pm, cx, cy, *r, *color, 255);
            stroke_circle(pm, cx, cy, *r - 0.5, 1.0, 0x000000, 40);
            let luma = ((color >> 16) & 0xff) * 3 + ((color >> 8) & 0xff) * 6 + (color & 0xff);
            let ink = if luma > 1700 { 0x15181d } else { 0xffffff };
            let label = n.to_string();
            let px = (r * if *n > 9 { 1.0 } else { 1.2 }).round();
            let (tw, th) = crate::text::measure_px(&label, px);
            let (w, h) = (pm.width() as i32, pm.height() as i32);
            crate::text::draw_px(pm.data_mut(), w, h, (cx - tw as f32 / 2.0).round() as i32, (cy - th as f32 / 2.0).round() as i32, &label, px, ink);
        }
        Mark::Text { x, y, text, color, px } => {
            let (w, h) = (pm.width() as i32, pm.height() as i32);
            crate::text::draw_px(pm.data_mut(), w, h, (x - ox).round() as i32, (y - oy).round() as i32, text, *px, *color);
        }
        Mark::Shape { l, t, r, b, color, width, kind } => {
            let sw = (width * 0.6).max(1.0);
            match kind {
                ShapeKind::Line => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(l - ox, t - oy);
                    pb.line_to(r - ox, b - oy);
                    if let Some(p) = pb.finish() {
                        let stroke = Stroke { width: sw, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                        pm.stroke_path(&p, &paint(*color, 255), &stroke, Transform::identity(), None);
                    }
                }
                ShapeKind::Ellipse => {
                    let (l, t, r, b) = m.bbox();
                    if let Some(p) = tiny_skia::Rect::from_ltrb(l - ox, t - oy, r - ox, b - oy).and_then(PathBuilder::from_oval) {
                        let stroke = Stroke { width: sw, ..Default::default() };
                        pm.stroke_path(&p, &paint(*color, 255), &stroke, Transform::identity(), None);
                    }
                }
                ShapeKind::Highlight => {
                    let (l, t, r, b) = m.bbox();
                    fill_rect(pm, l - ox, t - oy, r - l, b - t, *color, 96);
                }
                ShapeKind::Filled => {
                    let (l, t, r, b) = m.bbox();
                    fill_rect(pm, l - ox, t - oy, r - l, b - t, *color, 255);
                }
            }
        }
    }
}

/// An arrow whose shaft widens towards a swept-back head.
pub fn draw_arrow(pm: &mut PixmapMut, a: &Arrow, ox: f32, oy: f32) {
    let (x1, y1, x2, y2) = (a.x1 - ox, a.y1 - oy, a.x2 - ox, a.y2 - oy);
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (-uy, ux);
    let hl = (a.width * 4.0).max(12.0).min(len);
    let hw = hl * 0.45;
    let (bx, by) = (x2 - ux * hl * 0.82, y2 - uy * hl * 0.82);
    let (wx, wy) = (x2 - ux * hl, y2 - uy * hl);
    let s0 = a.width * 0.28;
    let s1 = (a.width * 0.5).min(hw * 0.6);

    let mut pb = PathBuilder::new();
    pb.move_to(x1 + px * s0, y1 + py * s0);
    pb.line_to(bx + px * s1, by + py * s1);
    pb.line_to(wx + px * hw, wy + py * hw);
    pb.line_to(x2, y2);
    pb.line_to(wx - px * hw, wy - py * hw);
    pb.line_to(bx - px * s1, by - py * s1);
    pb.line_to(x1 - px * s0, y1 - py * s0);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint(a.color, 255), FillRule::Winding, Transform::identity(), None);
    }
}

/// Skyfold's line icons: a 20 x 20 grid, 1.6 px round strokes.
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Arrow,
    Undo,
    Copy,
    Save,
    Close,
    Area,
    Monitor,
    Video,
    Folder,
    Power,
    Stop,
    Blur,
    Install,
    Rect,
    Text,
    Pause,
    Play,
    Trash,
    Check,
    Info,
    Step,
    Scroll,
    Move,
    /// A page with a folded corner and the letters PDF on it.
    Pdf,
    /// A cog wheel: settings.
    Gear,
    /// A keyboard: shortcuts.
    Keys,
    /// A push pin: keeps a window open, or an entry in the list.
    Pin,
    /// An ellipse, a line, a highlighter, a filled box: the other shapes.
    Ellipse,
    Line,
    Highlight,
    Filled,
    /// A small chevron pointing down: opens a menu.
    Chevron,
    /// Lines of text inside the corners of a frame: reads the text in the selection.
    Ocr,
}

fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
    let n = 28;
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
}

/// A three-quarter arc that turns with `a0` (a "working" mark).
pub fn draw_spinner(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, a0: f32, w: f32, rgb: u32) {
    let mut pb = PathBuilder::new();
    arc(&mut pb, cx, cy, r, a0, a0 + std::f32::consts::PI * 1.5);
    if let Some(p) = pb.finish() {
        let stroke = Stroke { width: w, line_cap: LineCap::Round, ..Default::default() };
        pm.stroke_path(&p, &paint(rgb, 255), &stroke, Transform::identity(), None);
    }
}

/// The icon in a square of `size` centred on (cx, cy).
pub fn draw_icon(pm: &mut PixmapMut, icon: Icon, cx: f32, cy: f32, size: f32, rgb: u32) {
    let k = size / 20.0;
    let t = Transform::from_scale(k, k).post_translate(cx - size / 2.0, cy - size / 2.0);
    let mut pb = PathBuilder::new();
    match icon {
        Icon::Arrow => {
            pb.move_to(4.5, 15.5);
            pb.line_to(15.0, 5.0);
            pb.move_to(8.0, 5.0);
            pb.line_to(15.0, 5.0);
            pb.line_to(15.0, 12.0);
        }
        Icon::Undo => {
            pb.move_to(7.5, 4.5);
            pb.line_to(3.5, 8.5);
            pb.line_to(7.5, 12.5);
            pb.move_to(3.5, 8.5);
            pb.line_to(12.0, 8.5);
            pb.cubic_to(17.3, 8.5, 17.3, 16.0, 12.0, 16.0);
            pb.line_to(8.5, 16.0);
        }
        Icon::Copy => {
            if let Some(p) = rrect(3.5, 6.5, 10.0, 10.0, 2.0) {
                pb.push_path(&p);
            }
            pb.move_to(7.0, 3.5);
            pb.line_to(14.5, 3.5);
            pb.cubic_to(15.6, 3.5, 16.5, 4.4, 16.5, 5.5);
            pb.line_to(16.5, 13.0);
        }
        Icon::Save => {
            pb.move_to(5.0, 3.5);
            pb.line_to(13.5, 3.5);
            pb.line_to(16.5, 6.5);
            pb.line_to(16.5, 15.0);
            pb.cubic_to(16.5, 15.8, 15.8, 16.5, 15.0, 16.5);
            pb.line_to(5.0, 16.5);
            pb.cubic_to(4.2, 16.5, 3.5, 15.8, 3.5, 15.0);
            pb.line_to(3.5, 5.0);
            pb.cubic_to(3.5, 4.2, 4.2, 3.5, 5.0, 3.5);
            pb.close();
            pb.move_to(6.5, 16.5);
            pb.line_to(6.5, 11.5);
            pb.line_to(13.5, 11.5);
            pb.line_to(13.5, 16.5);
            pb.move_to(7.0, 3.5);
            pb.line_to(7.0, 7.0);
            pb.line_to(11.5, 7.0);
        }
        Icon::Close => {
            pb.move_to(5.5, 5.5);
            pb.line_to(14.5, 14.5);
            pb.move_to(14.5, 5.5);
            pb.line_to(5.5, 14.5);
        }
        Icon::Area => {
            for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let p = |x: f32, y: f32| (10.0 + sx * x, 10.0 + sy * y);
                let (a, b, c, d, e) = (p(-6.5, -2.5), p(-6.5, -5.0), p(-6.5, -6.5), p(-5.0, -6.5), p(-2.5, -6.5));
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                pb.quad_to(c.0, c.1, d.0, d.1);
                pb.line_to(e.0, e.1);
            }
        }
        Icon::Monitor => {
            if let Some(p) = rrect(2.5, 3.5, 15.0, 10.5, 2.0) {
                pb.push_path(&p);
            }
            pb.move_to(10.0, 14.0);
            pb.line_to(10.0, 17.0);
            pb.move_to(6.5, 17.0);
            pb.line_to(13.5, 17.0);
        }
        Icon::Video => {
            if let Some(p) = rrect(2.5, 5.5, 10.5, 9.0, 2.0) {
                pb.push_path(&p);
            }
            pb.move_to(13.0, 9.0);
            pb.line_to(17.5, 6.5);
            pb.line_to(17.5, 13.5);
            pb.line_to(13.0, 11.0);
        }
        Icon::Folder => {
            pb.move_to(2.5, 6.2);
            pb.quad_to(2.5, 4.2, 4.5, 4.2);
            pb.line_to(7.8, 4.2);
            pb.line_to(9.6, 6.0);
            pb.line_to(15.5, 6.0);
            pb.quad_to(17.5, 6.0, 17.5, 8.0);
            pb.line_to(17.5, 14.8);
            pb.quad_to(17.5, 16.8, 15.5, 16.8);
            pb.line_to(4.5, 16.8);
            pb.quad_to(2.5, 16.8, 2.5, 14.8);
            pb.close();
        }
        Icon::Power => {
            pb.move_to(10.0, 3.0);
            pb.line_to(10.0, 9.0);
            let a0 = (-4.5f32).atan2(4.0);
            let a1 = (-4.5f32).atan2(-4.0) + std::f32::consts::TAU;
            arc(&mut pb, 10.0, 10.0, 6.0, a0, a1);
        }
        Icon::Blur => {
            // a drop
            pb.move_to(10.0, 3.0);
            pb.cubic_to(7.5, 6.0, 4.5, 9.5, 4.5, 12.5);
            pb.cubic_to(4.5, 15.5, 7.0, 17.5, 10.0, 17.5);
            pb.cubic_to(13.0, 17.5, 15.5, 15.5, 15.5, 12.5);
            pb.cubic_to(15.5, 9.5, 12.5, 6.0, 10.0, 3.0);
            pb.close();
        }
        Icon::Ellipse => {
            if let Some(p) = tiny_skia::Rect::from_ltrb(3.5, 5.0, 16.5, 15.0).and_then(PathBuilder::from_oval) {
                pb.push_path(&p);
            }
        }
        Icon::Line => {
            pb.move_to(4.5, 15.5);
            pb.line_to(15.5, 4.5);
        }
        Icon::Highlight => {
            // A marker pen, slanted, with its broad tip down.
            pb.move_to(9.0, 4.0);
            pb.line_to(15.5, 10.5);
            pb.line_to(10.5, 15.5);
            pb.line_to(4.0, 9.0);
            pb.close();
        }
        Icon::Filled => {
            if let Some(p) = rrect(3.5, 5.0, 13.0, 10.0, 2.0) {
                pb.push_path(&p);
            }
            pb.move_to(6.0, 8.0);
            pb.line_to(14.0, 8.0);
            pb.move_to(6.0, 10.0);
            pb.line_to(14.0, 10.0);
            pb.move_to(6.0, 12.0);
            pb.line_to(14.0, 12.0);
        }
        Icon::Chevron => {
            pb.move_to(6.0, 8.5);
            pb.line_to(10.0, 12.5);
            pb.line_to(14.0, 8.5);
        }
        Icon::Rect => {
            if let Some(p) = rrect(3.5, 5.0, 13.0, 10.0, 2.0) {
                pb.push_path(&p);
            }
        }
        Icon::Text => {
            pb.move_to(5.0, 5.0);
            pb.line_to(15.0, 5.0);
            pb.move_to(10.0, 5.0);
            pb.line_to(10.0, 15.5);
        }
        Icon::Pause => {
            pb.move_to(7.5, 5.5);
            pb.line_to(7.5, 14.5);
            pb.move_to(12.5, 5.5);
            pb.line_to(12.5, 14.5);
        }
        Icon::Play => {
            pb.move_to(7.5, 5.0);
            pb.line_to(15.0, 10.0);
            pb.line_to(7.5, 15.0);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(rgb, 255), FillRule::Winding, t, None);
            }
            return;
        }
        Icon::Trash => {
            pb.move_to(4.0, 6.0);
            pb.line_to(16.0, 6.0);
            pb.move_to(8.0, 6.0);
            pb.line_to(8.0, 4.0);
            pb.line_to(12.0, 4.0);
            pb.line_to(12.0, 6.0);
            pb.move_to(5.5, 6.0);
            pb.line_to(6.3, 16.0);
            pb.line_to(13.7, 16.0);
            pb.line_to(14.5, 6.0);
        }
        Icon::Move => {
            // arrows to all four sides
            pb.move_to(10.0, 3.0);
            pb.line_to(10.0, 17.0);
            pb.move_to(3.0, 10.0);
            pb.line_to(17.0, 10.0);
            for (x, y, dx, dy) in [(10.0, 3.0, 0.0, 1.0), (10.0, 17.0, 0.0, -1.0), (3.0, 10.0, 1.0, 0.0), (17.0, 10.0, -1.0, 0.0)] {
                // (a small head: two strokes back from the tip, one to each side)
                let (px, py): (f32, f32) = (dy, dx);
                pb.move_to(x + dx * 2.6 + px * 2.6, y + dy * 2.6 + py * 2.6);
                pb.line_to(x, y);
                pb.line_to(x + dx * 2.6 - px * 2.6, y + dy * 2.6 - py * 2.6);
            }
        }
        Icon::Step => {
            // a circle with a 1 in it
            pb.push_circle(10.0, 10.0, 7.0);
            pb.move_to(8.6, 8.0);
            pb.line_to(10.4, 6.8);
            pb.line_to(10.4, 13.4);
        }
        Icon::Scroll => {
            // a page with an arrow running down past its lower edge
            pb.move_to(5.0, 12.5);
            pb.line_to(5.0, 4.5);
            pb.quad_to(5.0, 3.0, 6.5, 3.0);
            pb.line_to(13.5, 3.0);
            pb.quad_to(15.0, 3.0, 15.0, 4.5);
            pb.line_to(15.0, 12.5);
            pb.move_to(10.0, 7.0);
            pb.line_to(10.0, 17.0);
            pb.move_to(7.0, 14.0);
            pb.line_to(10.0, 17.0);
            pb.line_to(13.0, 14.0);
        }
        Icon::Pdf => {
            // The page, in the same line as the other icons...
            pb.move_to(5.5, 2.5);
            pb.line_to(12.0, 2.5);
            pb.line_to(16.0, 6.5);
            pb.line_to(16.0, 16.0);
            pb.cubic_to(16.0, 16.8, 15.3, 17.5, 14.5, 17.5);
            pb.line_to(5.5, 17.5);
            pb.cubic_to(4.7, 17.5, 4.0, 16.8, 4.0, 16.0);
            pb.line_to(4.0, 4.0);
            pb.cubic_to(4.0, 3.2, 4.7, 2.5, 5.5, 2.5);
            pb.close();
            pb.move_to(12.0, 2.5);
            pb.line_to(12.0, 6.5);
            pb.line_to(16.0, 6.5);
            // ...and the three letters across its lower half, in a thinner one.
            let mut lb = PathBuilder::new();
            lb.move_to(5.3, 15.0);
            lb.line_to(5.3, 10.0);
            lb.line_to(6.5, 10.0);
            lb.cubic_to(8.0, 10.0, 8.0, 12.6, 6.5, 12.6);
            lb.line_to(5.3, 12.6);
            lb.move_to(8.8, 10.0);
            lb.line_to(8.8, 15.0);
            lb.line_to(9.8, 15.0);
            lb.cubic_to(11.9, 15.0, 11.9, 10.0, 9.8, 10.0);
            lb.close();
            lb.move_to(12.6, 15.0);
            lb.line_to(12.6, 10.0);
            lb.line_to(14.8, 10.0);
            lb.move_to(12.6, 12.4);
            lb.line_to(14.3, 12.4);
            if let Some(p) = lb.finish() {
                let thin = Stroke { width: 1.2, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                pm.stroke_path(&p, &paint(rgb, 255), &thin, t, None);
            }
        }
        Icon::Gear => {
            pb.push_circle(10.0, 10.0, 2.5);
            pb.push_circle(10.0, 10.0, 5.6);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                pb.move_to(10.0 + 5.6 * a.cos(), 10.0 + 5.6 * a.sin());
                pb.line_to(10.0 + 7.9 * a.cos(), 10.0 + 7.9 * a.sin());
            }
        }
        Icon::Keys => {
            if let Some(p) = rrect(2.5, 5.0, 15.0, 10.0, 2.2) {
                pb.push_path(&p);
            }
            for x in [5.6, 8.5, 11.5, 14.4] {
                pb.move_to(x, 8.2);
                pb.line_to(x + 0.1, 8.2);
            }
            pb.move_to(7.0, 11.8);
            pb.line_to(13.0, 11.8);
        }
        Icon::Ocr => {
            // The four corners of a frame...
            pb.move_to(3.0, 6.5);
            pb.line_to(3.0, 4.5);
            pb.cubic_to(3.0, 3.7, 3.7, 3.0, 4.5, 3.0);
            pb.line_to(6.5, 3.0);
            pb.move_to(13.5, 3.0);
            pb.line_to(15.5, 3.0);
            pb.cubic_to(16.3, 3.0, 17.0, 3.7, 17.0, 4.5);
            pb.line_to(17.0, 6.5);
            pb.move_to(17.0, 13.5);
            pb.line_to(17.0, 15.5);
            pb.cubic_to(17.0, 16.3, 16.3, 17.0, 15.5, 17.0);
            pb.line_to(13.5, 17.0);
            pb.move_to(6.5, 17.0);
            pb.line_to(4.5, 17.0);
            pb.cubic_to(3.7, 17.0, 3.0, 16.3, 3.0, 15.5);
            pb.line_to(3.0, 13.5);
            // ...and three lines of text in it.
            pb.move_to(6.5, 7.2);
            pb.line_to(13.5, 7.2);
            pb.move_to(6.5, 10.0);
            pb.line_to(13.5, 10.0);
            pb.move_to(6.5, 12.8);
            pb.line_to(10.8, 12.8);
        }
        Icon::Pin => {
            pb.move_to(6.8, 3.4);
            pb.line_to(13.2, 3.4);
            pb.move_to(8.0, 3.4);
            pb.line_to(8.0, 8.4);
            pb.line_to(5.4, 11.6);
            pb.line_to(14.6, 11.6);
            pb.line_to(12.0, 8.4);
            pb.line_to(12.0, 3.4);
            pb.move_to(10.0, 11.6);
            pb.line_to(10.0, 17.0);
        }
        Icon::Check => {
            pb.move_to(4.5, 10.5);
            pb.line_to(8.0, 14.0);
            pb.line_to(15.5, 6.0);
        }
        Icon::Info => {
            pb.push_circle(10.0, 10.0, 7.5);
            pb.move_to(10.0, 9.0);
            pb.line_to(10.0, 14.0);
            pb.move_to(10.0, 6.3);
            pb.line_to(10.0, 6.5);
        }
        Icon::Install => {
            pb.move_to(10.0, 4.0);
            pb.line_to(10.0, 13.0);
            pb.move_to(6.0, 9.5);
            pb.line_to(10.0, 13.5);
            pb.line_to(14.0, 9.5);
            pb.move_to(4.5, 16.0);
            pb.line_to(15.5, 16.0);
        }
        Icon::Stop => {
            if let Some(p) = rrect(5.5, 5.5, 9.0, 9.0, 1.75) {
                pm.fill_path(&p, &paint(rgb, 255), FillRule::Winding, t, None);
            }
            return;
        }
    }
    if let Some(p) = pb.finish() {
        let stroke = Stroke {
            width: 1.6,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&p, &paint(rgb, 255), &stroke, t, None);
    }
}

/// A hexagonal colour wheel: six hues around, lighter towards a white middle.
pub fn draw_color_wheel(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32) {
    // (clockwise from the top-right corner, as on a colour picker)
    let hues = [0x2f6bff, 0xe23bd0, 0xff3b30, 0xffd60a, 0x34c759, 0x32d6e6];
    let corner = |i: usize, rad: f32| {
        let a = (-60.0 + 60.0 * i as f32).to_radians();
        (cx + rad * a.cos(), cy + rad * a.sin())
    };
    let light = |c: u32, t: f32| {
        let mix = |v: u32| (v as f32 + (255.0 - v as f32) * t) as u32;
        (mix((c >> 16) & 0xff) << 16) | (mix((c >> 8) & 0xff) << 8) | mix(c & 0xff)
    };
    // Two rings of wedges, each a touch oversized so no seam shows between neighbours.
    for (rad, t) in [(r, 0.0), (r * 0.62, 0.45)] {
        for i in 0..6 {
            let (a, b) = (corner(i, rad * 1.02), corner((i + 1) % 6, rad * 1.02));
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy);
            pb.line_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(light(hues[i], t), 255), FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    fill_circle(pm, cx, cy, r * 0.26, 0xffffff, 235);
}

/// The Skyshot mark (see icon.rs) in a square of `s` at (x, y).
pub fn draw_logo(pm: &mut PixmapMut, x: f32, y: f32, s: f32) {
    crate::icon::draw_shapes(pm, &crate::icon::logo(), x, y, s);
}
