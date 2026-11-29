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
| Save as PDF: a "PDF" button on the toolbar beside Save, "Save as PDF" in the right-click menu, Ctrl+P (⌘P on a Mac). One page the size of the picture, the picture stored without loss (`output::encode_pdf`); it follows the same folder, numbering and "Ask where to save each file" as Save | shared button and PDF writing, own saving | yes | yes (tried: ⌘P on a selection gives one page in screen points, 756 x 368 pt for a 1512 x 736 px Retina picture, the picture whole and in true colours, opened with Apple's PDFKit; toolbar icon and menu entry looked at in dark and light) |
| Full screen straight to a file | own | yes | yes |
| "Ask where to save each file" switch in the panel (off by default, `ask_save` in the config): the system's save dialog opens in the chosen folder with the next numbered name filled in. Save in the overlay (cancel returns to the picture), full screen, scrolling capture (cancel: the page stays on the clipboard) and recordings (asked when the recording ends; cancel deletes the recording, with the note "Recording discarded": `output::ask_where_recording`). `output::target` decides, `save_dialog` is each system's own | shared switch and `output::target`, own dialog | yes | yes (the dialog floats above the overlay; a recording waits under another name while its dialog is open, so the dialog does not ask whether to replace it) |
| Global shortcuts, editable in the panel | own | yes (Print Screen) | yes (Option+Shift+4 / 3 / 5) |
| Left click on the icon captures, right click opens the panel | own | yes | yes |
| Record MP4, with pause | own | yes | yes |
| Record GIF | own | yes | yes (one pixel to the point) |
| Scrolling capture | own loop, shared matching | yes | yes |
| Scrolling capture copes with sidebars, window edges and a bottom bar that stay in place (`shift_bands`, `still_bottom`), takes two thirds of the area per step, packs the PNG once (about 30,000 px of page in 7 to 8 s) | shared matching, own loop | yes (about 37,000 px of page in 15 s, 0.25 s per step) | yes |
| Scrolling capture shows a sidebar that stays in place once, at the top, not down the whole picture (`still_sides`, `paint_sides`; `clear_sides` is both) | shared | yes | yes |
| Scrolling capture: a sidebar that scrolls with the page before it sticks, or is pushed up at the end of the page (Wikipedia's contents list), does not show a piece of itself a second time (`clear_leaving_side`, and the loop also clears the rows of the step before) | shared helper, own loop | yes | yes |
| Scrolling capture puts the packed PNG on the clipboard beside the bitmap | own | yes | yes: the packed PNG is what goes on the clipboard (there is no separate bitmap) |
| Scrolling capture height limit | own | 60,000 px at 100 % scaling, more with display scaling (and at most 600 MB of picture); a note says when it was reached | 60,000 points (120,000 px on a Retina screen); a note says when it was reached |
| Updates: Skyshot asks GitHub for the latest release when it starts and once a day (switch "Check for updates" in the panel, `check_updates`; "Check now" beside it looks at once and always answers). A newer version is offered in a window in the app's look (`src/ui/update.rs`: offer, downloading, failed); nothing is downloaded before "Update"; "Later" stores the version in `skipped_version` and it is not offered again by itself. Reading GitHub's answer and comparing versions is `src/update.rs` (download addresses only from the project's own releases; only a strictly newer version; a failed look by itself stays quiet) | shared reading, picture, switch; own asking, download and install | yes (`src/win/update.rs`): asks with Windows' own curl, downloads `Skyshot-Setup.exe` into Temp, refuses it unless it is a program whose own file version is the version offered and whose SHA-256 is the one GitHub's answer gives for that file (`Release.digest`, `digest_matches` in `src/update.rs`; the exe is not signed, so there is no signer to compare), and opens it with `--update`: the installer's window starts the work at once (Windows asks for permission), stops the running Skyshot, replaces it and starts the new one. `skyshot --check-update` is one look by hand, for tests | yes (`src/mac/update.rs`): downloads `Skyshot-mac.zip`, refuses it unless its SHA-256 is the one GitHub lists for the release (`digest_matches`), it is whole and it is signed by the signer of the running copy, puts it in the running copy's place and restarts |
| Capture the cursor in screenshots | own | yes | **not checked** |
| Start with the system | own | yes | yes (Login Items) |
| Overlay over every screen at once | own | yes | **no: the screen the mouse is on** |
| Install / uninstall from the panel | own | yes | not needed (the installer window shows by itself; removing is dragging the app to the Trash) |
| Installer window in the app's own look (install, update, working, done, failed, remove; a switch for starting with the system) instead of message boxes. What it shows is the shared `src/ui/setup.rs` (the words differ by system); the window and the work are each system's own (`src/win/setupwin.rs`, `src/win/setup.rs`; render with `--selftest-setup`) | shared picture, own window | yes | yes: shown when Skyshot.app is opened from outside Applications (`src/mac/setup.rs`). Install copies the app into Applications, replaces a copy that is there (it is asked to quit first) and starts it; the copy signs itself up for starting at login. Cancel runs Skyshot from where it is. No remove page: a Mac app goes to the Trash. The window cannot be dragged. `SKYSHOT_NO_SETUP` skips it |
| Devices (sharing between computers, docs/SYNC.md), phase 1: a group, joining it with a six-digit code (SPAKE2), finding members on the local network, sealed direct connections; the Devices window (list with connected dots, Add device with the code, Join a group with six boxes, Leave group) and a Devices row in the panel. Nothing is shared yet. Core `src/sync` (shared), picture `src/ui/devices.rs` (shared), window `src/win/devices.rs`, key `src/win/secret.rs` (DPAPI). Tests: `skyshot --sync-test`, `--devices`, `--selftest-devices` | shared core and picture, own window and key | yes | yes (`src/mac/devices.rs`, the key in the login Keychain in `src/mac/secret.rs`; sharing starts at launch for a Mac in a group, and macOS is kept from napping Skyshot meanwhile; `NSLocalNetworkUsageDescription` in the app; this Mac's name is the one in System Settings > About). Tried on 127.0.0.1 with two `--sync-test` instances: a wrong code refused, the real window joined with a code and showed the host as Connected, and after a restart found the group again; every page rendered and looked at; Keychain store, read, forget tried. Not tried: the real network (and the Local Network question it brings), Mac with a PC |
| Devices, phase 2: copied text goes to the other computers of the group and is on their clipboards (LF on the wire, each system's own line ends on its clipboard; up to 1 MB; the same text is not sent back; what a password manager marks private is not sent). Switch "Share copied text" in the Devices window (`share_clip`, on). Shared: `sync::send_text`, `sync::on_clip`, `Msg::Clip`; Windows: `src/win/clip.rs` (WM_CLIPBOARDUPDATE) | shared sending, own clipboard | yes | yes (`src/mac/clip.rs`): the pasteboard's change count twice a second; text is read only while macOS allows it ("Paste from Other Apps" in Privacy & Security set to Allow): before that one read puts macOS's question, then Skyshot opens that page and says so once; until it is allowed the Devices window says so in red under its switch (`clip_note`, shared; None on Windows); concealed, transient and auto-generated clips are never sent; text that arrives is written whatever that setting is. Tried on 127.0.0.1 against a `--sync-test` PC with a pasteboard of its own (`SKYSHOT_PASTEBOARD`): PC to Mac with CRLF and čćžšđ arrived as LF and exact UTF-8; Mac to PC arrived; a concealed clip was not sent; with the window's switch off nothing was sent. Not tried: the real pasteboard and macOS's question, PC with Mac |
| Text font | own | Segoe UI Variable | San Francisco |

## Rules

1. GitHub is the only bridge between the two computers: start by pulling, end by pushing.
2. One version number for both systems; they are released together.
3. From either computer, check the other half before pushing: on a Mac
   `cargo check --target x86_64-pc-windows-msvc`. GitHub builds both on every push
   (`.github/workflows/build.yml`).
4. Nothing is released until the owner has tried the build on that system.
