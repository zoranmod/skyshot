//! Printers for Skyshot's own print window (ui/print.rs): the installed ones, each one's
//! settings as its driver keeps them (a DEVMODE, with the driver's private part after the
//! public one), the paper it prints on upright and on its side, and the printing of a picture.
//! Everything here may block (a network printer can take a moment to answer): it is called on
//! a thread of its own, but for `Setup::edit`, which opens the driver's own window.

use crate::output::Image;
use crate::ui::print::Paper;
use std::ffi::c_void;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateDCW, CreateICW, DeleteDC, GetDeviceCaps, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, DEVMODEW, DIB_RGB_COLORS, DMCOLOR_COLOR, DMCOLOR_MONOCHROME, DM_COLOR, DM_COPIES, DM_IN_BUFFER, DM_IN_PROMPT,
    DM_ORIENTATION, DM_OUT_BUFFER, HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, VERTRES,
};
use windows::Win32::Graphics::Printing::{ClosePrinter, DocumentPropertiesW, EnumPrintersW, GetDefaultPrinterW, OpenPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_4W};
use windows::Win32::Storage::Xps::{AbortDoc, DeviceCapabilitiesW, EndDoc, EndPage, StartDocW, StartPage, DC_COLORDEVICE, DOCINFOW};

/// The installed printers (local and connected), the default one first.
pub fn list() -> Vec<String> {
    let default = default_name();
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut names: Vec<String> = Vec::new();
    unsafe {
        let (mut need, mut count) = (0u32, 0u32);
        let _ = EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut need, &mut count);
        if need > 0 && need < 1 << 22 {
            // (u64s: the records hold pointers, so the buffer is aligned for them)
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8);
            if EnumPrintersW(flags, PCWSTR::null(), 4, Some(bytes), &mut need, &mut count).is_ok() {
                let infos = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, count as usize);
                for info in infos {
                    if !info.pPrinterName.is_null() {
                        names.push(info.pPrinterName.to_string().unwrap_or_default());
                    }
                }
            }
        }
    }
    names.retain(|n| !n.is_empty());
    names.sort_by_key(|n| (Some(n) != default.as_ref(), n.to_lowercase()));
    names.dedup();
    names
}

