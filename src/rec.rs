//! Screen recording: the selected area to an H.264 MP4 (Media Foundation), with a frame around
//! the area and a small stop control while it runs. Both are hidden from the recording itself.

use crate::draw::*;
use crate::glass::Layer;
use crate::text::{self, Font};
use crate::{output, wide};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::thread::JoinHandle;
use std::time::Instant;
use tiny_skia::PixmapMut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_REC_DONE: u32 = WM_APP + 2;
const FPS: u32 = 30;

// The stop control, in design units.
const PW: f32 = 172.0;
const PH: f32 = 40.0;
const PM: f32 = 14.0;

struct Rec {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    frame: HWND,
    pill: HWND,
    layer: Layer,
    pos: (i32, i32),
    started: Instant,
    scale: f32,
    hover: Option<Button>,
    stopping: bool,
    /// Tells the recording thread to hold on.
    paused: Arc<AtomicBool>,
    paused_since: Option<Instant>,
    paused_total: std::time::Duration,
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Pause,
    Stop,
}

thread_local! {
    static REC: RefCell<Option<Rec>> = const { RefCell::new(None) };
}

pub fn active() -> bool {
    REC.with(|r| r.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// Starts recording the rectangle (screen coordinates), as an MP4 or as an animated GIF.
pub fn start(l: i32, t: i32, r: i32, b: i32, gif: bool) {
    if active() {
        return;
    }
    let (w, h) = ((r - l) & !1, (b - t) & !1);
    if w < 32 || h < 32 {
        crate::notify("Skyshot", "That area is too small to record.");
        return;
    }
    unsafe {
        let s = if crate::oneshot() { GetDpiForSystem() as f32 / 96.0 } else { crate::scale_at((l + r) / 2, (t + b) / 2) };
        let hinst = GetModuleHandleW(null_mut());
        let (c_frame, c_pill) = (wide("SkyshotRecFrame"), wide("SkyshotRecPill"));
        static REG: Once = Once::new();
        REG.call_once(|| {
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = hinst;
            wc.lpszClassName = c_frame.as_ptr();
            RegisterClassW(&wc);
            wc.lpfnWndProc = Some(wndproc);
            wc.lpszClassName = c_pill.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            RegisterClassW(&wc);
        });

        // A red frame just outside the recorded area; the mouse goes through it.
        let g = (4.0 * s).ceil() as i32;
        let frame = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            c_frame.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            l - g,
            t - g,
            w + 2 * g,
            h + 2 * g,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if !frame.is_null() {
            SetWindowDisplayAffinity(frame, WDA_EXCLUDEFROMCAPTURE);
            if let Some(mut layer) = Layer::new(w + 2 * g, h + 2 * g) {
                let (lw, lh) = (layer.w, layer.h);
                let buf = layer.bytes();
                buf.fill(0);
                if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
                    let bw = (2.0 * s).round().max(2.0);
                    let (o, fw, fh) = (g as f32 - bw, w as f32 + 2.0 * bw, h as f32 + 2.0 * bw);
                    fill_rect(&mut pm, o, o, fw, bw, RED, 255);
                    fill_rect(&mut pm, o, o + fh - bw, fw, bw, RED, 255);
                    fill_rect(&mut pm, o, o + bw, bw, fh - 2.0 * bw, RED, 255);
                    fill_rect(&mut pm, o + fw - bw, o + bw, bw, fh - 2.0 * bw, RED, 255);
                }
                layer.present(frame, l - g, t - g, 255);
            }
            ShowWindow(frame, SW_SHOWNOACTIVATE);
        }

        // The stop control: under the area, or above it, or inside it at the bottom.
        let (ww, wh) = (((PW + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32);
        let rc = RECT { left: l, top: t, right: r, bottom: b };
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        let px = ((l + r) / 2 - ww / 2).min(m.right - ww).max(m.left);
        let mut py = b;
        if py + wh > m.bottom {
            py = t - wh;
            if py < m.top {
                py = b - wh;
            }
        }
        let pill = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            c_pill.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            px,
            py,
            ww,
            wh,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        let Some(layer) = Layer::new(ww, wh) else { return };
        if !pill.is_null() {
            SetWindowDisplayAffinity(pill, WDA_EXCLUDEFROMCAPTURE);
        }

        let dir = output::videos_dir();
        let path = dir.join(output::numbered(&dir, "Recording", if gif { "gif" } else { "mp4" }));
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let (stop2, paused2, path2, tray) = (stop.clone(), paused.clone(), path.clone(), crate::tray_hwnd() as isize);
        let thread = std::thread::spawn(move || {
            let ok = if gif {
                gif_rec::record(l, t, w, h, &path2, &stop2, &paused2).is_some()
            } else {
                mf::record(l, t, w, h, &path2, &stop2, &paused2).is_ok()
            };
            PostMessageW(tray as HWND, WM_REC_DONE, ok as usize, 0);
        });

        let mut rec = Rec {
            stop,
            thread: Some(thread),
            path,
            frame,
            pill,
            layer,
            pos: (px, py),
            started: Instant::now(),
            scale: s,
            hover: None,
            stopping: false,
            paused,
            paused_since: None,
            paused_total: std::time::Duration::ZERO,
        };
        rec.render();
        REC.with(|c| *c.borrow_mut() = Some(rec));
        if !pill.is_null() {
            ShowWindow(pill, SW_SHOWNOACTIVATE);
            SetTimer(pill, 1, 250, None);
        }
    }
}

/// Asks the recording to finish; `finished` follows once the file is written.
pub fn stop() {
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                r.stop.store(true, Ordering::SeqCst);
                r.stopping = true;
                r.render();
            }
        }
    });
}

