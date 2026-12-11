# Skyshot 2.4.0 · Release material

Both edits follow the same Merrow Sound chart from a selection to a marked copy. The wide film runs **60.00 s** (3,600 frames, 1920 × 1080). The portrait cut runs **46.80 s** (2,808 frames, 1080 × 1920). Both play at 60 fps. [Play the films](index.html).

The five raw takes contain 3,068 frames drawn by Skyshot at 200%. One ring gives way to the Arrow options. Two rings open Mark up and its tool arc. Each ring returns beside the arrow. The toolbar take continues through a hover-opened row, Recent, the loupe over the ochre M03 point, the Custom hue ring and the spectrum dot. In landscape the last stroke uses the newly mixed lime.

The ZIP includes both scored films, their silent masters, WAV scores, posters, five lossless source reels, native window stills, input and pointer logs, the site, README, ten 1920 × 1080 Store cards, Store copy and a combined binary Git patch against 7c3eac2. Store cards 9 and 10 compare the palette with Custom and the two menu sizes. Both size panels use the same camera scale.

## Chapter times

Times are seconds from the start of each cut.

| Chapter | Landscape | Portrait |
|---|---:|---:|
| Tool arc teaser | 0.00–1.20 | 0.00–1.20 |
| One ring and the first arrow | 1.20–10.80 | 1.20–9.60 |
| Two rings and Mark up | 10.80–20.40 | 9.60–18.00 |
| Toolbar, loupe and Custom | 20.40–39.60 | 18.00–34.80 |
| Three welcome choices | 39.60–43.20 | 34.80–36.60 |
| Menu settings and 60% / 140% takes | 43.20–49.80 | 36.60–41.40 |
| Classic desktop and folder menus | 49.80–54.00 | 41.40–43.80 |
| Tray and clipboard history | 54.00–55.80 | 43.80–44.40 |
| Floating pin | 55.80–57.00 | 44.40–45.00 |
| Devices | 57.00–58.80 | 45.00–46.20 |
| Closing mark | 58.80–60.00 | 46.20–46.80 |

## Changes since fb2802d

All five overlay takes were recorded again with Names on the ring off. The small labels on the rim are gone in the films, posters and promotional pictures. The hub still identifies the hovered command. The recorded pointer pauses 41 frames after the one-ring opening and 39 after the two-ring opening, 37 after each completed red arrow, 54 after sampling the chart and 45 after selecting the Custom tone. One beat lasts 36 frames (600 ms).

The welcome, Settings, history, pin and Devices captions sit above a title-free crop with a solid teal header. The desktop and folder illustrations each show the full classic menu. The native pointer track approaches the feather entry from outside the menu, the row highlights on entry and the menu closes on release. Both releases have musical cues.

The Store cards put the logo, headline and one sentence on the left and reserve a 1,216 × 988 panel on the right for the product. Headlines and sentences are read from the Store listing. The layout reserves a 53 px minimum gap between the text column and the UI. Card 10 compares the same ring at 60% and 140% with the same camera scale.

## Music and native event timing

The new score uses softer offbeat hats and limits transition sounds to chapter changes. It runs at **100 BPM in 4/4**. One beat is exactly 36 frames. Each listed input gets a synthesized hit. Downbeats carry a low accent under the transient. Menu entrances, completed ring arrows, the chart sample and the chosen tone, and both size demonstrations land on beat 1. The native log frame is mapped through the cut, then converted to the nearest PCM sample at 44.1 kHz.

Cells give **edit frame · bar.beat**. The final column is the absolute edit-event offset from its musical beat, in milliseconds, for every populated cell. A dash means the input falls outside that cut. All 30 landscape and 26 portrait placements are on the grid. The log measures the input that triggers an animation. Its visible motion continues across subsequent frames. [Full cue sheet](CUES.csv).

