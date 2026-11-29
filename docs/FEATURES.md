# What Skyshot does, on each system

One program, two systems. A feature is not finished until both columns say yes (or the row says
why one of them never will). Whoever adds or changes a feature updates this table in the same
change.

Shared code (`src/ui`, `src/draw.rs`, `src/glass.rs`, `src/icon.rs`, `src/output.rs`,
`src/config.rs`) serves both systems at once: a change there needs no second copy, only a look
on the other system. Code in `src/win` and `src/mac` exists twice and has to be kept in step
by hand.

| Feature | Where the code is | Windows | Mac |
|---|---|---|---|
| Overlay: selection, frame, size label, window under the mouse | shared | yes | yes |
| Marks: arrow, rectangle, text, steps, blur; size and colours | shared | yes | yes |
| Toolbar, palette, right-click menu | shared | yes | yes |
| Panel behind the tray / menu bar icon | shared drawing, own window | yes | yes |
| Three themes (Dark, Light, OLED) | shared | yes | yes |
| Notes on screen | shared drawing, own window | yes | yes |
| Copy to the clipboard, save as PNG | own | yes | yes |
| Full screen straight to a file | own | yes | yes |
| Global shortcuts, editable in the panel | own | yes (Print Screen) | yes (Option+Shift+4 / 3 / 5) |
| Left click on the icon captures, right click opens the panel | own | yes | yes |
| Record MP4, with pause | own | yes | yes |
| Record GIF | own | yes | yes (one pixel to the point) |
| Scrolling capture | own loop, shared matching | yes | yes |
| Scrolling capture copes with sidebars, window edges and a bottom bar that stay in place (`shift_bands`, `still_bottom`), takes two thirds of the area per step, packs the PNG once (about 30,000 px of page in 7 to 8 s) | shared matching, own loop | **no: still uses `shift`, a third per step** | yes |
| Scrolling capture shows a sidebar that stays in place once, at the top, not down the whole picture | own | **no** | yes |
| Scrolling capture height limit | own | 30,000 px | 60,000 points (120,000 px on a Retina screen); a note says when it was reached |
| Capture the cursor in screenshots | own | yes | **not checked** |
| Start with the system | own | yes | yes (Login Items) |
| Overlay over every screen at once | own | yes | **no: the screen the mouse is on** |
| Install / uninstall from the panel | own | yes | not needed (drag the app to Applications) |
| Text font | own | Segoe UI Variable | San Francisco |

## Rules

1. GitHub is the only bridge between the two computers: start by pulling, end by pushing.
2. One version number for both systems; they are released together.
3. From either computer, check the other half before pushing: on a Mac
   `cargo check --target x86_64-pc-windows-msvc`. GitHub builds both on every push
   (`.github/workflows/build.yml`).
4. Nothing is released until the owner has tried the build on that system.
