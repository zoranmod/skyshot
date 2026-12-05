SKYSHOT 2.1  |  WEBSITE PROMO

Start with out/skyshot-16x9.mp4 (57 s). At 9 s, the crossed eye hides four
fictional details on the marked survey. At 15 s, watch that same survey move
into Skyshot's print preview. At 33 s the trimmed clip plays, and at 49 s the
chart arrives as a floating pin on Atlas Mac. The portrait film is 40 s. Its
matching moments are 7 s, 11 s, 23.5 s and 34 s.

Files
  out/skyshot-16x9.mp4         1920 x 1080, stereo, 1710 frames
  out/skyshot-9x16.mp4         1080 x 1920, stereo, 1200 frames
  out/*-silent.mp4             Matching silent picture masters, both at 30 fps
  compare/                    32 side-by-side native / canvas comparisons
  out/frames-wide/            58 full-size landscape PNGs
  out/frames-tall/            58 full-size portrait PNGs
  out/contact-*.jpg           All nine scenes at a glance
  posters/                    Landscape and portrait WebP proposals
  CUES.csv                    All 31 sound moments with both frame numbers
  README.md                   Scene timings, render and proof commands
  PLAN.md                     Both edit options, with timings in musical bars

The rendered edit replaces the quick-captures chapter to give privacy and
printing more time. The alternative retains the shortcuts (58 s / 39 s).
Every movie frame is drawn on canvas from deterministic inputs. Native images
are included in the comparison sheets only. The existing music follows the
new cuts at 120 BPM.

Validation on Windows
  node --test timeline.test.mjs  -- four tests passed, covering both edits.
  node render.mjs --frames      -- both sets exported and repeat seeks checked.
  node render.mjs               -- both silent masters rendered.
  node check.mjs                -- full decode, format, duration, faststart,
                                   file size and absence of audio passed.
  node music.mjs --mix          -- both stereo mixes generated.
  node proof/delivery.mjs       -- both mixes decoded. Video payloads match
                                   the silent masters. All four are under 6 MB.

Native references use macos branch commit
41ec538b83baab856a6bff43a4516a439b7af884, which includes the privacy button.
The fixtures exercise the redaction code with four prescribed OCR boxes.
Live OCR accuracy, physical printing, clipboard sharing across real computers,
macOS playback and website deployment were outside this rendering pass.

Read-only references: the previous promo README and PLAN, docs/FEATURES.md,
docs/releases/2.0.0.md and 2.1.0.md, and UI drawing and layout sources.
The checkout and website were used only as references.
