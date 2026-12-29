//! Skyshot: fast screenshots and screen recording.
//!
//! The drawing and the behaviour of the overlay, the panel and the notes are shared (draw,
//! glass, icon, ui, output, config). Windows, the tray, hotkeys, capture and recording are
//! each system's own: src/win and src/mac.
#![windows_subsystem = "windows"]
// (a few shared pieces are only used by the Windows half: the .ico writer, the installer rows)
#![cfg_attr(not(windows), allow(dead_code))]

mod config;
mod draw;
mod filmsize;
mod gifenc;
mod glass;
mod history;
mod icon;
mod output;
#[cfg(any(target_os = "macos", test))]
mod rollback;
mod sound;
mod steady;
mod sync;
mod text;
mod trim;
mod ui;
mod update;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

// The platform's functions and modules are used under the crate's own name (crate::notify,
// crate::capture, ...) by both halves.
#[cfg(target_os = "macos")]
use mac::*;
#[cfg(windows)]
use win::*;

/// Repeatable inputs for the capture, history and recording tests.
#[cfg(test)]
fn samples(mut seed: u32) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        Some(seed)
    })
}

fn main() {
    // (sharing between computers without any window, for tests: see sync::test_main)
    // (only in test mode and with a settings folder of its own: it makes and forgets groups)
    if std::env::args().nth(1).as_deref() == Some("--sync-test") {
        if test_mode() && std::env::var_os("SKYSHOT_CONFIG_DIR").is_some() {
            sync::test_main();
        }
        return;
    }
    run();
}