fn default_name() -> Option<String> {
    unsafe {
        let mut len = 0u32;
        let _ = GetDefaultPrinterW(PWSTR::null(), &mut len);
        if len == 0 || len > 4096 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if !GetDefaultPrinterW(PWSTR(buf.as_mut_ptr()), &mut len).as_bool() {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// A printer's settings as its driver keeps them: the DEVMODE (u64s, so it is aligned) and how
/// many bytes of it are used.
#[derive(Clone)]
pub struct Setup {
    pub name: String,
    mode: Vec<u64>,
    bytes: usize,
}

/// Room for a DEVMODE of `bytes` (never less than the public part, so a reference to it is
/// always in bounds).
fn alloc(bytes: usize) -> Vec<u64> {
    vec![0u64; bytes.max(size_of::<DEVMODEW>()).div_ceil(8)]
}

struct Handle(HANDLE);

impl Handle {
    fn open(name: &HSTRING) -> Option<Handle> {
        let mut h = HANDLE::default();
        unsafe { OpenPrinterW(name, &mut h, None) }.ok()?;
        Some(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = ClosePrinter(self.0);
        }
    }
}

impl Setup {
    /// The printer's current settings (as it would print without being asked).
    pub fn load(name: &str) -> Option<Setup> {
        let wname = HSTRING::from(name);
        let h = Handle::open(&wname)?;
        unsafe {
            let size = DocumentPropertiesW(HWND::default(), h.0, &wname, None, None, 0);
            if size <= 0 || size > 1 << 20 {
                return None;
            }
            let mut mode = alloc(size as usize);
            let r = DocumentPropertiesW(HWND::default(), h.0, &wname, Some(mode.as_mut_ptr() as *mut DEVMODEW), None, DM_OUT_BUFFER.0);
            (r > 0).then(|| Setup { name: name.to_string(), mode, bytes: size as usize })
        }
    }

    /// Opens the driver's own settings window (paper, quality, both sides) on these settings;
    /// the changed settings, or None when it was cancelled. Blocks until it closes.
    pub fn edit(&self, owner: isize) -> Option<Setup> {
        self.through(HWND(owner as *mut c_void), (DM_IN_BUFFER | DM_OUT_BUFFER | DM_IN_PROMPT).0, 1)
    }

    /// These settings as the driver takes them (it puts right whatever does not go together).
    fn merged(&self) -> Option<Setup> {
        self.through(HWND::default(), (DM_IN_BUFFER | DM_OUT_BUFFER).0, 1)
    }

    fn through(&self, owner: HWND, flags: u32, want: i32) -> Option<Setup> {
        let wname = HSTRING::from(self.name.as_str());
        let h = Handle::open(&wname)?;
        // (the driver may want more room now than when these settings were read: asked again)
        let size = unsafe { DocumentPropertiesW(HWND::default(), h.0, &wname, None, None, 0) };
        if size <= 0 || size > 1 << 20 {
            return None;
        }
        let mut out = Setup { name: self.name.clone(), mode: alloc(size as usize), bytes: size as usize };
        let r = unsafe { DocumentPropertiesW(owner, h.0, &wname, Some(out.mode.as_mut_ptr() as *mut DEVMODEW), Some(self.mode.as_ptr() as *const DEVMODEW), flags) };
        (r == want).then_some(out)
    }

    /// How much of the public DEVMODE the driver filled in (bytes): fields past it belong to
    /// the driver's private data and are never written.
    fn public_size(&self) -> usize {
        let dm = unsafe { &*(self.mode.as_ptr() as *const DEVMODEW) };
        (dm.dmSize as usize).min(self.bytes)
    }

    fn mode(&self) -> *const DEVMODEW {
        self.mode.as_ptr() as *const DEVMODEW
    }

    /// These settings with the sheet upright or on its side, one copy (Skyshot repeats the
    /// page itself, which every driver understands) and colour or black and white.
    fn with(&self, landscape: bool, color: bool) -> Setup {
        let mut s = self.clone();
        if s.public_size() >= 104 {
            let dm = unsafe { &mut *(s.mode.as_mut_ptr() as *mut DEVMODEW) };
            dm.Anonymous1.Anonymous1.dmOrientation = if landscape { 2 } else { 1 };
            dm.Anonymous1.Anonymous1.dmCopies = 1;
            dm.dmColor = if color { DMCOLOR_COLOR } else { DMCOLOR_MONOCHROME };
            dm.dmFields |= DM_ORIENTATION | DM_COPIES | DM_COLOR;
        }
        // (through the driver once more: a paper size that depends on the turn is put right)
        s.merged().unwrap_or(s)
    }

    /// The paper's name as the driver calls it ("A4").
    pub fn form(&self) -> String {
        if self.public_size() < 168 {
            return String::new();
        }
        let dm = unsafe { &*(self.mode.as_ptr() as *const DEVMODEW) };
        let end = dm.dmFormName.iter().position(|&c| c == 0).unwrap_or(dm.dmFormName.len());
        String::from_utf16_lossy(&dm.dmFormName[..end]).trim().to_string()
    }

    /// Whether the printer prints colour.
    pub fn color_device(&self) -> bool {
        let wname = HSTRING::from(self.name.as_str());
        unsafe { DeviceCapabilitiesW(&wname, PCWSTR::null(), DC_COLORDEVICE, PWSTR::null(), Some(self.mode())) == 1 }
    }

    /// The sheet these settings print on, upright or on its side.
    pub fn paper(&self, landscape: bool) -> Option<Paper> {
        let s = self.with(landscape, true);
        let wname = HSTRING::from(self.name.as_str());
        unsafe {
            let ic = CreateICW(w!("WINSPOOL"), &wname, PCWSTR::null(), Some(s.mode()));
            if ic.is_invalid() {
                return None;
            }
            let cap = |i| GetDeviceCaps(ic, i);
            let p = Paper { size: (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT)), printable: (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY), cap(HORZRES), cap(VERTRES)), dpi: (cap(LOGPIXELSX), cap(LOGPIXELSY)) };
            let _ = DeleteDC(ic);
            (p.size.0 > 0 && p.size.1 > 0 && p.printable.2 > 0 && p.printable.3 > 0 && p.dpi.0 > 0 && p.dpi.1 > 0).then_some(p)
        }
    }
}

/// What a printer said about itself: its settings, its sheet upright and on its side, what it
/// calls that paper and whether it prints colour.
pub struct Told {
    pub setup: Setup,
    pub papers: [Paper; 2],
    pub form: String,
    pub color: bool,
}

/// Asks a printer (by its name, or with settings its own window just changed).
pub fn ask(name: &str, setup: Option<Setup>) -> Option<Told> {
    let setup = setup.or_else(|| Setup::load(name))?;
    let upright = setup.paper(false)?;
    // (a driver that does not turn the sheet: the same sheet, turned here)
    let turned = setup.paper(true).filter(|p| p.size.0 > p.size.1).unwrap_or(Paper {
        size: (upright.size.1, upright.size.0),
        printable: (upright.printable.1, upright.printable.0, upright.printable.3, upright.printable.2),
        dpi: (upright.dpi.1, upright.dpi.0),
    });
    Some(Told { form: setup.form(), color: setup.color_device(), papers: [upright, turned], setup })
}

/// Prints `img` (already cut to the part that is printed) into the rectangle `dst` of the
/// printable area, `copies` times, each on a sheet of its own. False when the printer did not
/// take it.
pub fn print(setup: &Setup, landscape: bool, color: bool, copies: u32, img: &Image, dst: (i32, i32, i32, i32), title: &str) -> bool {
    print_to(setup, landscape, color, copies, img, dst, title, None)
}

/// The same; with `file`, a printer that prints into a file writes that one without asking
/// (for the tests: "Microsoft Print to PDF" would open its save window otherwise).
#[allow(clippy::too_many_arguments)]
pub fn print_to(setup: &Setup, landscape: bool, color: bool, copies: u32, img: &Image, dst: (i32, i32, i32, i32), title: &str, file: Option<&std::path::Path>) -> bool {
    if img.w == 0 || img.h == 0 || dst.2 <= 0 || dst.3 <= 0 || img.px.len() != img.w as usize * img.h as usize * 4 {
        return false;
    }
    // The picture as the printer is given it: three bytes a pixel, rows from the bottom up and
    // each a multiple of four bytes long (the form every driver takes); in greys when it is
    // printed in black and white (a driver that prints to a file does not turn it grey itself).
    let (w, h) = (img.w as usize, img.h as usize);
    let row = (w * 3).div_ceil(4) * 4;
    let mut bits = vec![0u8; row * h];
    for y in 0..h {
        let src = &img.px[(h - 1 - y) * w * 4..(h - y) * w * 4];
        let out = &mut bits[y * row..y * row + w * 3];
        for (o, p) in out.chunks_exact_mut(3).zip(src.chunks_exact(4)) {
            if color {
                o.copy_from_slice(&p[..3]);
            } else {
                let g = ((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8;
                o.fill(g);
            }
        }
    }
    let s = setup.with(landscape, color);
    let wname = HSTRING::from(setup.name.as_str());
    unsafe {
        let dc: HDC = CreateDCW(w!("WINSPOOL"), &wname, PCWSTR::null(), Some(s.mode()));
        if dc.is_invalid() {
            return false;
        }
        let name = HSTRING::from(title);
        let out = file.map(|f| HSTRING::from(f.as_os_str()));
        let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(name.as_ptr()), lpszOutput: out.as_ref().map(|o| PCWSTR(o.as_ptr())).unwrap_or(PCWSTR::null()), ..Default::default() };
        let mut ok = StartDocW(dc, &info) > 0;
        if ok {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: img.w as i32, biHeight: img.h as i32, biPlanes: 1, biBitCount: 24, ..Default::default() };
            for _ in 0..copies.max(1) {
                ok = StartPage(dc) > 0;
                if ok {
                    SetStretchBltMode(dc, HALFTONE);
                    ok = StretchDIBits(dc, dst.0, dst.1, dst.2, dst.3, 0, 0, img.w as i32, img.h as i32, Some(bits.as_ptr() as *const c_void), &bi, DIB_RGB_COLORS, SRCCOPY) > 0;
                    ok &= EndPage(dc) > 0;
                }
                if !ok {
                    break;
                }
            }
            if ok {
                // (the spooler may still refuse the document at its end)
                ok = EndDoc(dc) > 0;
            } else {
                AbortDoc(dc);
            }
        }
        let _ = DeleteDC(dc);
        ok
    }
}
