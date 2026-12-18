# Skyshot 2.6.0 on the Mac: pictures for the video, the site and the store

Drawn on a Mac by the program itself, at 2x (two pixels to the point) with the Mac's font
(CoreText), from `macos` at 9da5f6e ("Version 2.6.0") plus the render options added in this
branch's commit (`src/mac/selftest.rs`: `SKYSHOT_SELFTEST_FRAME`, `--selftest-hand`,
`SKYSHOT_SELFTEST_TWO`). Every background is made up by the renderer (`desktop` and
`long_page` in selftest.rs): no real screen, window or clipboard is in any of them.

Build: `cargo build --release`, then `target/release/skyshot <command> <file.png>`. The
settings come from a folder of the renderer's own (`SKYSHOT_CONFIG_DIR`), so the menus are in a
known state.

| File | Size (px) | What | How |
|---|---|---|---|
| `panel-mac-784x1144.png` | 784 x 1144 | The menu-bar panel, version 2.6.0, in the middle of a made-up desktop of the site picture's size (a drop-in for `site/assets/panel-mac.webp`) | `SKYSHOT_SELFTEST_FRAME="784 1144" --selftest-menu` |
| `panel-mac.png` | 784 x 1048 | The same panel at its own size (it is shorter than the site's old picture now) | `--selftest-menu` |
| `welcome-permissions.png` | 1216 x 936 | Welcome, Permissions: Screen Recording, Paste from Other Apps, Microphone, none given yet | `SKYSHOT_WELCOME_PAGE=2 --selftest-welcome` |
| `welcome-permissions-granted.png` | 1216 x 936 | The same, the first two given | `SKYSHOT_WELCOME_PAGE=2 SKYSHOT_WELCOME_ACCESS=GGN --selftest-welcome` |
| `welcome-in-a-capture.png` | 1216 x 936 | Welcome, In a capture: the tools two across with their keys, and Sound in recordings | `SKYSHOT_WELCOME_PAGE=5 --selftest-welcome` |
| `whole-page-by-hand.png` | 2560 x 1600 | Whole page by hand, partway down a made-up long page: the area's frame, the Done / Cancel capsule under it ("6 400 px"), the live preview of what is joined so far beside it | `--selftest-hand` |
| `whole-page-by-hand-done.png` | 2560 x 1600 | The same, the pointer on Done | `SKYSHOT_HAND_HOVER=done --selftest-hand` |
| `two-displays.png` | 5000 x 1800 | A capture across two made-up displays (1400 x 900 and 1100 x 700 points, the second lower), as one canvas of both (#8); black where there is no display | `SKYSHOT_SELFTEST_TWO=1 SKYSHOT_SELFTEST_RING="move 0 0" --selftest` (toolbar menu) |
| `record-sound-chips.png` | 2800 x 1800 | The toolbar with Record's choices open: the seconds, then the speaker (on, blue ring) and the microphone (off, pointed at, with its tip) | `SKYSHOT_SELFTEST_RING="brec; wait 700; bsound 1" --selftest`, settings `capture_menu 0, rec_sound true, rec_mic false` |
| `recording-control-two-sounds.png` | 576 x 136 | The recording control with both sounds and their level bars, the pointer on the computer's | `SKYSHOT_PILL_SOUNDS="0.7 0.35" SKYSHOT_PILL_HOVER=sound --selftest-pill` |
| `recording-control-mic-muted.png` | 576 x 136 | The same with the microphone muted | `SKYSHOT_PILL_SOUNDS="0.6 0.4m" --selftest-pill` |
