//! What Skyshot shows, drawn into plain pixel buffers: the same on every system. The windows
//! that put these pictures on screen are the platform's (src/win, src/mac).

pub mod anim;
pub mod devices;
pub mod history;
pub mod note;
pub mod overlay;
pub mod panel;
pub mod pick;
pub mod pin;
pub mod print;
pub mod private;
pub mod recpill;
pub mod settings;
pub mod welcome;
pub mod words;
pub mod setup;
pub mod stitch;
pub mod thumb;
pub mod trim;
pub mod update;

/// Shortcut names as this system writes them: "Ctrl+C" on Windows, "⌘C" on a Mac (and
/// "Alt+drag", "⌥drag").
pub fn keys(s: &str) -> String {
    if cfg!(target_os = "macos") {
        s.replace("Ctrl+", "⌘").replace("Alt+", "⌥")
    } else {
        s.to_string()
    }
}
