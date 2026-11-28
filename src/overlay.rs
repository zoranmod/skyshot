//! The overlay over every monitor: the selection, marks and the glass toolbar.

use crate::capture::{self, Shot};
use crate::draw::*;
use crate::text::{self, Font};
use crate::{config, glass, output, wide};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::Once;
use tiny_skia::PixmapMut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The colours on the toolbar itself. White and the rest are in the palette.
const COLORS: [u32; 5] = [0xff3b30, 0xffcc00, 0x34c759, 0x0a84ff, 0x111111];
/// The size setting (line thickness, text height) runs from 1 to 30.
const SIZE_MAX: f32 = 30.0;
const VIDEO: u32 = 0xff6b81;
const PALETTE_COLS: i32 = 10;

/// The colours of the palette: a row of greys, then five rows of ten hues from light to dark.
fn palette_colors() -> Vec<u32> {
    fn hsl(h: f32, s: f32, l: f32) -> u32 {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match (h / 60.0) as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
        (q(r) << 16) | (q(g) << 8) | q(b)
    }
    let mut v: Vec<u32> = (0..PALETTE_COLS).map(|i| hsl(0.0, 0.0, 1.0 - i as f32 / (PALETTE_COLS - 1) as f32)).collect();
    let hues = [0.0, 24.0, 45.0, 80.0, 135.0, 170.0, 195.0, 215.0, 265.0, 320.0];
    for l in [0.78, 0.64, 0.52, 0.40, 0.28] {
        v.extend(hues.iter().map(|h| hsl(*h, 0.92, l)));
    }
    v
}

#[derive(Clone, Copy, PartialEq)]
struct R {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

impl R {
    fn norm(self) -> R {
        R { l: self.l.min(self.r), t: self.t.min(self.b), r: self.l.max(self.r), b: self.t.max(self.b) }
    }
    fn w(&self) -> i32 {
        self.r - self.l
    }
    fn h(&self) -> i32 {
        self.b - self.t
    }
    fn has(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    None,
    Arrow,
    Rect,
    Text,
    Step,
    Blur,
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Arrow,
    Rect,
    Text,
    Step,
    Blur,
    /// Captures a whole page by scrolling it.
    Scroll,
    Color(usize),
    /// The size slider.
    Slider,
    Undo,
    Copy,
    Save,
    Record,
    Gif,
    /// Opens the palette with more colours.
    Palette,
    Close,
}

impl Btn {
    fn tip(&self) -> &'static str {
        match self {
            Btn::Arrow => "Arrow",
            Btn::Rect => "Rectangle",
            Btn::Text => "Text (click, then type)",
            Btn::Step => "Numbered step (click to place 1, 2, 3...)",
            Btn::Blur => "Blur an area",
            Btn::Scroll => "Scrolling capture: the whole page (Ctrl+L)",
            Btn::Color(_) => "Colour",
            Btn::Slider => "Size (drag, or use the mouse wheel)",
            Btn::Undo => "Undo (Ctrl+Z)",
            Btn::Copy => "Copy (Ctrl+C)",
            Btn::Save => "Save (Ctrl+S)",
            Btn::Record => "Record video (Ctrl+R)",
            Btn::Gif => "Record a GIF (Ctrl+G)",
            Btn::Palette => "More colours",
            Btn::Close => "Close (Esc)",
        }
    }
}

/// The right-click menu of the overlay.
#[derive(Clone, Copy, PartialEq)]
enum Mi {
    Copy,
    Save,
    Record,
    Gif,
    Scroll,
    Full,
    Clear,
    Cancel,
}

const MENU: [(Mi, &str, &str); 8] = [
    (Mi::Copy, "Copy", "Ctrl+C"),
    (Mi::Save, "Save", "Ctrl+S"),
    (Mi::Record, "Record video", "Ctrl+R"),
    (Mi::Gif, "Record GIF", "Ctrl+G"),
    (Mi::Scroll, "Scrolling capture", "Ctrl+L"),
    (Mi::Full, "Select full screen", "Ctrl+A"),
    (Mi::Clear, "Clear selection", ""),
    (Mi::Cancel, "Cancel", "Esc"),
];

struct Bar {
    rect: R,
    items: Vec<(Btn, R)>,
    /// Where the separators are, along the bar.
    seps: Vec<i32>,
    /// The bar stands upright beside the selection.
    vertical: bool,
}

enum Drag {
    None,
    New { ax: i32, ay: i32 },
    Move { mx: i32, my: i32, orig: R },
    Resize { mask: u8, orig: R },
    Arrow,
    Blur { ax: i32, ay: i32 },
    /// The size slider is being dragged.
    Slider,
    /// A placed mark is being moved.
    Mark { idx: usize, mx: i32, my: i32 },
    /// One handle of a placed mark is being dragged (an arrow's end, a rectangle's corner).
    Handle { idx: usize, which: usize },
    /// The toolbar is being dragged; (dx, dy) is where the mouse holds it.
    Bar { dx: i32, dy: i32 },
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    None,
    Close,
    Copy,
    Save,
    Record,
    Gif,
    Scroll,
}

struct Overlay {
    hwnd: HWND,
    shot: Shot,
    memdc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
    scale: f32,
    /// Opened to record: the Record button is the main one and Enter starts recording.
    video: bool,
    sel: Option<R>,
    drag: Drag,
    marks: Vec<Mark>,
    cur: Option<Arrow>,
    cur_blur: Option<R>,
    /// The drawing tool in use; with none, dragging inside the selection moves it.
    tool: Tool,
    /// Text being typed with the text tool: where it starts, and what was typed so far.
    typing: Option<(i32, i32, String)>,
    /// The windows that were on screen, front to back: one click selects the one under the mouse.
    wins: Vec<R>,
    color: u32,
    width: f32,
    mouse: (i32, i32),
    /// Top-left corner of the right-click menu while it is open.
    menu: Option<(i32, i32)>,
    /// What the last redraw covered and showed (see `refresh`).
    prev_ext: Option<R>,
    prev_key: (Option<R>, Option<Btn>, Option<usize>),
    /// The placed mark that is selected: it shows handles, and colour and size apply to it.
    selected: Option<usize>,
    /// What a click asked for; it happens when the button is let go (see WM_LBUTTONUP).
    pending: Action,
    /// The mark as it was when a move of it began.
    drag_orig: Option<Mark>,
    /// The palette with more colours is open.
    palette: bool,
    /// The marks as they were when a move of the frame began.
    move_marks: Vec<Mark>,
    /// Where the toolbar was dragged to by hand (its top-left corner, and whether it stood
    /// upright); None is its own place.
    /// Every capture starts with None.
    bar_pos: Option<(i32, i32, bool)>,
}

thread_local! {
    static CROSS: Cell<(f32, HCURSOR)> = const { Cell::new((0.0, null_mut())) };
}

/// The selection cursor: a white cross with a dark outline, clear on any background.
fn cross_cursor(scale: f32) -> HCURSOR {
    let (s0, cur) = CROSS.with(|c| c.get());
    if !cur.is_null() && (s0 - scale).abs() < 0.001 {
        return cur;
    }
    let n = ((33.0 * scale) as i32) | 1;
    let c = n as f32 / 2.0;
    let Some(mut pix) = tiny_skia::Pixmap::new(n as u32, n as u32) else { return null_mut() };
    {
        let mut pm = pix.as_mut();
        let (gap, end) = (4.5 * scale, c - 1.5 * scale);
        let mut pb = tiny_skia::PathBuilder::new();
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            pb.move_to(c + dx * gap, c + dy * gap);
            pb.line_to(c + dx * end, c + dy * end);
        }
        if let Some(p) = pb.finish() {
            let mut st = tiny_skia::Stroke { width: 2.0 * scale + 2.0, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            pm.stroke_path(&p, &paint(0x000000, 190), &st, tiny_skia::Transform::identity(), None);
            st.width = 2.0 * scale;
            pm.stroke_path(&p, &paint(0xffffff, 255), &st, tiny_skia::Transform::identity(), None);
        }
        fill_circle(&mut pm, c, c, 1.4 * scale + 1.0, 0x000000, 190);
        fill_circle(&mut pm, c, c, 1.4 * scale, 0xffffff, 255);
    }
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = n;
        bi.bmiHeader.biHeight = -n;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut c_void = null_mut();
        let color = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        DeleteDC(dc);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(pix.data().as_ptr(), bits as *mut u8, (n * n * 4) as usize);
        let mask = CreateBitmap(n, n, 1, 1, std::ptr::null());
        let ii = ICONINFO { fIcon: 0, xHotspot: (n / 2) as u32, yHotspot: (n / 2) as u32, hbmMask: mask, hbmColor: color };
        let cur = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        CROSS.with(|c| c.set((scale, cur)));
        cur
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memdc, self.old_bmp);
            DeleteObject(self.dib);
            DeleteDC(self.memdc);
        }
    }
}