/// The recording thread is done: tidy up and say where the file is.
pub fn finished(ok: bool) {
    let Some(mut rec) = REC.with(|c| c.borrow_mut().take()) else { return };
    if let Some(t) = rec.thread.take() {
        let _ = t.join();
    }
    unsafe {
        if !rec.pill.is_null() {
            KillTimer(rec.pill, 1);
            DestroyWindow(rec.pill);
        }
        if !rec.frame.is_null() {
            DestroyWindow(rec.frame);
        }
    }
    if ok {
        crate::notify("Recording saved", &rec.path.to_string_lossy());
    } else {
        let _ = std::fs::remove_file(&rec.path);
        crate::notify("Skyshot", "The recording could not be saved. Try a smaller area.");
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_LBUTTONUP => {
            // Which of the two round buttons was clicked, in design units from the control's
            // left edge.
            let over = REC.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|r| r.button_at((lp & 0xffff) as i16 as i32))));
            match over.flatten() {
                Some(Button::Stop) => stop(),
                Some(Button::Pause) => toggle_pause(),
                None => {}
            }
            return 0;
        }
        WM_TIMER | WM_MOUSEMOVE => {
            REC.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(r) = g.as_mut() {
                        if msg == WM_MOUSEMOVE {
                            r.hover = r.button_at((lp & 0xffff) as i16 as i32);
                        } else if r.hover.is_some() {
                            // The pointer left when it is no longer over the control.
                            let mut pt: POINT = zeroed();
                            GetCursorPos(&mut pt);
                            let mut rc: RECT = zeroed();
                            GetWindowRect(hwnd, &mut rc);
                            if !(pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom) {
                                r.hover = None;
                            }
                        }
                        r.render();
                    }
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Pauses the recording, or carries on with it. The paused time is left out of the file.
pub fn toggle_pause() {
    REC.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(r) = g.as_mut() {
                if r.stopping {
                    return;
                }
                match r.paused_since.take() {
                    Some(since) => {
                        r.paused_total += since.elapsed();
                        r.paused.store(false, Ordering::SeqCst);
                    }
                    None => {
                        r.paused_since = Some(Instant::now());
                        r.paused.store(true, Ordering::SeqCst);
                    }
                }
                r.render();
            }
        }
    });
}

impl Rec {
    /// The button under a mouse position (window pixels, x only: the control is one row).
    fn button_at(&self, px: i32) -> Option<Button> {
        let x = (px as f32 - (PM * self.scale).round()) / self.scale;
        if (x - (PW - 20.0)).abs() <= 16.0 {
            Some(Button::Stop)
        } else if (x - (PW - 54.0)).abs() <= 16.0 {
            Some(Button::Pause)
        } else {
            None
        }
    }

