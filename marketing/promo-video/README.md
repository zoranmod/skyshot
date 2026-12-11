# Skyshot 2.4.0 release films

Open `index.html` locally to play the 60-second landscape and 46.8-second portrait edits. Both run at 60 fps. The finished MP4s, silent masters and stereo WAV scores are in `out/`. Posters are in `posters/`. The release report contains the chapter timings and beat table.

## Rebuild on Windows

Use the application checkout at `7c3eac2`, Rust, Python with Pillow, Node, FFmpeg and ffprobe. Build the binary with `cargo build --release --locked` at the repository root. The renderer uses Segoe UI, Georgia, Cascadia Mono and the standard Windows cursor resources. The two app-specific cursor bitmaps and hotspots are included.

From this directory run:

```sh
node render.mjs
```

The renderer creates a fictional 2560 × 1600 chart and runs the app with an isolated config for each take. The five overlay recordings use `--selftest-film` at 200% and 60 fps. Each window selftest receives its own exact-size crop as the backdrop. The desktop and folder examples use full classic context menus drawn off-screen with Windows theming and the executable’s feather icon. Native film logs supply the pointer positions and release times for these illustrative OS scenes. They use the Windows Arrow cursor. All five capture takes and all window fixtures use `menu_labels: false`. Every input is local.

## Recut from the delivered sources

The delivery ZIP contains `out/recordings/{one,two,bar,size60,size140}.mkv`, five lossless RGB recordings of the original app pixels, and the chart and native window stills in `out/.native/`. To restore one sequence, create `out/.native/one` and run:

```sh
ffmpeg -i out/recordings/one.mkv -start_number 0 out/.native/one/frame-%05d.png
```

Repeat with the other four take names. The companion SHA-256 files cover the complete decoded RGB24 pixel stream in frame order. Run `python source_reels.py` after recording to rebuild and verify all five lossless reels. The CSVs in `recording-logs/` contain Skyshot's actual inputs and pointer hotspots in screen coordinates.

`edit.json` supplies the source ranges, captions, event labels and tempo. Each range includes the first frame and excludes the last. The edit preserves native frame order and speed within each shot. Camera moves crop the source and the compositor attaches the matching Windows or app cursor to its logged hotspot. Static window snapshots cut directly between states.

```sh
python film.py
node music.mjs --mix
node check.mjs
node proof/delivery.mjs
node proof/music.mjs
node --test timeline.test.mjs
python pictures.py
python ../../packaging/msix/store-pictures.py ../.. ../../packaging/msix/store-pictures
```

`CUES.csv` is derived from the recorded events for each cut. Bar and beat start at 1. Edit and source frame numbers start at 0. The stereo score is synthesized at 44.1 kHz and accented at those absolute edit times. The delivery proof decodes the finished mixes, checks the audio and picture streams, and extracts the posters from the silent masters.

The music proof compares every PCM sample with the synthesized score, then measures local waveform alignment against the decoded AAC around every cue. In 4/4 at 100 BPM, each quarter note is 36 video frames or 26,460 audio samples.
