//! Skyshot's own small notes ("Screenshot saved"), in the same glass as the rest, instead of
//! Windows notifications. One at a time, bottom centre of the screen the mouse is on; it fades
//! in, stays a few seconds and fades out. A click opens the folder of the file it names.

use crate::draw::*;
use crate::glass::{self, Layer};
use crate::text::{self, Font};
use crate::{capture, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::Once;
use std::time::Instant;
use tiny_skia::PixmapMut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const M: f32 = 34.0; // room around the note for its shadow
const H: f32 = 52.0;
const FADE_IN: u128 = 140;
const FADE_OUT: u128 = 240;

struct Toast {
    hwnd: HWND,
    layer: Layer,
    pos: (i32, i32),
    start: Instant,
    hold: u128,
    file: Option<PathBuf>,
}

thread_local! {
    static TOAST: RefCell<Option<Toast>> = const { RefCell::new(None) };
}

/// The end of the text that fits in `max` pixels, with an ellipsis in front (for paths).
fn fit(t: &str, max: i32, s: f32) -> String {
    if text::measure(t, Font::Small, s).0 <= max {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    for start in 1..chars.len() {
        let cut: String = std::iter::once('…').chain(chars[start..].iter().copied()).collect();
        if text::measure(&cut, Font::Small, s).0 <= max {
            return cut;
        }
    }
    String::new()
}

/// Shows a note. When `detail` is the path of a file, a click on the note shows that file in
/// its folder.
pub fn show(title: &str, detail: &str) {
    close();
    unsafe {
        let mut at: POINT = zeroed();
        GetCursorPos(&mut at);
        let s = crate::scale_at(at.x, at.y);
        let file = Some(PathBuf::from(detail)).filter(|p| p.is_absolute() && p.exists());

        // As wide as its text, within reason.
        let detail = fit(detail, (380.0 * s) as i32, s);
        let tw = text::measure(title, Font::Strong, s).0.max(text::measure(&detail, Font::Small, s).0) as f32 / s;
        let w = 56.0 + tw + 18.0;
        let (ww, wh) = (((w + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
        let (pw, ph, m) = ((w * s).round() as i32, (H * s).round() as i32, (M * s).round() as i32);

        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let px = (wa.left + wa.right) / 2 - pw / 2;
        let py = wa.bottom - ph - (26.0 * s) as i32;
        let (x, y) = (px - m, py - m);

        let bd = capture::capture_rect(px, py, pw, ph, false)
            .and_then(|shot| glass::backdrop(&shot.px, shot.w as usize, shot.h as usize, 0, 0, pw, ph));

        let hinst = GetModuleHandleW(null_mut());
        let class = wide("SkyshotToast");
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            RegisterClassW(&wc);
        });
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            x,
            y,
            ww,
            wh,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if hwnd.is_null() {
            return;
        }
        // A note never shows up in a screenshot or a recording (the test switch lets a
        // screen grab see it, to check its look).
        if std::env::var_os("SKYSHOT_SELFTEST_TOAST").is_none() {
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
        let Some(mut layer) = Layer::new(ww, wh) else {
            DestroyWindow(hwnd);
            return;
        };

        let (lw, lh) = (layer.w, layer.h);
        let buf = layer.bytes();
        buf.fill(0);
        let o = (M * s).round();
        if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
            glass::panel(&mut pm, bd.as_ref(), o, o, pw as f32, ph as f32, 14.0 * s, s * 0.8, 150);
            // A tinted tile with a tick, as the icon tiles in the panel.
            let (tx, ty, ts) = (o + 12.0 * s, o + (H - 30.0) / 2.0 * s, 30.0 * s);
            let tint = if file.is_some() || title.starts_with("Copied") { 0x7fd9a4 } else { 0x7dacff };
            fill_rrect(&mut pm, tx, ty, ts, ts, 8.0 * s, tint, 46);
            stroke_rrect(&mut pm, tx, ty, ts, ts, 8.0 * s, 1.0, tint, 60);
            let icon = if tint == 0x7fd9a4 { Icon::Check } else { Icon::Info };
            draw_icon(&mut pm, icon, tx + ts / 2.0, ty + ts / 2.0, 18.0 * s, tint);
        }
        let th = text::measure("Ag", Font::Strong, s).1;
        let sh = text::measure("Ag", Font::Small, s).1;
        let tx = (o + 54.0 * s).round() as i32;
        if detail.is_empty() {
            text::draw(buf, lw, lh, tx, (o + H * s / 2.0) as i32 - th / 2, title, Font::Strong, ink(), 255, s);
        } else {
            let top = (o + (H * s - (th + sh) as f32) / 2.0).round() as i32;
            text::draw(buf, lw, lh, tx, top, title, Font::Strong, ink(), 255, s);
            text::draw(buf, lw, lh, tx, top + th, &detail, Font::Small, muted(), 255, s);
        }

        // Longer text stays longer.
        let hold = 2400 + (detail.chars().count() as u128).min(120) * 35;
        layer.present(hwnd, x, y, 0);
        TOAST.with(|t| *t.borrow_mut() = Some(Toast { hwnd, layer, pos: (x, y), start: Instant::now(), hold, file }));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, 1, 16, None);
    }
}

pub fn is_open() -> bool {
    TOAST.with(|t| t.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn close() {
    if let Some(t) = TOAST.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe {
            KillTimer(t.hwnd, 1);
            DestroyWindow(t.hwnd);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_TIMER => {
            // How see-through the note is at this moment; None once it is over.
            let alpha = TOAST.with(|t| {
                let g = t.try_borrow().ok()?;
                let t = g.as_ref().filter(|t| t.hwnd == hwnd)?;
                let e = t.start.elapsed().as_millis();
                let a = if e < FADE_IN {
                    e * 255 / FADE_IN
                } else if e < FADE_IN + t.hold {
                    255
                } else if e < FADE_IN + t.hold + FADE_OUT {
                    255 - (e - FADE_IN - t.hold) * 255 / FADE_OUT
                } else {
                    return Some(None);
                };
                t.layer.present(t.hwnd, t.pos.0, t.pos.1, a as u8);
                Some(Some(()))
            });
            if alpha == Some(None) {
                close();
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let file = TOAST.with(|t| t.try_borrow().ok().and_then(|g| g.as_ref().and_then(|t| t.file.clone())));
            close();
            if let Some(f) = file {
                // Explorer opens the folder with the file selected.
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", f.display())).spawn();
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
