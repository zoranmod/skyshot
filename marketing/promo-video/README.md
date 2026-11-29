# Skyshot promo video

Two silent picture masters for the Skyshot website. The same fictional chart of Lowwater Sound appears on the desktop, in the marked capture, in clipboard history, and on the receiving Mac. The map, text, thumbnails, desktop, windows and pointer are all painted on canvas. `draw(t)` takes seconds and snaps to the nearest output frame.

| File | Purpose |
| --- | --- |
| `timeline.mjs` | Scene and cue timing for both edits, easing functions and a frame lookup |
| `draw.mjs` | All artwork, native UI redraws, camera positions and pointer choreography |
| `index.html` | Local player with play, pause, seek and an aspect-ratio selector |
| `render.mjs` | Loopback HTTP server, headless Chromium over a DevTools pipe, frame export and FFmpeg encoding |
| `check.mjs` | Verifies both required masters, their silent streams, MP4 box order, codec, frame count, frame rate, dimensions, duration, file size and full decode |
| `timeline.test.mjs` | Checks the musical grid, every cut, each picture/sound cue and seeking at the endpoints |
| `out/` | Ignored folder for the masters, scene control PNGs and contact sheets |

## Scenes

| Scene | 16:9 | 9:16 | Picture |
| --- | --- | --- | --- |
| hook | 0–6 s | 0–4 s | Print Screen dims the illustrated survey desk. Dashed guides track the pointer until the drag sets the capture area. |
| markup | 6–13 s | 4–9 s | The glass toolbar arrives under the selection. An arrow, rectangle, numbered step and blur precede Copy and the confirmation note. |
| scroll | 13–19 s | 9–13 s | A chart, tide levels and a depth profile scroll through the foreground window. The matching sections join into a single tall image alongside it. |
| record | 19–25 s | 13–17 s | An area is selected. A sounding moves while the recording clock runs. Stop produces `Recording 1.mp4`. |
| pdf-history | 25–31 s | 17–21 s | The PDF toolbar action saves the marked image as a single page. Clipboard history opens with text and image entries. A click copies an earlier image. |
| devices | 31–38 s | 21–26 s | A PC displays a six-digit code and a Mac enters it. Copied text travels first, then the same marked image. |
| polish | 38–43 s | 26–29 s | The slim tray panel opens Settings. Capture changes to General, then Dark gives way to Light and OLED. |
| end | 43–48 s | 29–32 s | The original feather, product name, supported platforms, open-source line and repository address. |

The overlay follows the tool groups, five swatches, slider, outline and eight handles in `src/ui/overlay.rs`. The panels use the design units and labels in `panel.rs`, `settings.rs`, `history.rs`, `devices.rs`, `note.rs` and `recpill.rs`. The two feather paths and the three gradient stops come from `src/icon.rs`. The fictional chart and all other artwork live in this folder. It can be copied into `marketing/promo-video/` as a unit.

## Make it

Render on Windows 11 with the system Segoe UI Variable and Cascadia Mono fonts, Node 22+, a Chromium browser, FFmpeg with libx264 and FFprobe. The scripts use Node built-ins. Run the following commands from this folder.

```powershell
node --test timeline.test.mjs
node render.mjs --preview
# Stop the player server with Ctrl+C before running the commands below.
node render.mjs --frames
node render.mjs
node check.mjs
```

`--frames` writes lossless PNGs from the opening, middle and close of all eight scenes and from shortly after each cue. It also seeks away and back and compares PNG bytes. For a specific shot, run `node render.mjs --frames --wide --at=305,545`. Either render mode accepts `--wide` or `--tall`. The two masters are `out/skyshot-16x9-silent.mp4` and `out/skyshot-9x16-silent.mp4`.

The renderer looks for a locally cached Chromium headless shell or installed Edge, and for the WinGet Gyan FFmpeg build. Set `PROMO_CHROMIUM`, `PROMO_FFMPEG` and, if necessary, `PROMO_FFPROBE` to override the executable paths. The checker also accepts FFmpeg and FFprobe on PATH. Use the same Chromium, Windows fonts and FFmpeg versions for byte-identical re-encodes.

The local server serves only `index.html`, `draw.mjs` and `timeline.mjs`. The renderer fails on unexpected page requests, blocked resources or script errors. On a host that isolates loopback connections, `--offline` feeds the same three responses to Chromium over DevTools. The managed Windows host selects this transport automatically.

## Verified picture masters

| File | Frames | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| `skyshot-16x9-silent.mp4` | 1,440 | 5,858,935 | `9da3de26ca76bb70eafa5c235f1ba3e107f8571aacdcb8e927fc958870cc1ef0` |
| `skyshot-9x16-silent.mp4` | 960 | 4,726,841 | `83328ccfc65806aea903875803293bacbbcc1d2e1e44d09d815aaf65b8a99b11` |