    fn render(&mut self) {
        let s = self.scale;
        let (lw, lh) = (self.layer.w, self.layer.h);
        // The clock counts recorded time only.
        let paused = self.paused_since.is_some();
        let run = self.started.elapsed().saturating_sub(self.paused_total + self.paused_since.map(|p| p.elapsed()).unwrap_or_default());
        let secs = run.as_secs();
        let blink = (self.started.elapsed().as_millis() / 500).is_multiple_of(2);
        let label = if self.stopping { "Saving…".to_string() } else { format!("{:02}:{:02}", secs / 60, secs % 60) };
        let (hover, stopping) = (self.hover, self.stopping);
        let buf = self.layer.bytes();
        buf.fill(0);
        {
            let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
            // (the control starts on a whole pixel at every scaling, so its edge stays sharp)
            let o = (PM * s).round();
            let u = |v: f32| o + v * s;
            for i in (1..=8).rev() {
                let g = i as f32 * 1.5 * s;
                let f = 1.0 - i as f32 / 9.0;
                fill_rrect(&mut pm, u(0.0) - g, u(0.0) - g + 3.0 * s, PW * s + 2.0 * g, PH * s + 2.0 * g, PH * s / 2.0 + g, 0x000000, (16.0 * f * f).round().max(1.0) as u8);
            }
            fill_rrect(&mut pm, u(0.0), u(0.0), PW * s, PH * s, PH * s / 2.0, glass_rgb(), 240);
            stroke_rrect(&mut pm, u(0.0), u(0.0), PW * s, PH * s, PH * s / 2.0, 1.0, layer(), la(40));
            if !stopping {
                // A blinking red dot while it records, a steady amber one while it is paused.
                if paused {
                    fill_circle(&mut pm, u(20.0), u(PH / 2.0), 5.0 * s, 0xf3c969, 255);
                } else {
                    fill_circle(&mut pm, u(20.0), u(PH / 2.0), 5.0 * s, RED, if blink { 255 } else { 90 });
                }
                let (cx, cy) = (u(PW - 54.0), u(PH / 2.0));
                fill_circle(&mut pm, cx, cy, 14.0 * s, layer(), la(if hover == Some(Button::Pause) { 60 } else { 32 }));
                draw_icon(&mut pm, if paused { Icon::Play } else { Icon::Pause }, cx, cy, 17.0 * s, ink());
                let (cx, cy) = (u(PW - 20.0), u(PH / 2.0));
                fill_circle(&mut pm, cx, cy, 14.0 * s, RED, if hover == Some(Button::Stop) { 255 } else { 215 });
                draw_icon(&mut pm, Icon::Stop, cx, cy, 17.0 * s, 0xffffff);
            }
        }
        let (tw, th) = text::measure(&label, Font::Strong, s);
        let o = (PM * s).round();
        // "Saving…" sits in the middle; the time sits beside the red dot.
        let tx = if stopping { o + (PW * s - tw as f32) / 2.0 } else { o + 34.0 * s };
        text::draw(buf, lw, lh, tx.round() as i32, (o + PH * s / 2.0).round() as i32 - th / 2, &label, Font::Strong, ink(), 255, s);
        if !self.pill.is_null() {
            self.layer.present(self.pill, self.pos.0, self.pos.1, 255);
        }
    }
}

/// The GIF loop: about 12 frames a second, each with its own 256-colour palette.
mod gif_rec {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Graphics::Gdi as gdi;

    pub fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool) -> Option<()> {
        if w > 65535 || h > 65535 {
            return None;
        }
        let file = std::io::BufWriter::new(std::fs::File::create(path).ok()?);
        let mut enc = gif::Encoder::new(file, w as u16, h as u16, &[]).ok()?;
        enc.set_repeat(gif::Repeat::Infinite).ok()?;
        unsafe {
            let screen = gdi::GetDC(null_mut());
            let mem = gdi::CreateCompatibleDC(screen);
            let mut bi: gdi::BITMAPINFO = zeroed();
            bi.bmiHeader.biSize = size_of::<gdi::BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = null_mut();
            let dib = gdi::CreateDIBSection(mem, &bi, gdi::DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = gdi::SelectObject(mem, dib);
            let len = (w * h * 4) as usize;

            let res = (|| -> Option<()> {
                if dib.is_null() || bits.is_null() {
                    return None;
                }
                let step = Duration::from_millis(80);
                let mut rgba = vec![0u8; len];
                let mut prev = Instant::now();
                loop {
                    // Paused: no frames, and the wait does not count towards the next one.
                    if paused.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(30));
                        prev = Instant::now();
                        continue;
                    }
                    let last = stop.load(Ordering::SeqCst);
                    let tick = Instant::now();
                    gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT);
                    crate::capture::draw_cursor(mem, x, y);
                    gdi::GdiFlush();
                    let src = std::slice::from_raw_parts(bits as *const u8, len);
                    for (d, s) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(src.chunks_exact(4)) {
                        d.copy_from_slice(&[s[2], s[1], s[0], 255]);
                    }
                    let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 20);
                    // Each frame is shown for as long as it really took to get to the next.
                    frame.delay = ((tick - prev).as_millis() / 10).clamp(4, 100) as u16;
                    prev = tick;
                    enc.write_frame(&frame).ok()?;
                    if last {
                        return Some(());
                    }
                    let used = tick.elapsed();
                    if used < step {
                        std::thread::sleep(step - used);
                    }
                }
            })();

            gdi::SelectObject(mem, old);
            if !dib.is_null() {
                gdi::DeleteObject(dib);
            }
            gdi::DeleteDC(mem);
            gdi::ReleaseDC(null_mut(), screen);
            res
        }
    }
}

