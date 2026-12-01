# Skyshot 1.11.0 promo

The feather, the Lowwater Sound atlas and all the windows are painted by `draw(t)` on a local HTML canvas. Frame zero is the first displayed frame. The selected feature edit runs 52 seconds in landscape and 36 seconds in portrait.

## Watching the edit

Open `out/skyshot-16x9.mp4` or `out/skyshot-9x16.mp4` for the picture with music. The matching `-silent.mp4` files are the picture masters. The JPG contact sheets give one frame per scene, with the frame number printed under it. The PNGs in `out/frames-wide` and `out/frames-tall` include the scene openings, holds, exits and the action on each cue.

| Scene | Landscape | Portrait | Picture |
|---|---|---|---|
| Drag and copy | 0–5 s | 0–4 s | PrtSc brings up the guides. A Ctrl-drag copies the chart on release, and the corner thumbnail appears. The first copy lands at 2.0 s wide and 1.5 s tall. |
| Quick captures | 5–11 s | 4–8 s | A new tide reading appears. Alt+Shift+PrtSc copies that same region with its updated pixels. Alt+PrtSc copies the front window, including its title and frame. |
| Pin and resize | 11–17 s | 8–12 s | Hover the corner thumbnail, click to pin, then drag the top-left corner while the bottom-right corner stays anchored. A different document comes forward beneath it. |
| Markup | 17–29 s | 12–20 s | Trace the route with a bent arrow, circle the bank, highlight a line, place a callout and step, pixelate text, spotlight the route and magnify a sounding. A context menu glides into view. |
| Clipboard history | 29–35 s | 20–24 s | The tray opens on Clipboard history. The first row’s own pin turns blue and the row says “Pinned”. |
| Scrolling capture | 35–40 s | 24–27 s | The chart, tide levels and depth profile join into one continuous field guide. |
| Devices | 40–47 s | 27–32 s | Pair a Windows PC and a Mac using a six-digit code. Paste text, then copy a marked screenshot in Skyshot on Windows and paste the same image on the Mac. |
| End | 47–52 s | 32–36 s | Feather, project name, supported platforms and repository. |

## Rebuild on Windows 11

Use Node 22 or newer, local Segoe UI Variable and Cascadia Mono fonts, Chromium or Edge, FFmpeg with libx264 and FFprobe. The player and renderer use Node built-ins and their own files. Set `PROMO_CHROMIUM`, `PROMO_FFMPEG` or `PROMO_FFPROBE` to absolute executable paths to override discovery. Run in this folder.

```powershell
node --test timeline.test.mjs
node render.mjs --frames
node render.mjs
node check.mjs
node music.mjs --mix
node proof/delivery.mjs
```

`node render.mjs --preview` prints the local player URL. The aspect-ratio selector and seek bar work in the player. To redraw individual controls use, for example, `node render.mjs --frames --wide --at=60,825,1350,1380`. The master render uses a headless DevTools pipe, rejects unexpected requests, and encodes progressive H.264, 30 fps, 4:2:0, BT.709 with faststart. The check fully decodes each silent file, checks the single video stream, resolution, duration and frame count, and enforces the 15,000,000-byte ceiling.

## Score and frame numbers

At 120 BPM, a beat is 15 frames and a four-beat bar is 60 frames. The selected edits are 26 and 18 bars. `timeline.mjs` exports `BPM`, `FPS`, `BEAT`, `BAR`, `EVENTS`, `cuts` and `eventFrames(cut)`. `cuts.wide.starts` and `cuts.tall.starts` give absolute scene-cut frames. `CUES.csv` lists all 34 picture and sound events in order, with both absolute frame numbers. The Devices screenshot copy/paste land at **1350/1380 wide** and **915/945 tall** in this edit.

The original `music.mjs` is included byte for byte from v1.11.0. Its instruments already cover the new shutter, click, press, brush, switch, pair and confirmation events. It derives the score sections and effects from the revised timeline. `--mix` copies the H.264 picture and adds stereo AAC. `proof/delivery.mjs` fully decodes each mix and compares the encoded video payload with its silent master.

To produce the 48 s / 32 s alternative from `PLAN.md`, set `SELECTED_EDIT` in `timeline.mjs` to `compact` and rerun the rebuild commands. The tests validate both presets. Use fresh output folders for new control sets if you want the exact file count for another edit.

## Poster proposals

| Site destination | Master frame | Time | What is visible |
|---|---:|---:|---|
| site/assets/video-wide.webp | 825 | 27.50 s | The magnifier has settled over the annotated chart. The tool families, callout and feather are visible. |
| site/assets/video-tall.webp | 60 | 2.00 s | The first drag has finished. The corner thumbnail shows the copy, below the large “Drag. Copied.” headline. |

The proposals are in `posters/` at native resolution. Both come from their encoded masters.

## UI references and reproducibility

`compare/` contains 17 side-by-side PNGs. The left image in each pair is the Windows v1.11.0 selftest. The right is the independent Canvas paint of the same state. The eight family sheets repeat the two toolbar rows below the full capture for closer inspection. Windows rasterizes its own glyphs and glass. The Canvas version uses its font engine and a simulated glass backdrop.

The source tag is `v1.11.0`, commit `d376bb8c36cfdd6b798773500c70e31d98fd3637`. `surfaces.mjs` contains vector drawing commands, UI strings and icon paths obtained from the tagged drawing code. It is required by the page. It contains no screenshot pixels. The same drawing functions build the proofs and the footage. `draw.mjs` generates the map, windows, text, cursor, pinned image and magnification. All phone and desktop stages are separately composed in design pixels.

For the optional proof rebuild, also install Python with Pillow and the Windows Rust toolchain used for Skyshot. Run the following in this folder with access to a read-only checkout containing the tag.

```powershell
node render.mjs --fixtures --wide
python proof/prepare.py 'C:\path\to\Skyshot'
cargo build --release --offline --manifest-path out/.work/native/Cargo.toml
python proof/native.py
node render.mjs --proofs --wide
python proof/sheets.py --compare --contact
```

`prepare.py` reads the tagged sources into a disposable directory under `out`. In that copy, the screen input supplies the fictional chart or a flat backdrop, the overlay selftest composes into memory, and the selftest inputs provide the sample clipboard entries and pairing code. The geometry, native icons and UI renderers still execute. Each native run uses `SKYSHOT_TESTS=1`, a separate initially empty `SKYSHOT_CONFIG_DIR`, the dark theme and scale 1. The build and proof capture are optional for playing or rendering the delivered video.