Both final encodes repeated byte for byte on Windows with Node 24.22.3, Chromium headless shell 149.0.7827.55 and FFmpeg 9.1. The encoder uses one libx264 thread to make rate control repeatable. All 110 control PNGs also matched across fresh browser processes. The local player's seek, play, pause, replay and format switch passed a browser check. The two JPG contact sheets in `out/` show frames decoded from the delivered MP4s.

## Sound handoff

Both cuts use **120 BPM**, **30 fps**, **15 frames per beat** and **60 frames per 4/4 bar**. The landscape edit is 24 bars and the portrait edit is 16 bars. Some scene boundaries fall on half bars. Frame zero is the first displayed image. The second number in each timing column is elapsed seconds from the start of that master.

Import `cuts`, `FPS`, `BPM`, `BEAT`, `BAR` and `eventFrames` from `timeline.mjs`. Section starts are in `cuts.wide.starts` and `cuts.tall.starts`, in frames. Each event has a scene, unique action ID, sound kind and absolute frame. The drawing reads the same cue data. The sound mix can be added to either silent master without re-encoding the picture.

```js
import { cuts, eventFrames, FPS } from './timeline.mjs';
const cues = eventFrames(cuts.tall).map(e => ({ ...e, seconds: e.frame / FPS }));
```

| Scene | Action | Sound kind | 16:9 frame / seconds | 9:16 frame / seconds |
| --- | --- | --- | ---: | ---: |
| hook | `print-screen` | `key` | 45 / 1.50 | 30 / 1.00 |
| hook | `drag-start` | `press` | 90 / 3.00 | 60 / 2.00 |
| hook | `area-set` | `shutter` | 150 / 5.00 | 105 / 3.50 |
| markup | `arrow` | `stroke` | 210 / 7.00 | 135 / 4.50 |
| markup | `rectangle` | `stroke` | 240 / 8.00 | 165 / 5.50 |
| markup | `step` | `tap` | 270 / 9.00 | 180 / 6.00 |
| markup | `blur` | `brush` | 300 / 10.00 | 210 / 7.00 |
| markup | `copy` | `click` | 345 / 11.50 | 240 / 8.00 |
| markup | `copied` | `confirm` | 360 / 12.00 | 255 / 8.50 |
| scroll | `scroll-start` | `click` | 405 / 13.50 | 285 / 9.50 |
| scroll | `seam-one` | `stitch` | 450 / 15.00 | 315 / 10.50 |
| scroll | `seam-two` | `stitch` | 495 / 16.50 | 345 / 11.50 |
| scroll | `page-saved` | `confirm` | 540 / 18.00 | 375 / 12.50 |
| record | `record-start` | `record` | 615 / 20.50 | 420 / 14.00 |
| record | `record-stop` | `stop` | 705 / 23.50 | 480 / 16.00 |
| record | `mp4-saved` | `confirm` | 720 / 24.00 | 495 / 16.50 |
| pdf-history | `pdf` | `click` | 780 / 26.00 | 525 / 17.50 |
| pdf-history | `pdf-saved` | `confirm` | 795 / 26.50 | 540 / 18.00 |
| pdf-history | `history-open` | `open` | 840 / 28.00 | 570 / 19.00 |
| pdf-history | `history-pick` | `click` | 900 / 30.00 | 615 / 20.50 |
| devices | `code` | `key` | 960 / 32.00 | 645 / 21.50 |
| devices | `paired` | `pair` | 1005 / 33.50 | 675 / 22.50 |
| devices | `copy-text` | `copy` | 1020 / 34.00 | 690 / 23.00 |
| devices | `paste-text` | `paste` | 1050 / 35.00 | 705 / 23.50 |
| devices | `copy-image` | `shutter` | 1080 / 36.00 | 735 / 24.50 |
| devices | `paste-image` | `paste` | 1110 / 37.00 | 765 / 25.50 |
| polish | `settings` | `open` | 1170 / 39.00 | 795 / 26.50 |
| polish | `general` | `tab` | 1200 / 40.00 | 810 / 27.00 |
| polish | `light` | `switch` | 1230 / 41.00 | 825 / 27.50 |
| polish | `oled` | `switch` | 1260 / 42.00 | 855 / 28.50 |
| end | `feather` | `resolve` | 1305 / 43.50 | 885 / 29.50 |

## Music and sound

`music.mjs` makes the music and the sound on every cue in code (120 BPM, Am F C G, resolving on C;
no samples). It carries its own copy of the scene starts and the cue table above.

```powershell
node music.mjs          # out/skyshot-16x9.wav and out/skyshot-9x16.wav
node music.mjs --mix    # also out/skyshot-16x9.mp4 and out/skyshot-9x16.mp4: the silent masters with the sound
```

The mix copies the picture as it is and brings the sound to -16 LUFS. The website's copies are
`site/video/skyshot-16x9.mp4` and `site/video/skyshot-9x16.mp4`.

Not here yet: the picture's own sources (`timeline.mjs`, `draw.mjs`, `index.html`, `render.mjs`,
`check.mjs`, `timeline.test.mjs`). Until they are copied into this folder, only the silent masters
in `out/` (not kept in Git) can be remixed, not re-rendered.