/// The recording loop: GDI frames into Media Foundation's sink writer.
mod mf {
    use super::FPS;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows::core::{Result, HSTRING};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows_sys::Win32::Graphics::Gdi as gdi;

    pub fn record(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool) -> Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let r = run(x, y, w, h, path, stop, paused);
            let _ = MFShutdown();
            CoUninitialize();
            r
        }
    }

    unsafe fn video_type(format: &windows::core::GUID, w: i32, h: i32) -> Result<IMFMediaType> {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        Ok(t)
    }

    unsafe fn run(x: i32, y: i32, w: i32, h: i32, path: &Path, stop: &AtomicBool, paused: &AtomicBool) -> Result<()> {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        let url = HSTRING::from(path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;

        let out = video_type(&MFVideoFormat_H264, w, h)?;
        let bitrate = ((w as f64 * h as f64 * FPS as f64 * 0.18) as u32).clamp(1_500_000, 40_000_000);
        out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        let stream = writer.AddStream(&out)?;
        let inp = video_type(&MFVideoFormat_RGB32, w, h)?;
        writer.SetInputMediaType(stream, &inp, None)?;
        writer.BeginWriting()?;

        // A bottom-up bitmap: the row order Media Foundation expects for RGB32.
        let screen = gdi::GetDC(null_mut());
        let mem = gdi::CreateCompatibleDC(screen);
        let mut bi: gdi::BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<gdi::BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut c_void = null_mut();
        let dib = gdi::CreateDIBSection(mem, &bi, gdi::DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = gdi::SelectObject(mem, dib);
        let len = (w * h * 4) as u32;

        let res = (|| -> Result<()> {
            if dib.is_null() || bits.is_null() {
                return Err(windows::core::Error::from_win32());
            }
            let t0 = Instant::now();
            let mut held = Duration::ZERO;
            let frame = Duration::from_nanos(1_000_000_000 / FPS as u64);
            let mut n: u32 = 0;
            loop {
                // Paused: no frames, and the time spent waiting is cut out of the film.
                if paused.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                    let p = Instant::now();
                    std::thread::sleep(Duration::from_millis(30));
                    held += p.elapsed();
                    continue;
                }
                let last = stop.load(Ordering::SeqCst);
                gdi::BitBlt(mem, 0, 0, w, h, screen, x, y, gdi::SRCCOPY | gdi::CAPTUREBLT);
                crate::capture::draw_cursor(mem, x, y);
                gdi::GdiFlush();
                let ts = (t0.elapsed().saturating_sub(held).as_nanos() / 100) as i64;

                let buf = MFCreateMemoryBuffer(len)?;
                let mut p: *mut u8 = null_mut();
                buf.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(bits as *const u8, p, len as usize);
                buf.Unlock()?;
                buf.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buf)?;
                sample.SetSampleTime(ts)?;
                sample.SetSampleDuration(10_000_000 / FPS as i64)?;
                writer.WriteSample(stream, &sample)?;
                if last {
                    break;
                }

                // Sleep to the next frame; when the machine fell behind, skip the missed ones.
                n = n.max((t0.elapsed().as_nanos() / frame.as_nanos()) as u32) + 1;
                let next = frame * n;
                let now = t0.elapsed();
                if next > now {
                    std::thread::sleep(next - now);
                }
            }
            writer.Finalize()
        })();

        gdi::SelectObject(mem, old);
        if !dib.is_null() {
            gdi::DeleteObject(dib);
        }
        gdi::DeleteDC(mem);
        gdi::ReleaseDC(null_mut(), screen);
        res
    }
}
