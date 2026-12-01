SKYSHOT 1.11.0  /  WEBSITE PROMO

Open out/skyshot-16x9.mp4 first. The clipboard receives the first chart on
frame 60, two seconds into the cut. At 11 seconds the corner thumbnail becomes
a floating picture. At 17 seconds the seven-family toolbar opens. At 33 seconds
watch the pin on the clipboard entry itself. Then view out/skyshot-9x16.mp4
at phone size. Its first copy is on frame 45.

Delivery
  Landscape    1920 x 1080    30 fps    1,560 frames    52 s
  Portrait     1080 x 1920    30 fps    1,080 frames    36 s
  The four MP4s are in out/. Files ending in -silent.mp4 are picture masters.
  Files without that suffix include the stereo music and sound.
  Each of the four decodes fully and is smaller than 6.5 MB.
  CUES.csv contains all 34 zero-based cue frames for both formats.
  PLAN.md describes both timing options. The owner selected the 52 s / 36 s cut.

Picture review
  out/contact-wide.jpg and out/contact-tall.jpg show all eight scenes.
  out/frames-wide/ and out/frames-tall/ each contain 58 full-resolution PNGs.
  compare/ contains 17 native/Canvas pairs. Start with lens.png, thumbHot.png
  and pinned.png. Both images in each pair use the same fictional input.
  posters/video-wide.webp is frame 825 (27.50 s), with the magnifier open.
  posters/video-tall.webp is frame 60 (2.00 s), just after the first quick copy.
  See README.md for the proposed site destinations and rebuild instructions.

What ran
  node --test timeline.test.mjs       All four tests passed for both presets.
  node render.mjs --frames           116 PNGs. All scene seek checks passed.
  node render.mjs                    Both complete silent masters rendered.
  node check.mjs                     Both files passed full decode, stream,
                                     dimensions, frame count, length,
                                     faststart and size checks.
  node music.mjs --mix               Both stereo mixes rendered.
  node proof/delivery.mjs            Both mixes decoded. H.264 video payloads
                                     matched their respective silent masters.
                                     Exported CUES.csv and both WebP posters.
  Native selftests, Canvas proofs and proof/sheets.py also ran on Windows.
  README.md lists the commands to recreate the comparison boards.

The music generator is the release version, byte for byte. The timing,
scene boundaries and action cues are in timeline.mjs. New effects use its
existing sound kinds. In Devices, Skyshot copies the marked screenshot on
frame 1350 wide / 915 tall. The Mac pastes it on frame 1380 wide / 945 tall.

What was read
  The original promo README and renderer, the 1.11.0 release notes, FEATURES,
  Rust drawing, glass, icon and animation code, the overlay, panel, clipboard
  history, Devices, thumbnail and pin surfaces, and their Windows test hosts.
  The release tag supplied the design reference. The checkout was read only.
  All new files and the temporary Rust build were made in a separate copy.

What was simulated
  Every frame is painted by time on a local canvas. The chart, office documents,
  pairing code and clipboard contents are fixtures. The native comparison tool
  also takes fictional pixels in memory. The tests used isolated, initially
  empty configuration directories. No global hotkeys, clipboard operations,
  desktop capture or live pairing were used. The Mac is illustrated; native
  macOS execution and a deployment to the website were not tested.
