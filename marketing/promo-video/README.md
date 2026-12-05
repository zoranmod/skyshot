# Skyshot · second website edit

The selected edit runs 57 seconds in landscape and 40 seconds in portrait. Each frame is drawn on a local HTML canvas at 30 fps. The fictional Lowwater Sound survey, motion, pointers and file transfers are functions of the frame number.

| Scene | Wide | Tall | Picture |
|---|---|---|---|
| Drag and copy | 0–5 s | 0–4 s | Ctrl-drag a region and release to copy. |
| Hide private details | 5–15 s | 4–11 s | Mark the fictional survey, then activate the crossed-eye button beside Undo. Four fields blur together. |
| Print | 15–24 s | 11–17 s | Ctrl+P opens the same redacted survey in the print window. Choose Portrait, switch to Black and white, then Print. |
| Drag a PDF | 24–28 s | 17–20 s | The saved PDF travels from the corner card into a draft attachment. |
| Trim a recording | 28–37 s | 20–26 s | Open Trim on the recording card. Move both handles on Lowwater.gif, play the part kept and choose Save trimmed. |
| Clipboard history | 37–40 s | 26–28 s | Pin an individual clipboard entry. |
| Scrolling capture | 40–43 s | 28–30 s | The field guide stitches into a single picture. |
| Pin on another computer | 43–53 s | 30–36 s | Open the pinned picture's computer picker. Select Atlas Mac. Its document stays visible behind the floating picture. |
| End | 53–57 s | 36–40 s | Project feather, platforms and address. |

## Picture and sound

Run these commands in this folder using Node 22+, installed Segoe UI Variable and Cascadia Mono fonts, Chromium or Edge, FFmpeg and FFprobe. No npm dependencies are needed. The player serves its own files. The comparison images are for review only.

```powershell
node --test timeline.test.mjs
node render.mjs --frames
node render.mjs
node check.mjs
node music.mjs --mix
node proof/delivery.mjs
```

`out/skyshot-16x9.mp4` and `out/skyshot-9x16.mp4` include music. Files ending in `-silent.mp4` are the picture masters. `node render.mjs --preview` serves the seekable local player. Executable overrides are `PROMO_CHROMIUM`, `PROMO_FFMPEG` and `PROMO_FFPROBE`.

At 120 BPM each beat is exactly 15 frames and each bar is 60 frames. `timeline.mjs` exports the scene starts, cuts, EVENTS and zero-based eventFrames. `CUES.csv` gives every sound event for both cuts. The score uses the original instruments and sound effects. Section entry and ending cues now follow the new scene count. The final mux copies the encoded video payload.

`PLAN.md` gives both options. For the alternative set `SELECTED_EDIT='retain'` in timeline.mjs. It retains quick captures and runs 58 s / 39 s. Render to a fresh output folder to keep control sets separate. Tests cover both presets.

## Reading the proofs

`compare/` pairs each native Windows test render with its canvas redraw. In particular, compare surveyBefore/surveyAfter, printAuto/printBW, filmTrim/trim8, and pin/pick. The release selftests take the fixture pictures and an empty settings directory. Four fixed OCR bounding boxes exercise the actual private-detail matching and hiding code; the movie illustrates its result. The GIF fixture contains a moving sounding marker. Time, controls, geometry, labels and glyph paths come from the drawing code; browser and Win32 font rasterization and simulated glass may differ.

The reference is the macos branch at `41ec538b83baab856a6bff43a4516a439b7af884`. The privacy button was present on that branch after the v2.1.0 tag. The version label follows the application's manifest. Build the references from a checkout containing that commit. Python with Pillow, Cargo and locally available Rust dependencies are needed only for the optional proof rebuild.

```powershell
node render.mjs --fixtures --wide
python proof/prepare.py 'C:\path\to\Skyshot'
cargo build --offline --release --manifest-path out/.work/native/Cargo.toml
python proof/native.py
node render.mjs --proofs --wide
python proof/sheets.py --compare --contact
```

The fixture harness runs in its own copy under out/.work. Desktop and clipboard content are synthetic. Native test windows render into memory. All supplied surfaces.mjs assets are vector commands or literal UI text. The movie reconstructs picture slots from canvas art.

The opening retains the drag but shows the updated version, card controls and chapter timing. The replacement posters in posters/ are frames from the new silent masters. Copy video-wide.webp and video-tall.webp to site/assets/ when publishing.
