# Skyshot

Fast screenshots and screen recording for Windows 10 and 11, in one small program (about 1 MB)
that sits in the tray. Press Print Screen, drag over what you want, mark it up, and copy or save.

Free and open source (GPL-3.0). No account, no upload, nothing leaves your PC.

## Install

Download **Skyshot-Setup.exe** from the [latest release](https://github.com/zoranmod/skyshot/releases/latest)
and open it. It installs into Program Files, adds a Start menu entry and starts with Windows.

Windows may show a blue "Windows protected your PC" notice, because the program is not signed
with a paid certificate. Choose **More info**, then **Run anyway**.

Prefer not to install? `skyshot.exe` from the same release runs as it is, from any folder.

To remove it: Settings > Apps > Installed apps > Skyshot > Uninstall, or **Uninstall** in
Skyshot's tray panel. Your screenshots and recordings stay where they are.

If another screenshot tool (Lightshot, for example) already uses Print Screen, close it first or
give Skyshot other shortcuts in its tray panel.

## What it does

| | |
|---|---|
| **Capture an area** | Print Screen, then drag. A click without dragging takes the window under the mouse. |
| **Mark it up** | Arrow, rectangle, text, numbered steps (1, 2, 3...) and blur. A slider (or the mouse wheel) sets the size, a palette the colour. Anything already placed can be selected, moved, reshaped, recoloured or deleted, and it all travels with the frame when you move it. |
| **Copy or save** | Ctrl+C copies, Ctrl+S saves a lossless PNG as `Screenshot 1.png`, `Screenshot 2.png`, ... in your folder. |
| **Full screen** | Shift+Print Screen saves the whole screen straight to your folder. |
| **Whole page** | Scrolling capture (Ctrl+L): select the visible part of a page and Skyshot scrolls it to the end and joins it into one tall picture. Esc stops early. |
| **Record video** | Ctrl+Print Screen, then drag: recording starts at once. MP4 (H.264, 30 fps) with pause and stop, or an animated GIF. |
| **Tray panel** | Right-click the feather: shortcuts (click one to change it), where files go, starting with Windows, and the theme: Dark, Light or OLED. |

### Shortcuts

| Keys | |
|---|---|
| Print Screen | Capture an area |
| Shift+Print Screen | Full screen to a file |
| Ctrl+Print Screen | Record video |
| Ctrl+C, Enter | Copy |
| Ctrl+S | Save |
| Ctrl+R / Ctrl+G | Record MP4 / GIF |
| Ctrl+L | Scrolling capture of a whole page |
| Ctrl+A | Select the full screen |
| Ctrl+Z / Delete | Undo / delete the selected mark |
| Esc | Close |

The three global shortcuts can be changed in the tray panel.

## Build from source

Needs [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
cargo build --release
```

The result is `target\release\skyshot.exe`. Copied under the name `Skyshot-Setup.exe`, the same
file offers to install itself when opened.

## How it is made

Rust, with no UI toolkit: every surface is drawn with [tiny-skia](https://github.com/linebender/tiny-skia)
and shown with plain Win32. The look follows [Skyfold](https://github.com/zoranmod/skyfold).

- `src/overlay.rs`: the capture overlay, its tools and toolbar
- `src/flyout.rs`: the tray panel
- `src/rec.rs`: recording to MP4 (Media Foundation) and GIF
- `src/scroll.rs`: scrolling capture of a whole page
- `src/toast.rs`: the small on-screen notes
- `src/setup.rs`: installing into Program Files and removing again
- `src/glass.rs`, `src/draw.rs`, `src/text.rs`, `src/icon.rs`: the material, shapes, text and icon

## Licence

[GPL-3.0-or-later](LICENSE).