| Take | Input | Source frame | Landscape | Portrait | Offset (ms) |
|---|---|---:|---:|---:|---:|
| one | Start selection | 0 | 72 · 1.3 | 72 · 1.3 | 0.000 |
| one | Open one ring | 72 | 144 · 2.1 | 144 · 2.1 | 0.000 |
| one | Choose Arrow | 252 | 324 · 3.2 | 324 · 3.2 | 0.000 |
| one | Start arrow | 288 | 360 · 3.3 | 360 · 3.3 | 0.000 |
| one | Finish arrow / ring returns | 360 | 432 · 4.1 | 432 · 4.1 | 0.000 |
| one | Copy marked chart | 504 | 576 · 5.1 | — | 0.000 |
| two | Start selection | 0 | 648 · 5.3 | — | 0.000 |
| two | Open two rings | 72 | 720 · 6.1 | 576 · 5.1 | 0.000 |
| two | Choose Mark up | 144 | 792 · 6.3 | 648 · 5.3 | 0.000 |
| two | Choose Arrow | 288 | 936 · 7.3 | 792 · 6.3 | 0.000 |
| two | Start arrow | 324 | 972 · 7.4 | 828 · 6.4 | 0.000 |
| two | Finish arrow / ring returns | 360 | 1008 · 8.1 | 864 · 7.1 | 0.000 |
| two | Copy marked chart | 504 | 1152 · 9.1 | 1008 · 8.1 | 0.000 |
| bar | Start selection | 0 | 1224 · 9.3 | 1080 · 8.3 | 0.000 |
| bar | Open toolbar | 72 | 1296 · 10.1 | 1152 · 9.1 | 0.000 |
| bar | Choose Arrow variant | 252 | 1476 · 11.2 | 1332 · 10.2 | 0.000 |
| bar | Open colours | 360 | 1584 · 12.1 | 1440 · 11.1 | 0.000 |
| bar | Activate eyedropper | 432 | 1656 · 12.3 | 1512 · 11.3 | 0.000 |
| bar | Sample chart pixel | 504 | 1728 · 13.1 | 1584 · 12.1 | 0.000 |
| bar | Reopen colours | 612 | 1836 · 13.4 | 1692 · 12.4 | 0.000 |
| bar | Open Custom | 684 | 1908 · 14.2 | 1764 · 13.2 | 0.000 |
| bar | Grab hue | 756 | 1980 · 14.4 | 1836 · 13.4 | 0.000 |
| bar | Set hue | 828 | 2052 · 15.2 | 1908 · 14.2 | 0.000 |
| bar | Choose custom tone | 936 | 2160 · 16.1 | 2016 · 15.1 | 0.000 |
| bar | Draw in custom ink | 1008 | 2232 · 16.3 | — | 0.000 |
| bar | Finish coloured arrow | 1080 | 2304 · 17.1 | — | 0.000 |
| size60 | Open menu at 60% | 36 | 2736 · 20.1 | 2304 · 17.1 | 0.000 |
| size140 | Open menu at 140% | 36 | 2880 · 21.1 | 2448 · 18.1 | 0.000 |
| desktop-wide | Click Skyshot on the desktop | 72 | 3096 · 22.3 | — | 0.000 |
| folder-wide | Click Skyshot on the folder background | 72 | 3204 · 23.2 | — | 0.000 |
| desktop-tall | Click Skyshot on the desktop | 36 | — | 2520 · 18.3 | 0.000 |
| folder-tall | Click Skyshot on the folder background | 36 | — | 2592 · 19.1 | 0.000 |

## Verification and limits

Both MP4s decoded in full. The silent masters passed check.mjs for dimensions, 60 fps, frame count, duration and fast start. The delivery proof checked stereo AAC at 44.1 kHz and confirmed that muxing preserved the video packets. All seven timeline tests passed, including the native pointer-hold check. The music proof compared every stereo PCM sample to the score and cross-correlated the decoded AAC with the master at all 56 cue points. The largest measured local lag was 0.000 ms in both films. Each archived source reel decoded to the same RGB24 SHA-256 as the corresponding native PNG sequence. The seven site pictures retain their original dimensions. The ten Store cards and English captions were checked against their sources.

The moving overlay was recorded on Windows from commit `7c3eac2`. The three welcome choices, Settings, tray, history, pin and Devices use static window selftests with exact-size synthetic backdrops. The desktop and folder shots are staged off-screen using Windows menu theming, the executable icon and the registered “Skyshot” label, with the ordinary desktop and folder entries around it. Their paths and timed clicks come from four auxiliary selftest-film logs. The shell scenes use the standard Windows arrow. They illustrate the desktop installer’s entry. Explorer appearance can vary by Windows version. This production did not exercise the shell command or device sharing on live machines.
