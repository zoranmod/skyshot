//! The small see-through windows a countdown is shown in while the screen is live (ui/count.rs),
//! and the thin ones along the edges of an area: above everything, never taking the keyboard,
//! and left out of what is captured or recorded.

use crate::glass::Layer;
use crate::wide;
use std::mem::zeroed;
use std::ptr::null_mut;
use std::sync::Once;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// One such window with its picture.
pub struct Pane {
    pub hwnd: HWND,
    layer: Option<Layer>,
    /// The mouse goes through it.
    through: bool,
    shown: bool,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_LBUTTONUP => {
            // (a click on the countdown cancels it: the overlay knows where it is)
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            super::overlay::count_clicked(pt.x, pt.y);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl Pane {
    /// A window that is not shown yet. `through`: the mouse never means it.
    pub fn new(through: bool) -> Pane {
        unsafe {
            let hinst = GetModuleHandleW(null_mut());
            let class = wide("SkyshotCount");
            static REG: Once = Once::new();
            REG.call_once(|| {
                let mut wc: WNDCLASSW = zeroed();
                wc.lpfnWndProc = Some(wndproc);
                wc.hInstance = hinst;
                wc.lpszClassName = class.as_ptr();
                wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
                RegisterClassW(&wc);
            });
            let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if through { WS_EX_TRANSPARENT } else { 0 };
            let hwnd = CreateWindowExW(ex, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null_mut());
            if !hwnd.is_null() {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            Pane { hwnd, layer: None, through, shown: false }
        }
    }

    /// Shows the picture `paint` draws (premultiplied BGRA, `w` by `h`) at (x, y) on the
    /// screen, `alpha` of it.
    pub fn show(&mut self, x: i32, y: i32, w: i32, h: i32, alpha: u8, paint: impl FnOnce(&mut [u8])) {
        if self.hwnd.is_null() || w <= 0 || h <= 0 {
            self.hide();
            return;
        }
        if self.layer.as_ref().map(|l| l.w != w || l.h != h).unwrap_or(true) {
            self.layer = Layer::new(w, h);
        }
        let Some(layer) = self.layer.as_mut() else { return };
        paint(layer.bytes());
        layer.present(self.hwnd, x, y, alpha);
        if !self.shown {
            self.shown = true;
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.shown && !self.hwnd.is_null() {
            self.shown = false;
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Whether the mouse goes through it from now on.
    pub fn pass(&mut self, through: bool) {
        if self.through == through || self.hwnd.is_null() {
            return;
        }
        self.through = through;
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let ex = if through { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