thread_local! {
    static OV: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    OV.with(|o| o.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// Checks the look without anyone at the mouse: opens the overlay, sets a selection and marks
/// and saves what would be on screen as a PNG (`skyshot --selftest file.png`).
pub fn selftest(path: &str) {
    open(false);
    let img = OV.with(|o| {
        let mut g = o.borrow_mut();
        let ov = g.as_mut()?;
        let (w, h) = (ov.shot.w.min(1400), ov.shot.h.min(900));
        let s = R { l: w / 5, t: h / 5, r: w * 4 / 5, b: h * 7 / 10 };
        ov.sel = Some(s);
        let sc = ov.scale;
        for (i, c) in COLORS.iter().enumerate() {
            let y = (s.t + 40 + i as i32 * 45) as f32;
            ov.marks.push(Mark::Arrow(Arrow {
                x1: (s.l + 60) as f32,
                y1: y,
                x2: (s.l + 360 + i as i32 * 40) as f32,
                y2: y + 30.0,
                color: *c,
                width: [3.0, 5.0, 8.0][i % 3] * sc,
            }));
        }
        ov.selected = Some(2);
        ov.marks.push(Mark::Blur { l: (s.l + 40) as f32, t: (s.b - 130) as f32, r: (s.l + 400) as f32, b: (s.b - 30) as f32 });
        if let Some(bar) = ov.layout() {
            let r = bar.items[bar.items.len() - 4].1;
            ov.mouse = ((r.l + r.r) / 2, (r.t + r.b) / 2);
        }
        if std::env::var_os("SKYSHOT_SELFTEST_PALETTE").is_some() {
            ov.palette = true;
        }
        if std::env::var_os("SKYSHOT_SELFTEST_MENU").is_some() {
            ov.open_menu(s.l + 470, s.t + 150);
            ov.mouse = (s.l + 520, s.t + 150 + ov.px(55.0));
        }
        ov.compose(ov.bounds());
        let n = ov.shot.w as usize * ov.shot.h as usize * 4;
        let frame = unsafe { std::slice::from_raw_parts(ov.bits, n) };
        let full = Shot { x: 0, y: 0, w: ov.shot.w, h: ov.shot.h, px: frame.to_vec() };
        output::crop(&full, 0, 0, w, h, &[])
    });
    if let Some(d) = img.as_ref().and_then(output::encode_png) {
        let _ = std::fs::write(path, d);
    }
}

pub fn open(video: bool) {
    if is_open() || crate::rec::active() || crate::scroll::active() {
        return;
    }
    let cfg = config::get();
    let t0 = std::time::Instant::now();
    let Some(shot) = capture::capture(cfg.capture_cursor && !video) else { return };
    let t_capture = t0.elapsed();
    unsafe {
        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotOverlay");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
            RegisterClassW(&wc);
        });


        let title = wide("Skyshot");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            shot.x,
            shot.y,
            shot.w,
            shot.h,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        let screen = GetDC(null_mut());
        let memdc = CreateCompatibleDC(screen);
        ReleaseDC(null_mut(), screen);
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = shot.w;
        bi.bmiHeader.biHeight = -shot.h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(memdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(memdc);
            DestroyWindow(hwnd);
            return;
        }
        let old_bmp = SelectObject(memdc, dib);
        // Sized for the monitor the mouse is on (the tests render at the system's scaling).
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let scale = if crate::oneshot() { GetDpiForSystem() as f32 / 96.0 } else { crate::scale_at(at.x, at.y) };

        let mut sel = None;
        if cfg.keep_selection {
            if let Some([l, t, r, b]) = cfg.last_rect {
                let rc = R { l: l - shot.x, t: t - shot.y, r: r - shot.x, b: b - shot.y };
                if rc.l >= 0 && rc.t >= 0 && rc.r <= shot.w && rc.b <= shot.h && rc.w() > 2 && rc.h() > 2 {
                    sel = Some(rc);
                }
            }
        }

        let t_window = t0.elapsed();
        let wins = windows_on_screen(hwnd, &shot);
        let t_wins = t0.elapsed();
        let ov = Overlay {
            hwnd,
            shot,
            memdc,
            dib,
            old_bmp,
            bits: bits as *mut u8,
            scale,
            video,
            sel,
            drag: Drag::None,
            marks: Vec::new(),
            cur: None,
            cur_blur: None,
            wins,
            // No tool is on at the start: the first drag inside the selection moves it.
            tool: Tool::None,
            typing: None,
            color: cfg.arrow_color,
            width: cfg.arrow_width.clamp(1.0, 20.0),
            mouse: (-1, -1),
            menu: None,
            prev_ext: None,
            prev_key: (None, None, None),
            selected: None,
            pending: Action::None,
            drag_orig: None,
            palette: false,
            move_marks: Vec::new(),
            bar_pos: None,
        };
        let mut ov = ov;
        ov.compose(ov.bounds());
        let t_compose = t0.elapsed();
        ov.prev_ext = ov.extent();
        let size = (ov.shot.w, ov.shot.h);
        OV.with(|o| *o.borrow_mut() = Some(ov));

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        // `SKYSHOT_BENCH=file` appends how long each step of opening took.
        if let Some(f) = std::env::var_os("SKYSHOT_BENCH") {
            use std::io::Write;
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
                let _ = writeln!(
                    out,
                    "{}x{}  capture {:.1}  window+buffers {:.1}  windows list {:.1}  first frame {:.1}  shown {:.1}  (ms, running total)",
                    size.0, size.1, ms(t_capture), ms(t_window), ms(t_wins), ms(t_compose), ms(t0.elapsed())
                );
            }
        }
    }
}

