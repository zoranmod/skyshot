//! Output on Windows: the clipboard, the known folders, the folder picker.

use crate::output::Image;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath};

// Observe only attempts made by this test. Another application copying
// something must neither fail a test nor have its clipboard replaced.
#[cfg(test)]
thread_local! {
    static WRITES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// How many of the next tries to open the clipboard find it held by another program.
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A test: another program holds the clipboard for this many tries.
#[cfg(test)]
pub fn test_held(tries: u32) {
    HELD.set(tries);
}

#[cfg(test)]
pub fn test_writes() -> u32 {
    WRITES.get()
}

/// In a test, what a write to the clipboard came to instead of one: its number, or None when
/// the clipboard stayed held.
#[inline]
pub(super) fn test_write() -> Option<Option<u32>> {
    #[cfg(test)]
    {
        let open = super::clip::tried(|| {
            let held = HELD.get();
            HELD.set(held.saturating_sub(1));
            held == 0
        });
        if !open {
            return Some(None);
        }
        let seq = test_writes().wrapping_add(1);
        WRITES.set(seq);
        Some(Some(seq))
    }
    #[cfg(not(test))]
    { None }
}

pub fn copy_to_clipboard(owner: HWND, img: &Image) -> bool {
    copy_with_png(owner, img, None)
}

/// A block of memory for the clipboard holding these bytes.
pub(crate) unsafe fn global(bytes: &[u8]) -> windows_sys::Win32::Foundation::HGLOBAL {
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if hmem.is_null() {
        return null_mut();
    }
    let p = GlobalLock(hmem) as *mut u8;
    if p.is_null() {
        GlobalFree(hmem);
        return null_mut();
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    GlobalUnlock(hmem);
    hmem
}

/// The picture as a plain bitmap for the clipboard (what every program can paste); null when
/// it is too large for one.
pub(crate) unsafe fn dib(img: &Image) -> windows_sys::Win32::Foundation::HGLOBAL {
        let (w, h) = (img.w as usize, img.h as usize);
        let stride = (w * 3 + 3) & !3;
        // (the bitmap's own size field is 32 bits)
        if stride.saturating_mul(h) > 3_500_000_000 {
            return null_mut();
        }
        let size = size_of::<BITMAPINFOHEADER>() + stride * h;
        // (zeroed: each row ends with up to three bytes of padding that nothing else writes)
        let hmem = GlobalAlloc(GMEM_MOVEABLE | 0x0040 /* GMEM_ZEROINIT */, size);
        if hmem.is_null() {
            return null_mut();
        }
        let p = GlobalLock(hmem) as *mut u8;
        if p.is_null() {
            GlobalFree(hmem);
            return null_mut();
        }
        let mut hdr: BITMAPINFOHEADER = zeroed();
        hdr.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        hdr.biWidth = w as i32;
        hdr.biHeight = h as i32;
        hdr.biPlanes = 1;
        hdr.biBitCount = 24;
        hdr.biSizeImage = (stride * h) as u32;
        std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, p, hdr.biSize as usize);
        let body = std::slice::from_raw_parts_mut(p.add(hdr.biSize as usize), stride * h);
        for row in 0..h {
            let src = &img.px[(h - 1 - row) * w * 4..(h - row) * w * 4];
            let dst = &mut body[row * stride..row * stride + stride];
            for (d, s) in dst.as_chunks_mut::<3>().0.iter_mut().zip(src.chunks_exact(4)) {
                d.copy_from_slice(&s[..3]);
            }
        }
        GlobalUnlock(hmem);
        hmem
}

/// Puts the picture on the clipboard as a bitmap and, when given, as the PNG already packed
/// from it (programs that understand PNG take that, and a very tall page that is too large for
/// a bitmap is still there for them).
pub fn copy_with_png(owner: HWND, img: &Image, png: Option<&[u8]>) -> bool {
    copy_marked(owner, img, png, false).is_some()
}

/// The same; `keep_here` marks it as not to be taken on by Windows' cloud clipboard (what came
/// from the group stays with the group). Everything is made ready before the clipboard is
/// touched: if the mark cannot be made, what is on the clipboard stays as it is. The mark goes
/// on in the same opening as the picture, so the picture is never there without it.
/// Returns the clipboard's sequence number as this write left it, read while the clipboard is
/// still held (so that it is this write's own, and no other program's that follows it); None
/// when nothing was put there.
pub fn copy_marked(owner: HWND, img: &Image, png: Option<&[u8]>, keep_here: bool) -> Option<u32> {
    if let Some(wrote) = test_write() {
        return wrote;
    }
    unsafe {
        let bitmap = dib(img);
        let packed = png.map(|p| global(p)).unwrap_or(null_mut());
        let no = if keep_here { global(&0u32.to_le_bytes()) } else { null_mut() };
        let free = |ms: &[*mut core::ffi::c_void]| {
            for m in ms {
                if !m.is_null() {
                    GlobalFree(*m);
                }
            }
        };
        if (bitmap.is_null() && packed.is_null()) || (keep_here && no.is_null()) || !super::clip::open(owner) {
            free(&[no, bitmap, packed]);
            return None;
        }
        EmptyClipboard();
        if keep_here {
            let name: Vec<u16> = "CanUploadToCloudClipboard\0".encode_utf16().collect();
            if SetClipboardData(RegisterClipboardFormatW(name.as_ptr()), no).is_null() {
                free(&[no, bitmap, packed]);
                CloseClipboard();
                return None;
            }
        }
        let mut ok = false;
        if !bitmap.is_null() {
            if SetClipboardData(8 /* CF_DIB */, bitmap).is_null() {
                GlobalFree(bitmap);
            } else {
                ok = true;
            }
        }
        if !packed.is_null() {
            let name: Vec<u16> = "PNG\0".encode_utf16().collect();
            if SetClipboardData(RegisterClipboardFormatW(name.as_ptr()), packed).is_null() {
                GlobalFree(packed);
            } else {
                ok = true;
            }
        }
        if keep_here && !ok {
            // (the mark alone is not left behind)
            EmptyClipboard();
        }
        let seq = windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber();
        CloseClipboard();
        ok.then_some(seq)
    }
}

fn known_dir(id: &GUID, fallback: &str) -> PathBuf {
    let mut base = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(fallback);
    unsafe {
        let mut p: *mut u16 = null_mut();
        if SHGetKnownFolderPath(id, 0, null_mut(), &mut p) == 0 && !p.is_null() {
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            base = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
        }
        if !p.is_null() {
            CoTaskMemFree(p as *const _);
        }
    }
    let dir = base.join("Skyshot");
    let _ = std::fs::create_dir_all(&dir);
    dir
}


/// Skyshot's own folder in Pictures, or in Videos for recordings.
pub fn default_dir(videos: bool) -> PathBuf {
    if videos {
        known_dir(&FOLDERID_Videos, "Videos")
    } else {
        known_dir(&FOLDERID_Pictures, "Pictures")
    }
}

/// Windows' save dialog, opened in `dir` with `name` filled in. `owner` is the window it
/// belongs to (0 for none).
pub fn save_dialog(dir: &std::path::Path, name: &str, ext: &str, owner: isize) -> crate::output::Saved {
    answer(save_dialog_inner(dir, name, ext, owner), super::quitting())
}

/// What the dialog came to. (As Skyshot quits the dialog goes as if it was cancelled: nobody
/// did, and a recording that waits for it is not thrown away.)
fn answer(came: windows::core::Result<Option<PathBuf>>, quitting: bool) -> crate::output::Saved {
    use crate::output::Saved;
    match came {
        Ok(Some(p)) => Saved::To(p),
        // (HRESULT_FROM_WIN32(ERROR_CANCELLED): the user chose Cancel)
        Err(e) if e.code().0 as u32 == 0x8007_04C7 && !quitting => Saved::Cancelled,
        _ => Saved::Failed,
    }
}

fn save_dialog_inner(dir: &std::path::Path, name: &str, ext: &str, owner: isize) -> windows::core::Result<Option<PathBuf>> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::HWND as Hwnd;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree as Free, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let opts = dlg.GetOptions()?;
        dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
        let kind = HSTRING::from(match ext {
            "png" => "PNG picture",
            "jpg" => "JPEG picture",
            "pdf" => "PDF document",
            "gif" => "GIF animation",
            _ => "MP4 video",
        });
        let pattern = HSTRING::from(format!("*.{ext}"));
        let _ = dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }]);
        let _ = dlg.SetDefaultExtension(&HSTRING::from(ext));
        let _ = dlg.SetFileName(&HSTRING::from(name));
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
            let _ = dlg.SetFolder(&item);
        }
        dlg.Show(Hwnd(owner as *mut _))?;
        let item = dlg.GetResult()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().ok();
        Free(Some(p.0 as *const _));
        Ok(s.map(PathBuf::from))
    }
}

