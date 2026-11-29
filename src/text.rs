//! Text for tiny-skia surfaces. The system rasterises the glyphs and their coverage is blended
//! into the BGRA buffer with a real alpha channel, so text also works on see-through windows.
//! (GDI on Windows: win/text.rs. Core Text on a Mac: mac/text.rs.)

/// The fonts of the interface, in design sizes that follow the display scaling.
#[derive(Clone, Copy)]
pub enum Font {
    Body,
    Strong,
    Small,
    Title,
}

#[cfg(target_os = "macos")]
pub use crate::mac::text::*;
#[cfg(windows)]
pub use crate::win::text::*;