/// The visible top-level windows, front to back, as rectangles in overlay coordinates.
fn windows_on_screen(own: HWND, shot: &Shot) -> Vec<R> {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    struct Ctx {
        own: HWND,
        out: Vec<RECT>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp as *mut Ctx);
        if hwnd == ctx.own || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return 1;
        }
        // Only real app windows: no tool or click-through helpers, nothing without a title
        // (those are mostly invisible layers that would light up odd rectangles).
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 || GetWindowTextLengthW(hwnd) == 0 {
            return 1;
        }
        // The desktop itself is not a window anyone wants to pick.
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), 32) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        if class == "Progman" || class == "WorkerW" {
            return 1;
        }
        let mut rc: RECT = zeroed();
        // (the frame bounds leave out the invisible resize border around a window)
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut rc as *mut _ as *mut _, size_of::<RECT>() as u32) != 0 {
            GetWindowRect(hwnd, &mut rc);
        }
        if rc.right - rc.left >= 40 && rc.bottom - rc.top >= 40 {
            ctx.out.push(rc);
        }
        1
    }
    let mut ctx = Ctx { own, out: Vec::new() };
    unsafe {
        EnumWindows(Some(each), &mut ctx as *mut _ as LPARAM);
    }
    ctx.out
        .iter()
        .map(|rc| R {
            l: (rc.left - shot.x).clamp(0, shot.w),
            t: (rc.top - shot.y).clamp(0, shot.h),
            r: (rc.right - shot.x).clamp(0, shot.w),
            b: (rc.bottom - shot.y).clamp(0, shot.h),
        })
        .filter(|r| r.w() >= 40 && r.h() >= 40)
        .collect()
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        let taken = OV.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.take()));
        drop(taken);
        if crate::oneshot() {
            // The one-shot run ends once nothing is left on screen (see main's timer).
            SetTimer(crate::tray_hwnd(), 99, 200, None);
        }
        return 0;
    }
    let res = OV.with(|o| match o.try_borrow_mut() {
        Ok(mut g) => g.as_mut().filter(|ov| ov.hwnd == hwnd).map(|ov| ov.handle(msg, wp, lp)),
        Err(_) => None,
    });
    match res {
        Some((Some(r), act)) => {
            perform(hwnd, act);
            r
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn close(hwnd: HWND) {
    let state = OV.with(|o| {
        o.borrow().as_ref().map(|ov| {
            (
                ov.color,
                ov.width,
                ov.sel.map(|s| [s.l + ov.shot.x, s.t + ov.shot.y, s.r + ov.shot.x, s.b + ov.shot.y]),
            )
        })
    });
    if let Some((color, width, rect)) = state {
        config::update(|c| {
            c.arrow_color = color;
            c.arrow_width = width;
            if rect.is_some() {
                c.last_rect = rect;
            }
        });
    }
    unsafe {
        DestroyWindow(hwnd);
    }
}

fn perform(hwnd: HWND, act: Action) {
    match act {
        Action::None => return,
        Action::Close => {
            close(hwnd);
            return;
        }
        Action::Record | Action::Gif | Action::Scroll => {
            let rect = OV.with(|o| {
                o.borrow().as_ref().and_then(|ov| {
                    ov.sel.map(|s| (s.l + ov.shot.x, s.t + ov.shot.y, s.r + ov.shot.x, s.b + ov.shot.y))
                })
            });
            let Some((l, t, r, b)) = rect else { return };
            close(hwnd);
            if act == Action::Scroll {
                crate::scroll::start(l, t, r, b);
            } else {
                crate::rec::start(l, t, r, b, act == Action::Gif);
            }
            return;
        }
        _ => {}
    }
    let img = OV.with(|o| {
        o.borrow().as_ref().and_then(|ov| {
            let s = ov.sel?;
            output::crop(&ov.shot, s.l, s.t, s.r, s.b, &ov.marks)
        })
    });
    let Some(img) = img else { return };
    let notify = config::get().toasts;
    match act {
        Action::Copy => {
            close(hwnd);
            let ok = output::copy_to_clipboard(crate::tray_hwnd(), &img);
            if !ok {
                crate::notify("Skyshot", "The screenshot could not be copied.");
            } else if notify {
                crate::notify("Copied to the clipboard", "");
            }
        }
        Action::Save => {
            // Straight into the folder chosen in the panel, under the next free number.
            let dir = output::pictures_dir();
            let path = dir.join(output::numbered(&dir, "Screenshot", "png"));
            close(hwnd);
            let ok = output::encode_png(&img).map(|d| std::fs::write(&path, d).is_ok()).unwrap_or(false);
            if !ok {
                crate::notify("Skyshot", "The screenshot could not be saved.");
            } else if notify {
                crate::notify("Screenshot saved", &path.to_string_lossy());
            }
        }
        _ => {}
    }
}

impl Overlay {
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> (Option<LRESULT>, Action) {
        unsafe {
            match msg {
                WM_ERASEBKGND => (Some(1), Action::None),
                WM_PAINT => {
                    self.update_frame();
                    let mut ps: PAINTSTRUCT = zeroed();
                    let hdc = BeginPaint(self.hwnd, &mut ps);
                    let r = ps.rcPaint;
                    BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, self.memdc, r.left, r.top, SRCCOPY);
                    EndPaint(self.hwnd, &ps);
                    (Some(0), Action::None)
                }
                WM_SETCURSOR => {
                    let id = self.cursor();
                    let mut cur = if id == IDC_CROSS { cross_cursor(self.scale) } else { null_mut() };
                    if cur.is_null() {
                        cur = LoadCursorW(null_mut(), id);
                    }
                    SetCursor(cur);
                    (Some(1), Action::None)
                }
                WM_LBUTTONDOWN => {
                    let (x, y) = xy(lp);
                    self.mouse = (x, y);
                    SetCapture(self.hwnd);
                    // What the click asks for happens when the button is let go. Closing on the
                    // press let the release fall through to whatever lay underneath: over the
                    // tray icon that opened the overlay again.
                    self.pending = self.down(x, y);
                    self.refresh();
                    (Some(0), Action::None)
                }
                WM_MOUSEMOVE => {
                    let (x, y) = xy(lp);
                    self.mouse = (x, y);
                    self.moved(x, y);
                    // With no button down, nothing changes until the mouse reaches something new.
                    if !matches!(self.drag, Drag::None) || self.palette || self.hover_key() != self.prev_key {
                        self.refresh();
                    }
                    (Some(0), Action::None)
                }
                WM_LBUTTONUP => {
                    let (x, y) = xy(lp);
                    self.mouse = (x, y);
                    self.moved(x, y);
                    let picked = matches!(self.drag, Drag::New { .. });
                    self.up();
                    ReleaseCapture();
                    self.refresh();
                    // Opened to record: the recording starts as soon as the area is chosen.
                    let mut a = std::mem::replace(&mut self.pending, Action::None);
                    if a == Action::None && self.video && picked && self.sel.is_some() {
                        a = Action::Record;
                    }
                    (Some(0), a)
                }
                WM_RBUTTONUP => {
                    let (x, y) = xy(lp);
                    self.mouse = (x, y);
                    if matches!(self.drag, Drag::None) {
                        // On a window that is only lit up, the right click takes it first, so
                        // Copy, Save and the rest apply to it.
                        if let Some(win) = self.hover_win() {
                            self.sel = Some(win);
                        }
                        self.open_menu(x, y);
                    }
                    self.refresh();
                    (Some(0), Action::None)
                }
                WM_MOUSEWHEEL => {
                    let d = ((wp >> 16) & 0xffff) as i16;
                    self.set_size(self.width + if d > 0 { 1.0 } else { -1.0 });
                    self.refresh();
                    (Some(0), Action::None)
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                    let k = wp as u16;
                    // While text is being typed: Esc drops it, Enter keeps it, and a shortcut
                    // keeps it first and then does its own thing.
                    if self.typing.is_some() {
                        if k == VK_ESCAPE {
                            self.typing = None;
                            self.refresh();
                            return (Some(0), Action::None);
                        }
                        if k == VK_RETURN {
                            self.commit_text();
                            self.refresh();
                            return (Some(0), Action::None);
                        }
                        if !ctrl {
                            return (Some(0), Action::None);
                        }
                        self.commit_text();
                        self.refresh();
                    }
                    if matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
                        // One pixel at a time, ten with Shift.
                        let n = if GetKeyState(VK_SHIFT as i32) < 0 { 10 } else { 1 };
                        let (dx, dy) = match k {
                            VK_LEFT => (-n, 0),
                            VK_RIGHT => (n, 0),
                            VK_UP => (0, -n),
                            _ => (0, n),
                        };
                        match self.selected.and_then(|i| self.marks.get_mut(i)) {
                            Some(m) => m.translate(dx as f32, dy as f32),
                            None => self.nudge(dx, dy),
                        }
                        self.refresh();
                        return (Some(0), Action::None);
                    }
                    let a = if k == VK_ESCAPE && self.palette {
                        self.palette = false;
                        self.refresh();
                        Action::None
                    } else if k == VK_ESCAPE {
                        if self.menu.take().is_some() {
                            self.refresh();
                            Action::None
                        } else {
                            Action::Close
                        }
                    } else if ctrl && k == b'A' as u16 {
                        self.menu_pick(Mi::Full);
                        self.refresh();
                        Action::None
                    } else if k == VK_RETURN {
                        if self.video {
                            Action::Record
                        } else {
                            Action::Copy
                        }
                    } else if ctrl && k == b'C' as u16 {
                        Action::Copy
                    } else if ctrl && k == b'S' as u16 {
                        Action::Save
                    } else if ctrl && k == b'R' as u16 {
                        Action::Record
                    } else if ctrl && k == b'L' as u16 {
                        Action::Scroll
                    } else if ctrl && k == b'G' as u16 {
                        Action::Gif
                    } else if k == VK_DELETE && self.selected.is_some() {
                        if let Some(i) = self.selected.take() {
                            if i < self.marks.len() {
                                self.marks.remove(i);
                                self.renumber();
                            }
                        }
                        self.refresh();
                        Action::None
                    } else if ctrl && k == b'Z' as u16 {
                        self.marks.pop();
                        self.selected = None;
                        self.refresh();
                        Action::None
                    } else {
                        Action::None
                    };
                    (Some(0), a)
                }
                WM_CHAR => {
                    if let Some((_, _, s)) = self.typing.as_mut() {
                        let c = wp as u32;
                        if c == 8 {
                            s.pop();
                        } else if c >= 32 && s.chars().count() < 200 {
                            if let Some(ch) = char::from_u32(c) {
                                s.push(ch);
                            }
                        }
                        self.refresh();
                    }
                    (Some(0), Action::None)
                }
                _ => (None, Action::None),
            }
        }
    }

    fn bounds(&self) -> R {
        R { l: 0, t: 0, r: self.shot.w, b: self.shot.h }
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// Which edges of the selection are under the mouse: 1 left, 2 right, 4 top, 8 bottom.
    fn edge_hit(&self, s: R, x: i32, y: i32) -> u8 {
        let out = self.px(7.0);
        let inn = self.px(3.0);
        if x < s.l - out || x > s.r + out || y < s.t - out || y > s.b + out {
            return 0;
        }
        let mut m = 0;
        if x <= s.l + inn {
            m |= 1;
        } else if x >= s.r - inn {
            m |= 2;
        }
        if y <= s.t + inn {
            m |= 4;
        } else if y >= s.b - inn {
            m |= 8;
        }
        m
    }

    fn bar_hit(&self, x: i32, y: i32) -> (Option<Btn>, bool) {
        if let Some(bar) = self.layout() {
            for (b, r) in &bar.items {
                if r.has(x, y) {
                    return (Some(*b), true);
                }
            }
            if bar.rect.has(x, y) {
                return (None, true);
            }
        }
        (None, false)
    }

    /// A hairline with its own gap sits above these items.
    fn menu_sep(m: Mi) -> bool {
        matches!(m, Mi::Full | Mi::Cancel)
    }

    fn menu_size(&self) -> (i32, i32) {
        let seps = MENU.iter().filter(|(m, _, _)| Self::menu_sep(*m)).count() as i32;
        (self.px(214.0), self.px(30.0) * MENU.len() as i32 + seps * self.px(9.0) + 2 * self.px(4.0))
    }

    fn open_menu(&mut self, x: i32, y: i32) {
        let (w, h) = self.menu_size();
        let m = self.monitor_of(R { l: x, t: y, r: x + 1, b: y + 1 });
        let e = self.px(6.0);
        self.menu = Some((x.min(m.r - w - e).max(m.l + e), y.min(m.b - h - e).max(m.t + e)));
    }

    fn menu_layout(&self) -> Option<(R, Vec<(Mi, R)>)> {
        let (mx, my) = self.menu?;
        let (w, h) = self.menu_size();
        let (rh, pad, gap) = (self.px(30.0), self.px(4.0), self.px(9.0));
        let mut y = my + pad;
        let mut items = Vec::new();
        for (m, _, _) in MENU.iter() {
            if Self::menu_sep(*m) {
                y += gap;
            }
            items.push((*m, R { l: mx + pad, t: y, r: mx + w - pad, b: y + rh }));
            y += rh;
        }
        Some((R { l: mx, t: my, r: mx + w, b: my + h }, items))
    }

    /// How high typed text is at the current size setting.
    fn text_px(&self) -> f32 {
        text_px(self.width, self.scale)
    }

    /// Sets the size (1 to 30) for what is drawn next and for the selected mark.
    fn set_size(&mut self, v: f32) {
        self.width = v.clamp(1.0, SIZE_MAX);
        if let Some(m) = self.selected.and_then(|i| self.marks.get_mut(i)) {
            m.set_size(self.width, self.scale);
        }
    }

    fn set_color(&mut self, c: u32) {
        self.color = c;
        if let Some(m) = self.selected.and_then(|i| self.marks.get_mut(i)) {
            m.set_color(c);
        }
    }

    /// The topmost placed mark under a point.
    fn mark_at(&self, x: i32, y: i32) -> Option<usize> {
        let tol = 7.0 * self.scale;
        (0..self.marks.len()).rev().find(|i| self.marks[*i].hit(x as f32, y as f32, tol))
    }

    /// The handle of the selected mark under a point.
    fn handle_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let idx = self.selected?;
        let tol = 9.0 * self.scale;
        self.marks.get(idx)?.handles().iter().position(|(hx, hy)| (hx - x as f32).abs() <= tol && (hy - y as f32).abs() <= tol).map(|w| (idx, w))
    }

    /// Numbers the steps 1, 2, 3 in the order they were placed (after one was removed).
    fn renumber(&mut self) {
        let mut next = 1;
        for m in &mut self.marks {
            if let Mark::Step { n, .. } = m {
                *n = next;
                next += 1;
            }
        }
    }

    /// Turns the text being typed into a mark on the picture.
    fn commit_text(&mut self) {
        if let Some((x, y, s)) = self.typing.take() {
            if !s.trim().is_empty() {
                self.marks.push(Mark::Text { x: x as f32, y: y as f32, text: s, color: self.color, px: self.text_px() });
                self.selected = Some(self.marks.len() - 1);
            }
        }
    }

    /// The palette: its panel and every swatch, above the toolbar (or under it at the top of
    /// the screen).
    fn palette_layout(&self) -> Option<(R, Vec<(u32, R)>)> {
        if !self.palette {
            return None;
        }
        let bar = self.layout()?;
        let anchor = bar.items.iter().find(|(b, _)| *b == Btn::Palette)?.1;
        let (cell, pad) = (self.px(24.0), self.px(8.0));
        let colors = palette_colors();
        let rows = (colors.len() as i32 + PALETTE_COLS - 1) / PALETTE_COLS;
        let (w, h) = (PALETTE_COLS * cell + 2 * pad, rows * cell + 2 * pad);
        let m = self.monitor_of(bar.rect);
        let e = self.px(8.0);
        let (x, y) = if bar.vertical {
            let mut x = bar.rect.r + self.px(10.0);
            if x + w > m.r - e {
                x = bar.rect.l - self.px(10.0) - w;
            }
            (x, ((anchor.t + anchor.b) / 2 - h / 2).min(m.b - h - e).max(m.t + e))
        } else {
            let x = ((anchor.l + anchor.r) / 2 - w / 2).min(m.r - w - e).max(m.l + e);
            let mut y = bar.rect.t - self.px(10.0) - h;
            if y < m.t + e {
                y = bar.rect.b + self.px(10.0);
            }
            (x, y)
        };
        let swatches = colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (cx, cy) = (x + pad + (i as i32 % PALETTE_COLS) * cell, y + pad + (i as i32 / PALETTE_COLS) * cell);
                (c, R { l: cx, t: cy, r: cx + cell, b: cy + cell })
            })
            .collect();
        Some((R { l: x, t: y, r: x + w, b: y + h }, swatches))
    }

    fn win_at(&self, x: i32, y: i32) -> Option<R> {
        self.wins.iter().copied().find(|r| r.has(x, y))
    }

    fn menu_enabled(&self, m: Mi) -> bool {
        matches!(m, Mi::Full | Mi::Cancel) || self.sel.is_some()
    }

    fn menu_pick(&mut self, m: Mi) -> Action {
        match m {
            Mi::Copy => return Action::Copy,
            Mi::Save => return Action::Save,
            Mi::Record => return Action::Record,
            Mi::Gif => return Action::Gif,
            Mi::Scroll => return Action::Scroll,
            Mi::Cancel => return Action::Close,
            Mi::Full => {
                let (x, y) = self.mouse;
                self.sel = Some(self.monitor_of(R { l: x, t: y, r: x + 1, b: y + 1 }));
            }
            Mi::Clear => {
                self.sel = None;
                self.marks.clear();
                self.selected = None;
            }
        }
        Action::None
    }

    fn cursor(&self) -> *const u16 {
        let (x, y) = self.mouse;
        if let Some((_, items)) = self.menu_layout() {
            let on = items.iter().any(|(m, r)| r.has(x, y) && self.menu_enabled(*m));
            return if on { IDC_HAND } else { IDC_ARROW };
        }
        match self.drag {
            Drag::Move { .. } => return IDC_SIZEALL,
            Drag::Resize { mask, .. } => return Self::size_cursor(mask),
            Drag::New { .. } | Drag::Arrow | Drag::Blur { .. } | Drag::Handle { .. } => return IDC_CROSS,
            Drag::Mark { .. } | Drag::Bar { .. } => return IDC_SIZEALL,
            Drag::Slider => return IDC_HAND,
            Drag::None => {}
        }
        if let Some((r, swatches)) = self.palette_layout() {
            if r.has(x, y) {
                return if swatches.iter().any(|(_, s)| s.has(x, y)) { IDC_HAND } else { IDC_ARROW };
            }
        }
        let (btn, on_bar) = self.bar_hit(x, y);
        if btn.is_some() {
            return IDC_HAND;
        }
        if on_bar {
            return IDC_SIZEALL;
        }
        if let Some(s) = self.sel {
            if self.label_rect(s).0.has(x, y) {
                return IDC_SIZEALL;
            }
            let m = self.edge_hit(s, x, y);
            if m != 0 {
                return Self::size_cursor(m);
            }
            if s.has(x, y) {
                return match self.tool {
                    Tool::None => IDC_SIZEALL,
                    Tool::Text => IDC_IBEAM,
                    Tool::Step => IDC_HAND,
                    _ => IDC_CROSS,
                };
            }
            if !self.marks.is_empty() {
                return IDC_ARROW;
            }
        }
        IDC_CROSS
    }

    fn size_cursor(mask: u8) -> *const u16 {
        match mask {
            5 | 10 => IDC_SIZENWSE,
            6 | 9 => IDC_SIZENESW,
            1 | 2 => IDC_SIZEWE,
            _ => IDC_SIZENS,
        }
    }

    fn down(&mut self, x: i32, y: i32) -> Action {
        self.commit_text();
        if let Some((_, items)) = self.menu_layout() {
            // A click picks an item or, anywhere else, just closes the menu.
            let hit = items.into_iter().find(|(_, r)| r.has(x, y)).map(|(m, _)| m);
            self.menu = None;
            return match hit {
                Some(m) if self.menu_enabled(m) => self.menu_pick(m),
                _ => Action::None,
            };
        }
        if let Some((_, swatches)) = self.palette_layout() {
            // A swatch sets the colour; a click anywhere else just closes the palette.
            let hit = swatches.into_iter().find(|(_, r)| r.has(x, y)).map(|(c, _)| c);
            self.palette = false;
            if let Some(c) = hit {
                let had = self.selected.is_some();
                self.set_color(c);
                if !had && matches!(self.tool, Tool::None | Tool::Blur) {
                    self.tool = Tool::Arrow;
                }
                return Action::None;
            }
            if self.bar_hit(x, y).0 == Some(Btn::Palette) {
                return Action::None;
            }
        }
        let (btn, on_bar) = self.bar_hit(x, y);
        if let Some(b) = btn {
            return self.click(b);
        }
        if on_bar {
            if let Some(bar) = self.layout() {
                self.drag = Drag::Bar { dx: x - bar.rect.l, dy: y - bar.rect.t };
            }
            return Action::None;
        }
        if let Some(s) = self.sel {
            if self.label_rect(s).0.has(x, y) {
                self.move_marks = self.marks.clone();
                self.drag = Drag::Move { mx: x, my: y, orig: s };
                return Action::None;
            }
            let m = self.edge_hit(s, x, y);
            if m != 0 {
                self.drag = Drag::Resize { mask: m, orig: s };
                return Action::None;
            }
            // A handle of the selected mark comes first: it turns or resizes that mark.
            if let Some((idx, which)) = self.handle_at(x, y) {
                self.drag = Drag::Handle { idx, which };
                return Action::None;
            }
            // A click on a placed mark selects it and a drag moves it, whichever tool is on, so
            // an earlier arrow can be put right after a later one was drawn. (A blurred area is
            // large: it only catches the click with no tool or the blur tool, or nothing could
            // be drawn over it.)
            if s.has(x, y) {
                if let Some(idx) = self.mark_at(x, y) {
                    let is_blur = matches!(self.marks[idx], Mark::Blur { .. });
                    if !is_blur || matches!(self.tool, Tool::None | Tool::Blur) {
                        // With the text tool, a click on text opens it for typing again.
                        if self.tool == Tool::Text {
                            if let Mark::Text { x: tx, y: ty, text, color, px } = self.marks[idx].clone() {
                                self.marks.remove(idx);
                                self.selected = None;
                                self.color = color;
                                self.width = ((px / self.scale - 10.0) / 2.4).clamp(1.0, SIZE_MAX);
                                self.typing = Some((tx as i32, ty as i32, text));
                                return Action::None;
                            }
                        }
                        self.selected = Some(idx);
                        self.drag_orig = Some(self.marks[idx].clone());
                        self.drag = Drag::Mark { idx, mx: x, my: y };
                        return Action::None;
                    }
                }
            }
            self.selected = None;
            if s.has(x, y) {
                if self.tool == Tool::Step {
                    // One click places the next number.
                    let n = self.marks.iter().filter(|m| matches!(m, Mark::Step { .. })).count() as u32 + 1;
                    self.marks.push(Mark::Step { x: x as f32, y: y as f32, n, color: self.color, r: step_r(self.width, self.scale) });
                    self.selected = Some(self.marks.len() - 1);
                } else if self.tool == Tool::Text {
                    // (the click marks the middle of the first line's left end)
                    let th = text::measure_px("Ag", self.text_px()).1;
                    self.typing = Some((x, y - th / 2, String::new()));
                } else if matches!(self.tool, Tool::Blur | Tool::Rect) {
                    self.cur_blur = Some(R { l: x, t: y, r: x, b: y });
                    self.drag = Drag::Blur { ax: x, ay: y };
                } else if self.tool == Tool::Arrow {
                    let (fx, fy) = (x as f32, y as f32);
                    self.cur = Some(Arrow {
                        x1: fx,
                        y1: fy,
                        x2: fx,
                        y2: fy,
                        color: self.color,
                        width: self.width * self.scale,
                    });
                    self.drag = Drag::Arrow;
                } else {
                    // (what is drawn on the picture travels with the frame)
                    self.move_marks = self.marks.clone();
                    self.drag = Drag::Move { mx: x, my: y, orig: s };
                }
                return Action::None;
            }
            if !self.marks.is_empty() {
                return Action::None;
            }
        }
        self.sel = Some(R { l: x, t: y, r: x, b: y });
        self.drag = Drag::New { ax: x, ay: y };
        Action::None
    }

    fn moved(&mut self, x: i32, y: i32) {
        let bd = self.bounds();
        let cx = x.clamp(bd.l, bd.r);
        let cy = y.clamp(bd.t, bd.b);
        match self.drag {
            Drag::None => {}
            Drag::New { ax, ay } => {
                self.sel = Some(R { l: ax, t: ay, r: cx, b: cy }.norm());
            }
            Drag::Move { mx, my, orig } => {
                let dx = (x - mx).clamp(bd.l - orig.l, bd.r - orig.r);
                let dy = (y - my).clamp(bd.t - orig.t, bd.b - orig.b);
                self.sel = Some(R { l: orig.l + dx, t: orig.t + dy, r: orig.r + dx, b: orig.b + dy });
                let mut marks = self.move_marks.clone();
                for m in &mut marks {
                    m.translate(dx as f32, dy as f32);
                }
                self.marks = marks;
            }
            Drag::Resize { mask, orig } => {
                let mut s = orig;
                if mask & 1 != 0 {
                    s.l = cx;
                }
                if mask & 2 != 0 {
                    s.r = cx;
                }
                if mask & 4 != 0 {
                    s.t = cy;
                }
                if mask & 8 != 0 {
                    s.b = cy;
                }
                self.sel = Some(s.norm());
            }
            Drag::Blur { ax, ay } => {
                if let Some(s) = self.sel {
                    self.cur_blur = Some(R { l: ax, t: ay, r: x.clamp(s.l, s.r), b: y.clamp(s.t, s.b) }.norm());
                }
            }
            Drag::Arrow => {
                if let (Some(a), Some(s)) = (self.cur.as_mut(), self.sel) {
                    a.x2 = x.clamp(s.l, s.r) as f32;
                    a.y2 = y.clamp(s.t, s.b) as f32;
                }
            }
            Drag::Bar { dx, dy } => {
                let vertical = self.layout().map(|b| b.vertical).unwrap_or(false);
                self.bar_pos = Some((x - dx, y - dy, vertical));
            }
            Drag::Slider => {
                if let Some(r) = self.layout().and_then(|b| b.items.into_iter().find(|(b, _)| *b == Btn::Slider).map(|(_, r)| r)) {
                    let pad = self.px(10.0);
                    // (lying down it grows to the right, standing up it grows downwards)
                    let f = if r.h() > r.w() {
                        (y - r.t - pad) as f32 / (r.h() - 2 * pad).max(1) as f32
                    } else {
                        (x - r.l - pad) as f32 / (r.w() - 2 * pad).max(1) as f32
                    };
                    self.set_size((1.0 + f.clamp(0.0, 1.0) * (SIZE_MAX - 1.0)).round());
                }
            }
            Drag::Mark { idx, mx, my } => {
                // The mark follows the mouse but stays inside the selection.
                if let (Some(orig), Some(s)) = (self.drag_orig.clone(), self.sel) {
                    let (l, t, r, b) = orig.bbox();
                    let dx = ((x - mx) as f32).clamp((s.l as f32 - l).min(0.0), (s.r as f32 - r).max(0.0));
                    let dy = ((y - my) as f32).clamp((s.t as f32 - t).min(0.0), (s.b as f32 - b).max(0.0));
                    let mut m = orig;
                    m.translate(dx, dy);
                    if let Some(slot) = self.marks.get_mut(idx) {
                        *slot = m;
                    }
                }
            }
            Drag::Handle { idx, which } => {
                if let (Some(m), Some(s)) = (self.marks.get_mut(idx), self.sel) {
                    m.set_handle(which, x.clamp(s.l, s.r) as f32, y.clamp(s.t, s.b) as f32);
                }
            }
        }
    }

    fn up(&mut self) {
        match self.drag {
            Drag::New { .. } | Drag::Resize { .. } => {
                if let Some(s) = self.sel {
                    if s.w() < 3 || s.h() < 3 {
                        // A plain click: take the window under the mouse, if there is one.
                        let clicked = matches!(self.drag, Drag::New { .. });
                        self.sel = if clicked { self.win_at(self.mouse.0, self.mouse.1) } else { None };
                        self.marks.clear();
                        self.selected = None;
                    }
                }
            }
            Drag::Blur { .. } => {
                if let Some(b) = self.cur_blur.take() {
                    if b.w() >= 4 && b.h() >= 4 {
                        let (l, t, r, b) = (b.l as f32, b.t as f32, b.r as f32, b.b as f32);
                        self.selected = Some(self.marks.len());
                        self.marks.push(if self.tool == Tool::Rect {
                            Mark::Rect { l, t, r, b, color: self.color, width: self.width * self.scale }
                        } else {
                            Mark::Blur { l, t, r, b }
                        });
                    }
                }
            }
            Drag::Arrow => {
                if let Some(a) = self.cur.take() {
                    let (dx, dy) = (a.x2 - a.x1, a.y2 - a.y1);
                    if dx * dx + dy * dy >= 36.0 {
                        self.marks.push(Mark::Arrow(a));
                        self.selected = Some(self.marks.len() - 1);
                    }
                }
            }
            _ => {}
        }
        self.cur = None;
        self.cur_blur = None;
        self.drag_orig = None;
        self.drag = Drag::None;
    }

    fn click(&mut self, b: Btn) -> Action {
        match b {
            // A second click on the tool in use switches it off again.
            Btn::Arrow => self.tool = if self.tool == Tool::Arrow { Tool::None } else { Tool::Arrow },
            Btn::Rect => self.tool = if self.tool == Tool::Rect { Tool::None } else { Tool::Rect },
            Btn::Text => self.tool = if self.tool == Tool::Text { Tool::None } else { Tool::Text },
            Btn::Step => self.tool = if self.tool == Tool::Step { Tool::None } else { Tool::Step },
            Btn::Blur => self.tool = if self.tool == Tool::Blur { Tool::None } else { Tool::Blur },
            Btn::Scroll => return Action::Scroll,
            // A colour or thickness is for drawing: with no drawing tool on, the arrow comes on.
            // With a mark selected, the colour and the size change that mark. Otherwise they are
            // for what is drawn next, and with no drawing tool on the arrow comes on.
            Btn::Color(i) => {
                let had = self.selected.is_some();
                self.set_color(COLORS[i]);
                if !had && matches!(self.tool, Tool::None | Tool::Blur) {
                    self.tool = Tool::Arrow;
                }
            }
            Btn::Slider => {
                self.drag = Drag::Slider;
                let (x, y) = self.mouse;
                self.moved(x, y);
            }
            Btn::Undo => {
                self.marks.pop();
                self.selected = None;
            }
            Btn::Copy => return Action::Copy,
            Btn::Save => return Action::Save,
            Btn::Record => return Action::Record,
            Btn::Gif => return Action::Gif,
            Btn::Palette => self.palette = !self.palette,
            Btn::Close => return Action::Close,
        }
        Action::None
    }

    /// The monitor the selection is on, in overlay coordinates.
    fn monitor_of(&self, s: R) -> R {
        unsafe {
            let rc = RECT {
                left: s.l + self.shot.x,
                top: s.t + self.shot.y,
                right: s.r + self.shot.x,
                bottom: s.b + self.shot.y,
            };
            let hm = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hm, &mut mi) == 0 {
                return self.bounds();
            }
            R {
                l: mi.rcMonitor.left - self.shot.x,
                t: mi.rcMonitor.top - self.shot.y,
                r: mi.rcMonitor.right - self.shot.x,
                b: mi.rcMonitor.bottom - self.shot.y,
            }
        }
    }

    /// The toolbar and where it goes.
    ///
    /// It lies under the selection, or above it when there is no room below. When the selection
    /// leaves no room above or below, the bar stands upright beside it instead: on the right, or
    /// on the left when the selection reaches the right edge of the screen. Only when no side
    /// has room does it lie inside the selection, at the bottom. Dragged by hand, it stays where
    /// it was put, in the direction it had.
    fn layout(&self) -> Option<Bar> {
        let sel = self.sel?;
        if matches!(self.drag, Drag::New { .. } | Drag::Move { .. } | Drag::Resize { .. }) {
            return None;
        }
        let bs = self.px(31.0);
        let cw = self.px(24.0);
        let pad = self.px(5.0);
        let sep = self.px(9.0);
        let gap = self.px(10.0);
        let groups: [&[Btn]; 6] = [
            &[Btn::Arrow, Btn::Rect, Btn::Text, Btn::Step, Btn::Blur],
            &[Btn::Color(0), Btn::Color(1), Btn::Color(2), Btn::Color(3), Btn::Color(4), Btn::Palette],
            &[Btn::Slider],
            &[Btn::Undo],
            &[Btn::Copy, Btn::Save, Btn::Scroll, Btn::Record, Btn::Gif],
            &[Btn::Close],
        ];
        // Along the bar: every button's offset and length, and the offsets of the separators.
        let mut rel: Vec<(Btn, i32, i32)> = Vec::new();
        let mut seps_rel = Vec::new();
        // (room at the near end for the grip the bar is dragged by)
        let mut x = pad + self.px(13.0);
        for (gi, g) in groups.iter().enumerate() {
            if gi > 0 {
                seps_rel.push(x + sep / 2);
                x += sep;
            }
            for b in g.iter() {
                let w = match b {
                    Btn::Color(_) | Btn::Palette => cw,
                    Btn::Slider => self.px(116.0),
                    _ => bs,
                };
                rel.push((*b, x, w));
                x += w;
            }
        }
        let long = x + pad;
        let thick = bs + 2 * pad;

        let m = self.monitor_of(sel);
        let edge = self.px(8.0);
        let (bx, by, vertical) = match self.bar_pos {
            Some((x, y, vertical)) => {
                let b = self.bounds();
                let (w, h) = if vertical { (thick, long) } else { (long, thick) };
                (x.min(b.r - w).max(b.l), y.min(b.b - h).max(b.t), vertical)
            }
            None => {
                // Centred on the selection, lying down or standing up, and kept on the screen.
                let hx = ((sel.l + sel.r) / 2 - long / 2).min(m.r - long - edge).max(m.l + edge);
                let vy = ((sel.t + sel.b) / 2 - long / 2).min(m.b - long - edge).max(m.t + edge);
                let fits_upright = long + 2 * edge <= m.b - m.t;
                if sel.b + gap + thick <= m.b - edge {
                    (hx, sel.b + gap, false)
                } else if sel.t - gap - thick >= m.t + edge {
                    (hx, sel.t - gap - thick, false)
                } else if fits_upright && sel.r + gap + thick <= m.r - edge {
                    (sel.r + gap, vy, true)
                } else if fits_upright && sel.l - gap - thick >= m.l + edge {
                    (sel.l - gap - thick, vy, true)
                } else {
                    (hx, sel.b - gap - thick, false)
                }
            }
        };
        let (bw, bh) = if vertical { (thick, long) } else { (long, thick) };
        Some(Bar {
            rect: R { l: bx, t: by, r: bx + bw, b: by + bh },
            items: rel
                .into_iter()
                .map(|(b, at, len)| {
                    let r = if vertical {
                        R { l: bx + pad, t: by + at, r: bx + pad + bs, b: by + at + len }
                    } else {
                        R { l: bx + at, t: by + pad, r: bx + at + len, b: by + pad + bs }
                    };
                    (b, r)
                })
                .collect(),
            seps: seps_rel.into_iter().map(|v| if vertical { by + v } else { bx + v }).collect(),
            vertical,
        })
    }

    /// The label with the selection's size (and the move sign), and where it sits: above the
    /// top-left corner, or just inside it at the top of the screen.
    fn label_rect(&self, s: R) -> (R, String) {
        let txt = format!("{} × {}", s.w(), s.h());
        let (tw, th) = text::measure(&txt, Font::Small, self.scale);
        let (pw, ph) = (tw + self.px(36.0), th + 2 * self.px(5.0));
        let mut y = s.t - ph - self.px(9.0);
        if y < self.monitor_of(s).t + self.px(4.0) {
            y = s.t + self.px(9.0);
        }
        let x = s.l.max(0);
        (R { l: x, t: y, r: x + pw, b: y + ph }, txt)
    }

    /// Moves the frame by (dx, dy), with everything drawn on it, as far as the screen allows.
    fn nudge(&mut self, dx: i32, dy: i32) {
        let Some(s) = self.sel else { return };
        let b = self.bounds();
        let dx = dx.clamp(b.l - s.l, b.r - s.r);
        let dy = dy.clamp(b.t - s.t, b.b - s.b);
        self.sel = Some(R { l: s.l + dx, t: s.t + dy, r: s.r + dx, b: s.b + dy });
        for m in &mut self.marks {
            m.translate(dx as f32, dy as f32);
        }
    }

    /// A small glass pill with text; returns where the text goes.
    fn pill(&self, pm: &mut PixmapMut, txt: &str, x: i32, y: i32) -> (i32, i32) {
        let (w, h) = (self.shot.w as usize, self.shot.h as usize);
        let (tw, th) = text::measure(txt, Font::Small, self.scale);
        let (px_, py_) = (self.px(9.0), self.px(5.0));
        let (pw, ph) = (tw + 2 * px_, th + 2 * py_);
        let bd = glass::backdrop(pm.as_ref().data(), w, h, x, y, pw, ph);
        glass::panel(pm, bd.as_ref(), x as f32, y as f32, pw as f32, ph as f32, 7.0 * self.scale, self.scale * 0.5, 160);
        (x + px_, y + py_)
    }

    fn pill_size(&self, txt: &str) -> (i32, i32) {
        let (tw, th) = text::measure(txt, Font::Small, self.scale);
        (tw + 2 * self.px(9.0), th + 2 * self.px(5.0))
    }

    /// Before anything is selected, the window under the mouse lights up: a click takes it.
    fn hover_win(&self) -> Option<R> {
        if self.sel.is_none() && matches!(self.drag, Drag::None) && self.menu.is_none() {
            self.win_at(self.mouse.0, self.mouse.1)
        } else {
            None
        }
    }

    /// What decides the look while the mouse only moves: the lit window and the hovered items.
    fn hover_key(&self) -> (Option<R>, Option<Btn>, Option<usize>) {
        let (x, y) = self.mouse;
        let item = self.menu_layout().and_then(|(_, items)| items.iter().position(|(_, r)| r.has(x, y)));
        (self.hover_win(), if self.menu.is_none() { self.bar_hit(x, y).0 } else { None }, item)
    }

    /// The part of the screen that everything drawn over the dimmed picture fits in.
    fn extent(&self) -> Option<R> {
        let mut e: Option<R> = None;
        let mut add = |r: R, m: i32| {
            let r = R { l: r.l - m, t: r.t - m, r: r.r + m, b: r.b + m };
            e = Some(match e {
                Some(x) => R { l: x.l.min(r.l), t: x.t.min(r.t), r: x.r.max(r.r), b: x.b.max(r.b) },
                None => r,
            });
        };
        if let Some(s) = self.sel {
            add(s, self.px(130.0)); // handles, and the size label beside it
        } else if let Some(hv) = self.hover_win() {
            add(hv, self.px(6.0));
        }
        if let Some(bar) = self.layout() {
            // its shadow and its tooltip: under a lying bar, beside a standing one (and wide)
            add(bar.rect, self.px(if bar.vertical { 380.0 } else { 110.0 }));
        }
        if let Some((r, _)) = self.menu_layout() {
            add(r, self.px(50.0));
        }
        if let Some((r, _)) = self.palette_layout() {
            add(r, self.px(50.0));
        }
        e
    }

    /// Redraws only the part that changed (what was drawn before, and what is drawn now), so
    /// dragging stays smooth on large screens.
    ///
    /// This only marks the part as needing paint. The drawing itself happens in WM_PAINT, which
    /// Windows sends once the mouse messages are dealt with: a fast mouse sends many moves
    /// between two frames, and drawing for each of them made resizing stutter.
    fn refresh(&mut self) {
        self.prev_key = self.hover_key();
        if let Some(dirty) = self.dirty() {
            unsafe {
                let rc = RECT { left: dirty.l, top: dirty.t, right: dirty.r, bottom: dirty.b };
                InvalidateRect(self.hwnd, &rc, 0);
            }
        }
    }

    /// What was drawn at the last paint together with what is to be drawn now.
    fn dirty(&self) -> Option<R> {
        let b = self.bounds();
        let d = match (self.prev_ext, self.extent()) {
            (Some(a), Some(c)) => R { l: a.l.min(c.l), t: a.t.min(c.t), r: a.r.max(c.r), b: a.b.max(c.b) },
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => return None,
        };
        let d = R { l: d.l.max(b.l), t: d.t.max(b.t), r: d.r.min(b.r), b: d.b.min(b.b) };
        (d.w() > 0 && d.h() > 0).then_some(d)
    }

    /// Brings the frame up to date before it is copied to the screen.
    fn update_frame(&mut self) {
        if let Some(dirty) = self.dirty() {
            self.compose(dirty);
        }
        self.prev_ext = self.extent();
    }

    /// Draws the frame; only pixels inside `clip` are restored from the dimmed picture first.
    fn compose(&self, clip: R) {
        let (w, h) = (self.shot.w as usize, self.shot.h as usize);
        unsafe {
            GdiFlush();
        }
        let frame = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h * 4) };
        let (cl, cr) = (clip.l.clamp(0, w as i32) as usize, clip.r.clamp(0, w as i32) as usize);
        let (ct, cb) = (clip.t.clamp(0, h as i32) as usize, clip.b.clamp(0, h as i32) as usize);
        if cr > cl {
            for row in ct..cb {
                let a = (row * w + cl) * 4;
                let e = (row * w + cr) * 4;
                // (the dimmed picture is worked out here, not kept as a second copy in memory)
                for (d, s) in frame[a..e].iter_mut().zip(&self.shot.px[a..e]) {
                    *d = ((*s as u16 * 140) >> 8) as u8;
                }
            }
        }
        let hov = self.hover_win();
        if let Some(s) = self.sel.or(hov) {
            let (l, r) = (s.l.clamp(cl as i32, cr as i32) as usize, s.r.clamp(cl as i32, cr as i32) as usize);
            let (t, b) = (s.t.clamp(ct as i32, cb as i32) as usize, s.b.clamp(ct as i32, cb as i32) as usize);
            if r > l {
                for row in t..b {
                    let a = (row * w + l) * 4;
                    let e = (row * w + r) * 4;
                    frame[a..e].copy_from_slice(&self.shot.px[a..e]);
                }
            }
        }

        let mut labels: Vec<(String, i32, i32, Font, u32)> = Vec::new();
        let sc = self.scale;
        {
            let Some(mut pm) = PixmapMut::from_bytes(frame, w as u32, h as u32) else { return };
            for m in &self.marks {
                draw_mark(&mut pm, m, 0.0, 0.0);
            }
            // The selected mark: a thin frame around text and blur, round handles where an
            // arrow or a rectangle can be reshaped. None of this is part of the picture.
            if let Some(m) = self.selected.and_then(|i| self.marks.get(i)) {
                if matches!(m, Mark::Text { .. } | Mark::Blur { .. }) {
                    let (l, t, r, b) = m.bbox();
                    stroke_rrect(&mut pm, l - 3.0 * sc, t - 2.0 * sc, r - l + 6.0 * sc, b - t + 4.0 * sc, 3.0 * sc, 1.0, 0xffffff, 190);
                    stroke_rrect(&mut pm, l - 3.0 * sc - 1.0, t - 2.0 * sc - 1.0, r - l + 6.0 * sc + 2.0, b - t + 4.0 * sc + 2.0, 3.0 * sc, 1.0, 0x000000, 90);
                }
                for (hx, hy) in m.handles() {
                    fill_circle(&mut pm, hx, hy, 5.5 * sc, 0x000000, 110);
                    fill_circle(&mut pm, hx, hy, 4.5 * sc, 0xffffff, 255);
                    fill_circle(&mut pm, hx, hy, 2.5 * sc, ACCENT, 255);
                }
            }
            if let Some(wr) = hov {
                stroke_rrect(&mut pm, wr.l as f32, wr.t as f32, wr.w() as f32, wr.h() as f32, 0.01, (2.0 * sc).round(), ACCENT, 235);
                // The lit window is only an offer: say what takes it, so a window that fills the
                // screen is not mistaken for a selection that is already made.
                let hint = "Click to select this window, or drag to select an area";
                let (pw, _) = self.pill_size(hint);
                if wr.w() > pw + self.px(24.0) && wr.h() > self.px(80.0) {
                    let (tx, ty) = self.pill(&mut pm, hint, (wr.l + wr.r) / 2 - pw / 2, wr.t + self.px(16.0));
                    labels.push((hint.to_string(), tx, ty, Font::Small, ink()));
                }
            }
            if let Some(b) = &self.cur_blur {
                let (l, t, r, bt) = (b.l as f32, b.t as f32, b.r as f32, b.b as f32);
                if self.tool == Tool::Rect {
                    draw_mark(&mut pm, &Mark::Rect { l, t, r, b: bt, color: self.color, width: self.width * sc }, 0.0, 0.0);
                } else {
                    glass::blur_rect(&mut pm, l, t, r - l, bt - t);
                    stroke_rrect(&mut pm, l, t, r - l, bt - t, 0.01, 1.0, 0xffffff, 150);
                }
            }
            if let Some((tx, ty, s)) = &self.typing {
                // The text so far, and a caret after it.
                let px = self.text_px();
                let (tw, th) = text::measure_px(if s.is_empty() { "|" } else { s }, px);
                let tw = if s.is_empty() { 0 } else { tw };
                text::draw_px(pm.data_mut(), w as i32, h as i32, *tx, *ty, s, px, self.color);
                fill_rect(&mut pm, (*tx + tw) as f32 + sc, *ty as f32, (1.5 * sc).round().max(1.0), th as f32, self.color, 255);
            }
            if let Some(a) = &self.cur {
                draw_arrow(&mut pm, a, 0.0, 0.0);
            }

            if let Some(s) = self.sel {
                // The frame and its handles.
                let (l, t, sw, sh) = (s.l as f32, s.t as f32, s.w() as f32, s.h() as f32);
                let edge = if self.video { VIDEO } else { ACCENT };
                let bwid = sc.round().max(1.0);
                fill_rect(&mut pm, l - bwid, t - bwid, sw + 2.0 * bwid, bwid, edge, 255);
                fill_rect(&mut pm, l - bwid, t + sh, sw + 2.0 * bwid, bwid, edge, 255);
                fill_rect(&mut pm, l - bwid, t, bwid, sh, edge, 255);
                fill_rect(&mut pm, l + sw, t, bwid, sh, edge, 255);
                if !matches!(self.drag, Drag::New { .. }) && s.w() > 20 && s.h() > 20 {
                    let hr = 4.0 * sc;
                    for (hx, hy) in [
                        (l, t),
                        (l + sw / 2.0, t),
                        (l + sw, t),
                        (l, t + sh / 2.0),
                        (l + sw, t + sh / 2.0),
                        (l, t + sh),
                        (l + sw / 2.0, t + sh),
                        (l + sw, t + sh),
                    ] {
                        fill_circle(&mut pm, hx, hy, hr + bwid, edge, 255);
                        fill_circle(&mut pm, hx, hy, hr, 0xffffff, 255);
                    }
                }

                // The size of the selection, with a move sign: this label is also the handle the
                // frame is dragged by.
                let (lr, txt) = self.label_rect(s);
                let bd = glass::backdrop(pm.as_ref().data(), w, h, lr.l, lr.t, lr.w(), lr.h());
                glass::panel(&mut pm, bd.as_ref(), lr.l as f32, lr.t as f32, lr.w() as f32, lr.h() as f32, 7.0 * sc, sc * 0.5, 160);
                let hot = lr.has(self.mouse.0, self.mouse.1) || matches!(self.drag, Drag::Move { .. });
                draw_icon(&mut pm, Icon::Move, lr.l as f32 + 15.0 * sc, (lr.t + lr.b) as f32 / 2.0, 13.0 * sc, if hot { ink() } else { muted() });
                // Painted right away with its own pill, so the toolbar (and the menu) can cover it.
                let th = text::measure(&txt, Font::Small, sc).1;
                text::draw(pm.data_mut(), w as i32, h as i32, lr.l + self.px(27.0), (lr.t + lr.b - th) / 2, &txt, Font::Small, ink(), 255, sc);
            }

            if let Some(bar) = self.layout() {
                let r = bar.rect;
                let (bx, by, bw, bh) = (r.l as f32, r.t as f32, r.w() as f32, r.h() as f32);
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), bx, by, bw, bh, 11.0 * sc, sc, 160);
                for sp in &bar.seps {
                    if bar.vertical {
                        fill_rect(&mut pm, bx + 11.0 * sc, *sp as f32, bw - 22.0 * sc, 1.0, layer(), la(26));
                    } else {
                        fill_rect(&mut pm, *sp as f32, by + 11.0 * sc, 1.0, bh - 22.0 * sc, layer(), la(26));
                    }
                }
                // Six dots at the near end: the place to drag the bar by.
                for a in 0..2 {
                    for c in 0..3 {
                        let (along, across) = ((8.0 + a as f32 * 4.5) * sc, (c as f32 - 1.0) * 4.5 * sc);
                        let (gx, gy) = if bar.vertical { (bx + bw / 2.0 + across, by + along) } else { (bx + along, by + bh / 2.0 + across) };
                        fill_circle(&mut pm, gx, gy, 1.3 * sc, layer(), la(110));
                    }
                }
                let sliding = matches!(self.drag, Drag::Slider);
                let hover = if sliding {
                    Some(Btn::Slider)
                } else if matches!(self.drag, Drag::None) && self.menu.is_none() {
                    self.bar_hit(self.mouse.0, self.mouse.1).0
                } else {
                    None
                };
                for (b, br) in &bar.items {
                    let (x, y, bw_, bh_) = (br.l as f32, br.t as f32, br.w() as f32, br.h() as f32);
                    let (cx, cy) = (x + bw_ / 2.0, y + bh_ / 2.0);
                    let active = match b {
                        Btn::Arrow => self.tool == Tool::Arrow,
                        Btn::Rect => self.tool == Tool::Rect,
                        Btn::Text => self.tool == Tool::Text,
                        Btn::Step => self.tool == Tool::Step,
                        Btn::Blur => self.tool == Tool::Blur,
                        _ => false,
                    };
                    let main = *b == Btn::Record && self.video;
                    let is_tool = matches!(b, Btn::Arrow | Btn::Rect | Btn::Text | Btn::Step | Btn::Blur);
                    if active && is_tool {
                        // (the accent marks the tool; a chosen width gets a quiet layer)
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, ACCENT, 64);
                        stroke_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, 1.0, 0x97c0ff, 90);
                    } else if active {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, layer(), la(28));
                    } else if main {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, VIDEO, 60);
                        stroke_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, 1.0, VIDEO, 110);
                    }
                    if hover == Some(*b) && *b != Btn::Slider {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, layer(), la(20));
                    }
                    let fg = if active && is_tool { tool_ink() } else { ink() };
                    let isz = 16.5 * sc;
                    match b {
                        Btn::Arrow => draw_icon(&mut pm, Icon::Arrow, cx, cy, isz, fg),
                        Btn::Blur => draw_icon(&mut pm, Icon::Blur, cx, cy, isz, fg),
                        Btn::Step => draw_icon(&mut pm, Icon::Step, cx, cy, isz, fg),
                        Btn::Scroll => draw_icon(&mut pm, Icon::Scroll, cx, cy, isz, fg),
                        Btn::Rect => draw_icon(&mut pm, Icon::Rect, cx, cy, isz, fg),
                        Btn::Text => draw_icon(&mut pm, Icon::Text, cx, cy, isz, fg),
                        Btn::Undo => {
                            let c = if self.marks.is_empty() { dimmed() } else { ink() };
                            draw_icon(&mut pm, Icon::Undo, cx, cy, isz, c)
                        }
                        Btn::Copy => draw_icon(&mut pm, Icon::Copy, cx, cy, isz, fg),
                        Btn::Save => draw_icon(&mut pm, Icon::Save, cx, cy, isz, fg),
                        Btn::Record => draw_icon(&mut pm, Icon::Video, cx, cy, isz, VIDEO),
                        Btn::Gif => {
                            // The word itself in a small frame, in the recording colour.
                            let (gw, gh) = text::measure("GIF", Font::Small, sc);
                            let (fw, fh) = (gw as f32 + 8.0 * sc, gh as f32 + 2.0 * sc);
                            stroke_rrect(&mut pm, (cx - fw / 2.0).round(), (cy - fh / 2.0).round(), fw.round(), fh.round(), 4.0 * sc, (1.4 * sc).max(1.0), VIDEO, 255);
                            labels.push(("GIF".to_string(), (cx - gw as f32 / 2.0).round() as i32, (cy - gh as f32 / 2.0).round() as i32, Font::Small, VIDEO));
                        }
                        Btn::Palette => {
                            // A small colour wheel for "more colours"; a ring in the colour in use
                            // when that colour came from the palette.
                            draw_color_wheel(&mut pm, cx, cy, 7.6 * sc);
                            if !COLORS.contains(&self.color) {
                                stroke_circle(&mut pm, cx, cy, 10.4 * sc, 1.5 * sc, self.color, 255);
                            }
                        }
                        Btn::Close => draw_icon(&mut pm, Icon::Close, cx, cy, isz, muted()),
                        Btn::Color(i) => {
                            let c = COLORS[*i];
                            fill_circle(&mut pm, cx, cy, 6.3 * sc, c, 255);
                            stroke_circle(&mut pm, cx, cy, 6.3 * sc, 1.0, layer(), la(70));
                            if c == self.color {
                                stroke_circle(&mut pm, cx, cy, 9.2 * sc, 1.5 * sc, ink(), 255);
                            }
                        }
                        Btn::Slider => {
                            // A track that fills up to the knob; the knob grows a little with the size.
                            let pad = 10.0 * sc;
                            let f = (self.width - 1.0) / (SIZE_MAX - 1.0);
                            let kr = (5.5 + 3.0 * f) * sc;
                            let (kx, ky) = if bar.vertical {
                                let (y0, y1) = (y + pad, y + bh_ - pad);
                                let ky = y0 + (y1 - y0) * f;
                                fill_rrect(&mut pm, cx - 2.0 * sc, y0, 4.0 * sc, y1 - y0, 2.0 * sc, layer(), la(46));
                                fill_rrect(&mut pm, cx - 2.0 * sc, y0, 4.0 * sc, (ky - y0).max(4.0 * sc), 2.0 * sc, ACCENT, 255);
                                (cx, ky)
                            } else {
                                let (x0, x1) = (x + pad, x + bw_ - pad);
                                let kx = x0 + (x1 - x0) * f;
                                fill_rrect(&mut pm, x0, cy - 2.0 * sc, x1 - x0, 4.0 * sc, 2.0 * sc, layer(), la(46));
                                fill_rrect(&mut pm, x0, cy - 2.0 * sc, (kx - x0).max(4.0 * sc), 4.0 * sc, 2.0 * sc, ACCENT, 255);
                                (kx, cy)
                            };
                            fill_circle(&mut pm, kx, ky, kr + 1.0, 0x000000, 70);
                            fill_circle(&mut pm, kx, ky, kr, 0xffffff, 255);
                        }
                    }
                }
                if let Some(b) = hover {
                    let txt = if sliding { format!("Size {}", self.width as i32) } else { b.tip().to_string() };
                    let (pw, ph) = self.pill_size(&txt);
                    let br = bar.items.iter().find(|(bb, _)| *bb == b).map(|(_, r)| *r).unwrap_or(r);
                    let m = self.monitor_of(r);
                    let (tx, ty) = if bar.vertical {
                        let mut tx = r.r + self.px(8.0);
                        if tx + pw > m.r - self.px(4.0) {
                            tx = r.l - self.px(8.0) - pw;
                        }
                        (tx, ((br.t + br.b) / 2 - ph / 2).min(m.b - ph - self.px(4.0)).max(m.t + self.px(4.0)))
                    } else {
                        let tx = ((br.l + br.r) / 2 - pw / 2).min(m.r - pw - self.px(4.0)).max(m.l + self.px(4.0));
                        let mut ty = r.b + self.px(8.0);
                        if ty + ph > m.b - self.px(4.0) {
                            ty = r.t - self.px(8.0) - ph;
                        }
                        (tx, ty)
                    };
                    let (lx, ly) = self.pill(&mut pm, &txt, tx, ty);
                    labels.push((txt, lx, ly, Font::Small, ink()));
                }
            }
            if let Some((r, swatches)) = self.palette_layout() {
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), r.l as f32, r.t as f32, r.w() as f32, r.h() as f32, 10.0 * sc, sc, 160);
                let g = (2.5 * sc).round();
                for (c, sr) in &swatches {
                    let (x, y, sw_) = (sr.l as f32 + g, sr.t as f32 + g, sr.w() as f32 - 2.0 * g);
                    fill_rrect(&mut pm, x, y, sw_, sw_, 5.0 * sc, *c, 255);
                    stroke_rrect(&mut pm, x, y, sw_, sw_, 5.0 * sc, 1.0, layer(), la(40));
                    // The colour in use, and the one under the mouse, get a white ring.
                    if *c == self.color || sr.has(self.mouse.0, self.mouse.1) {
                        stroke_rrect(&mut pm, x - g, y - g, sw_ + 2.0 * g, sw_ + 2.0 * g, 7.0 * sc, (1.5 * sc).max(1.0), ink(), 255);
                    }
                }
            }
        }
        // The text so far goes on now, so that the menu covers it (the size label used to show
        // through the menu's first row).
        for (t, x, y, font, rgb) in labels.drain(..) {
            text::draw(frame, w as i32, h as i32, x, y, &t, font, rgb, 255, sc);
        }
        {
            let Some(mut pm) = PixmapMut::from_bytes(frame, w as u32, h as u32) else { return };
            if let Some((r, items)) = self.menu_layout() {
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), r.l as f32, r.t as f32, r.w() as f32, r.h() as f32, 10.0 * sc, sc, 160);
                let body_h = text::measure("Ag", Font::Body, sc).1;
                let small_h = text::measure("Ag", Font::Small, sc).1;
                for (i, (m, ir)) in items.iter().enumerate() {
                    let (_, label, key) = MENU[i];
                    let on = self.menu_enabled(*m);
                    if on && ir.has(self.mouse.0, self.mouse.1) {
                        fill_rrect(&mut pm, ir.l as f32, ir.t as f32, ir.w() as f32, ir.h() as f32, 6.0 * sc, layer(), la(22));
                    }
                    if Self::menu_sep(*m) {
                        fill_rect(&mut pm, (ir.l + self.px(6.0)) as f32, (ir.t - self.px(5.0)) as f32, (ir.w() - self.px(12.0)) as f32, 1.0, layer(), la(20));
                    }
                    labels.push((label.to_string(), ir.l + self.px(11.0), ir.t + (ir.h() - body_h) / 2, Font::Body, if on { ink() } else { dimmed() }));
                    if !key.is_empty() {
                        let kw = text::measure(key, Font::Small, sc).0;
                        labels.push((key.to_string(), ir.r - self.px(11.0) - kw, ir.t + (ir.h() - small_h) / 2, Font::Small, if on { muted() } else { dimmed() }));
                    }
                }
            }
        }

        for (t, x, y, font, rgb) in &labels {
            text::draw(frame, w as i32, h as i32, *x, *y, t, *font, *rgb, 255, sc);
        }
    }
}
