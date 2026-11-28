//! Output: the cropped picture with its arrows, PNG, the clipboard, the Save dialog.

use crate::capture::Shot;
use crate::draw::{draw_mark, Mark};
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

pub struct Image {
    pub w: u32,
    pub h: u32,
    /// BGRA, top row first.
    pub px: Vec<u8>,
}

/// Cuts the rectangle (l, t, r, b) out of the shot and draws the arrows over it.
pub fn crop(shot: &Shot, l: i32, t: i32, r: i32, b: i32, arrows: &[Mark]) -> Option<Image> {
    let l = l.clamp(0, shot.w);
    let r = r.clamp(0, shot.w);
    let t = t.clamp(0, shot.h);
    let b = b.clamp(0, shot.h);
    if r <= l || b <= t {
        return None;
    }
    let (w, h) = ((r - l) as usize, (b - t) as usize);
    let mut px = vec![0u8; w * h * 4];
    let sw = shot.w as usize;
    for row in 0..h {
        let s = ((t as usize + row) * sw + l as usize) * 4;
        px[row * w * 4..(row + 1) * w * 4].copy_from_slice(&shot.px[s..s + w * 4]);
    }
    if !arrows.is_empty() {
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(&mut px, w as u32, h as u32) {
            for a in arrows {
                draw_mark(&mut pm, a, l as f32, t as f32);
            }
        }
    }
    Some(Image { w: w as u32, h: h as u32, px })
}

/// Lossless PNG (RGB, 8 bits per channel).
pub fn encode_png(img: &Image) -> Option<Vec<u8>> {
    let mut rgb = Vec::with_capacity(img.w as usize * img.h as usize * 3);
    for p in img.px.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        // (lossless either way; the fast setting saves a 4K picture several times quicker for a
        // slightly larger file)
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

pub fn copy_to_clipboard(owner: HWND, img: &Image) -> bool {
    unsafe {
        let (w, h) = (img.w as usize, img.h as usize);
        let stride = (w * 3 + 3) & !3;
        let size = size_of::<BITMAPINFOHEADER>() + stride * h;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, size);
        if hmem.is_null() {
            return false;
        }
        let p = GlobalLock(hmem) as *mut u8;
        if p.is_null() {
            GlobalFree(hmem);
            return false;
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

        if OpenClipboard(owner) == 0 {
            GlobalFree(hmem);
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(8 /* CF_DIB */, hmem).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(hmem);
        }
        ok
    }
}

/// "Screenshot 7.png": one more than the highest number already used in the folder by files
/// named "<prefix> <number>" (whatever their extension), starting from 1.
pub fn numbered(dir: &std::path::Path, prefix: &str, ext: &str) -> String {
    let want = prefix.to_lowercase() + " ";
    let mut top = 0u32;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
            if let Some(n) = stem.strip_prefix(&want).and_then(|n| n.trim().parse::<u32>().ok()) {
                top = top.max(n);
            }
        }
    }
    format!("{} {}.{}", prefix, top + 1, ext)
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

fn chosen(dir: &str) -> Option<PathBuf> {
    if dir.is_empty() {
        return None;
    }
    let p = PathBuf::from(dir);
    std::fs::create_dir_all(&p).ok().map(|_| p)
}

/// Where screenshots go: the folder chosen in the panel, or Pictures\Skyshot.
pub fn pictures_dir() -> PathBuf {
    chosen(&crate::config::get().shots_dir).unwrap_or_else(|| known_dir(&FOLDERID_Pictures, "Pictures"))
}

/// Where recordings go: the folder chosen in the panel, or Videos\Skyshot.
pub fn videos_dir() -> PathBuf {
    chosen(&crate::config::get().videos_dir).unwrap_or_else(|| known_dir(&FOLDERID_Videos, "Videos"))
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