/// A program of Windows itself, by its full path in the system folder: never looked up by
/// name, which would try the folder this exe runs from first (an installer runs from
/// Downloads, and its elevated half must not start a program someone put there).
pub fn system_tool(name: &str) -> PathBuf {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let dir = if n > 0 && n < buf.len() { PathBuf::from(String::from_utf16_lossy(&buf[..n])) } else { PathBuf::from("C:\\Windows\\System32") };
    dir.join(name)
}

/// The Windows folder (where explorer.exe is), by the system's word.
pub fn windows_dir() -> PathBuf {
    use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
    let mut buf = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    } else {
        PathBuf::from("C:\\Windows")
    }
}

/// Windows' folder picker, opened at `start`.
pub fn pick_folder(title: &str, start: &std::path::Path) -> Option<PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree as Free, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::*;
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dlg.SetTitle(&HSTRING::from(title));
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start.as_os_str()), None) {
            let _ = dlg.SetFolder(&item);
        }
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        Free(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

#[test]
fn a_test_observes_its_own_copies_without_opening_the_clipboard() {
    let before = test_writes();
    let img = Image { w: 1, h: 1, px: vec![0, 0, 0, 255] };
    assert!(copy_to_clipboard(null_mut(), &img));
    assert_eq!(test_writes(), before + 1);
    assert!(copy_with_png(null_mut(), &img, Some(&[1])));
    assert_eq!(test_writes(), before + 2);
}

/// Another program that reads the clipboard at that moment does not lose a picture:
/// a few tries, as for text. One that never lets go is said so, in well under a second.
#[test]
fn a_clipboard_held_for_a_moment_still_takes_the_picture() {
    let img = Image { w: 1, h: 1, px: vec![0, 0, 0, 255] };
    let before = test_writes();
    test_held(3);
    assert!(copy_to_clipboard(null_mut(), &img), "given up at once");
    test_held(3);
    assert!(copy_with_png(null_mut(), &img, Some(&[1])));
    assert_eq!(test_writes(), before + 2);
    test_held(u32::MAX);
    let t = std::time::Instant::now();
    assert!(!copy_to_clipboard(null_mut(), &img));
    assert!(t.elapsed().as_millis() < 1000, "held up for {:?}", t.elapsed());
    test_held(0);
    assert_eq!(test_writes(), before + 2);
}

/// The save dialog that goes because Skyshot quits is not a Cancel: a recording waiting for it
/// was deleted.
#[test]
fn a_save_dialog_gone_with_skyshot_is_not_cancelled() {
    use crate::output::Saved;
    let cancelled = || Err(windows::core::HRESULT(0x8007_04C7_u32 as i32).into());
    assert!(matches!(answer(cancelled(), false), Saved::Cancelled));
    assert!(matches!(answer(cancelled(), true), Saved::Failed));
    assert!(matches!(answer(Ok(Some("a.mp4".into())), true), Saved::To(_)));
}
