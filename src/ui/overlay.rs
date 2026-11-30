//! The capture overlay, without its window: the selection, the marks, the glass toolbar, the
//! right-click menu, and the picture of all of it. The window that shows it and feeds it the
//! mouse and the keyboard is the platform's (win/overlay.rs, mac/overlay.rs).

use crate::draw::*;
use crate::glass;
use crate::output::Shot;
use crate::text::{self, Font};
use tiny_skia::PixmapMut;


/// The colours on the toolbar itself. White and the rest are in the palette.
pub const COLORS: [u32; 5] = [0xff3b30, 0xffcc00, 0x34c759, 0x0a84ff, 0x111111];
/// The size setting (line thickness, text height) runs from 1 to 30.
pub const SIZE_MAX: f32 = 30.0;
pub const VIDEO: u32 = 0xff6b81;
pub const PALETTE_COLS: i32 = 10;

/// The colours of the palette: a row of greys, then five rows of ten hues from light to dark.
pub fn palette_colors() -> Vec<u32> {
    fn hsl(h: f32, s: f32, l: f32) -> u32 {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match (h / 60.0) as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
        (q(r) << 16) | (q(g) << 8) | q(b)
    }
    let mut v: Vec<u32> = (0..PALETTE_COLS).map(|i| hsl(0.0, 0.0, 1.0 - i as f32 / (PALETTE_COLS - 1) as f32)).collect();
    let hues = [0.0, 24.0, 45.0, 80.0, 135.0, 170.0, 195.0, 215.0, 265.0, 320.0];
    for l in [0.78, 0.64, 0.52, 0.40, 0.28] {
        v.extend(hues.iter().map(|h| hsl(*h, 0.92, l)));
    }
    v
}

#[derive(Clone, Copy, PartialEq)]
pub struct R {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl R {
    pub fn norm(self) -> R {
        R { l: self.l.min(self.r), t: self.t.min(self.b), r: self.l.max(self.r), b: self.t.max(self.b) }
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    None,
    Arrow,
    Rect,
    Text,
    Step,
    Blur,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Arrow,
    Rect,
    /// The small chevron beside the rectangle: opens the menu of shapes.
    Shapes,
    Text,
    Step,
    Blur,
    /// Captures a whole page by scrolling it.
    Scroll,
    Color(usize),
    /// The size slider.
    Slider,
    Undo,
    Copy,
    Save,
    /// Saves as a PDF instead of a PNG.
    Pdf,
    /// Reads the text in the selection and copies it.
    Ocr,
    /// Keeps the selection on the screen, above the windows.
    Pin,
    Record,
    Gif,
    /// Opens the palette with more colours.
    Palette,
    Close,
}

impl Btn {
    pub fn tip(&self) -> &'static str {
        match self {
            Btn::Arrow => "Arrow",
            Btn::Rect => "Shape",
            Btn::Shapes => "More shapes",
            Btn::Text => "Text (click, then type)",
            Btn::Step => "Numbered step (click to place 1, 2, 3...)",
            Btn::Blur => "Blur an area",
            Btn::Scroll => "Scrolling capture: the whole page (Ctrl+L)",
            Btn::Color(_) => "Colour",
            Btn::Slider => "Size (drag, or use the mouse wheel)",
            Btn::Undo => "Undo (Ctrl+Z)",
            Btn::Copy => "Copy (Ctrl+C)",
            Btn::Save => "Save (Ctrl+S)",
            Btn::Pdf => "Save as PDF (Ctrl+P)",
            Btn::Ocr => "Copy the text in it (Ctrl+T)",
            Btn::Pin => "Pin it above the windows (Ctrl+F)",
            Btn::Record => "Record video (Ctrl+R)",
            Btn::Gif => "Record a GIF (Ctrl+G)",
            Btn::Palette => "More colours",
            Btn::Close => "Close (Esc)",
        }
    }
}

/// The right-click menu of the overlay.
#[derive(Clone, Copy, PartialEq)]
pub enum Mi {
    Copy,
    Save,
    Pdf,
    Ocr,
    Pin,
    Record,
    Gif,
    Scroll,
    Full,
    Clear,
    Cancel,
}

/// Whether this system reads text from the selection and pins it above the windows (both do:
/// src/win/ocr.rs and pin.rs, src/mac/ocr.rs and pin.rs).
pub const EXTRAS: bool = true;

pub const MENU: [(Mi, &str, &str); 11] = [
    (Mi::Copy, "Copy", "Ctrl+C"),
    (Mi::Save, "Save", "Ctrl+S"),
    (Mi::Pdf, "Save as PDF", "Ctrl+P"),
    (Mi::Ocr, "Copy the text", "Ctrl+T"),
    (Mi::Pin, "Pin above the windows", "Ctrl+F"),
    (Mi::Record, "Record video", "Ctrl+R"),
    (Mi::Gif, "Record GIF", "Ctrl+G"),
    (Mi::Scroll, "Scrolling capture", "Ctrl+L"),
    (Mi::Full, "Select full screen", "Ctrl+A"),
    (Mi::Clear, "Clear selection", ""),
    (Mi::Cancel, "Cancel", "Esc"),
];

/// The icon of a shape, as `Overlay::shape` counts them.
fn shape_icon(i: u8) -> Icon {
    match ShapeKind::from_saved(i) {
        Some(ShapeKind::Ellipse) => Icon::Ellipse,
        Some(ShapeKind::Line) => Icon::Line,
        Some(ShapeKind::Highlight) => Icon::Highlight,
        Some(ShapeKind::Filled) => Icon::Filled,
        None => Icon::Rect,
    }
}

/// A side of the selection the toolbar can stick to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Below,
    Above,
    Left,
    Right,
}

impl Side {
    fn from_saved(n: u8) -> Option<Side> {
        [Side::Below, Side::Above, Side::Left, Side::Right].get((n as usize).wrapping_sub(1)).copied()
    }
    fn saved(self) -> u8 {
        match self {
            Side::Below => 1,
            Side::Above => 2,
            Side::Left => 3,
            Side::Right => 4,
        }
    }
}

/// How long the toolbar takes to glide to a new place, in seconds; and to turn (to fold up,
/// travel and unfold in the other direction).
const BAR_GLIDE: f32 = 0.26;
const BAR_TURN: f32 = 0.46;

/// Arrives a little past its place and settles back (`over` says how far past).
fn settle(x: f32, over: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + (over + 1.0) * x * x * x + over * x * x
}

#[derive(Clone)]
pub struct Bar {
    pub rect: R,
    pub items: Vec<(Btn, R)>,
    /// Where the separators are, along the bar.
    pub seps: Vec<i32>,
    /// The bar stands upright beside the selection.
    pub vertical: bool,
    /// How large each item is drawn, 0 to 1 and a little over (while the bar turns, its items
    /// shrink away and pop back in one after the other); empty: all at their size.
    pub grow: Vec<f32>,
}

pub enum Drag {
    None,
    New { ax: i32, ay: i32 },
    Move { mx: i32, my: i32, orig: R },
    Resize { mask: u8, orig: R },
    Arrow,
    Blur { ax: i32, ay: i32 },
    /// The size slider is being dragged.
    Slider,
    /// A placed mark is being moved.
    Mark { idx: usize, mx: i32, my: i32 },
    /// One handle of a placed mark is being dragged (an arrow's end, a rectangle's corner).
    Handle { idx: usize, which: usize },
    /// The toolbar is being dragged; (dx, dy) is where the mouse holds it.
    Bar { dx: i32, dy: i32 },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    None,
    Close,
    Copy,
    Save,
    /// Save as a PDF.
    SavePdf,
    /// Read the text in the selection: the system reads it (without the marks) and gives the
    /// words to `set_words`; then some of them are picked with the mouse.
    Ocr,
    /// The picked text is to be copied (`Overlay::picked`): the system copies it and closes
    /// the overlay.
    TextPicked,
    /// The colour under the pointer is to be copied, as #RRGGBB (`Overlay::picked`): the
    /// system copies it as text and closes the overlay.
    CopyColor,
    /// Keep the selection (with its marks) on the screen, above the windows.
    Pin,
    Record,
    Gif,
    Scroll,
}

/// The next overlay is opened to copy text ("Copy text" in the panel, or its shortcut): the
/// system sets this, opens its overlay as for a capture, and clears it again.
pub static TEXT_NEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How near to the spot the overlay was opened from a click counts as the same spot, in units.
const SAME_SPOT: f32 = 8.0;

pub struct Overlay {
    pub shot: Shot,
    pub scale: f32,
    /// Opened to copy text: there is no toolbar, and as soon as an area is chosen (or moved,
    /// or resized) the text in it is read (`Action::Ocr`).
    pub text: bool,
    /// Opened by a click on Skyshot's icon (in the tray, or the menu bar): where that click was,
    /// in the overlay's coordinates. A plain click on the same spot again, before anything was
    /// done, closes the overlay: the first click was a mistake.
    pub opened_at: Option<(i32, i32)>,
    /// The words read in the selection, and where the selection's picture began when they
    /// were read. While they are there, the mouse picks words inside the selection: a drag
    /// from one word to another takes everything between them, as in a document, and a click
    /// takes one word. What is picked stays picked, to be put right: a drag that starts on its
    /// first or last word moves that end. The small toolbar's Copy, Enter or Ctrl+C copy it
    /// (`Action::TextPicked`); with nothing picked they copy all of it.
    pub words: Option<(crate::ui::words::Words, (i32, i32))>,
    /// The words picked: where the pick began and where it reaches (in either order).
    pub pick: Option<(usize, usize)>,
    /// While the mouse is down on the words: where it went down, whether it has left that
    /// spot since, and whether it took hold of an end of what was picked already.
    pick_from: Option<(i32, i32, bool, bool)>,
    /// The text that was picked.
    pub picked: String,
    /// Opened to record: the Record button is the main one and Enter starts recording.
    pub video: bool,
    pub sel: Option<R>,
    pub drag: Drag,
    pub marks: Vec<Mark>,
    pub cur: Option<Arrow>,
    pub cur_blur: Option<R>,
    /// The drawing tool in use; with none, dragging inside the selection moves it.
    pub tool: Tool,
    /// Text being typed with the text tool: where it starts, and what was typed so far.
    pub typing: Option<(i32, i32, String)>,
    /// The text mark being edited (opened again with the text tool): where it was among the
    /// marks, and the mark as it was. Esc puts it back; committing puts the new text there.
    pub editing: Option<(usize, Mark)>,
    /// The windows that were on screen, front to back: one click selects the one under the mouse.
    pub wins: Vec<R>,
    /// The screens, in the shot's coordinates.
    pub monitors: Vec<R>,
    pub color: u32,
    pub width: f32,
    pub mouse: (i32, i32),
    /// Top-left corner of the right-click menu while it is open.
    pub menu: Option<(i32, i32)>,
    /// What the last redraw covered and showed (see `refresh`).
    pub prev_ext: Option<R>,
    pub prev_key: (Option<R>, Option<Btn>, Option<usize>),
    /// The placed mark that is selected: it shows handles, and colour and size apply to it.
    pub selected: Option<usize>,
    /// What a click asked for; it happens when the button is let go (see WM_LBUTTONUP).
    pub pending: Action,
    /// Scrolling capture or a recording was asked for while marks are placed, which it does
    /// not keep: that button now says so, and asked for again it goes on.
    pub warned: Option<Btn>,
    /// The mark as it was when a move of it began.
    pub drag_orig: Option<Mark>,
    /// The palette with more colours is open.
    pub palette: bool,
    /// The menu of shapes is open (the chevron beside the rectangle).
    pub shapes: bool,
    /// The shape the rectangle button draws, as `config.shape` counts them: 0 the rectangle,
    /// then the `ShapeKind`s. The last one chosen stays for the next capture.
    pub shape: u8,
    /// The marks as they were when a move of the frame began.
    pub move_marks: Vec<Mark>,
    /// Where the toolbar was dragged to by hand (its top-left corner, and whether it stood
    /// upright); None is its own place.
    /// Every capture starts with None.
    pub bar_pos: Option<(i32, i32, bool)>,
    /// The side of the selection the toolbar sticks to (put there by hand, now or at an earlier
    /// capture: `config.bar_side`); None is its own choice. It stays with the selection when
    /// that moves.
    pub bar_side: Option<Side>,
    /// While the toolbar glides to a new place: how it stood, since when, and how long the way
    /// takes in seconds.
    pub bar_from: Option<(Bar, std::time::Instant, f32)>,
    /// The window gives frames while something glides (`animating`, `tick`); without, the
    /// toolbar is at its new place at once. Each system's window sets this.
    pub animate: bool,
    /// What needs painting (see `refresh`).
    pub inval: Option<R>,
}

/// The selection cursor: a white cross with a dark outline, clear on any background.
/// A square picture with an odd side; the hot spot is its middle.
pub fn cross_pixmap(scale: f32) -> Option<tiny_skia::Pixmap> {
    let n = ((33.0 * scale) as i32) | 1;
    let c = n as f32 / 2.0;
    let mut pix = tiny_skia::Pixmap::new(n as u32, n as u32)?;
    {
        let mut pm = pix.as_mut();
        let (gap, end) = (4.5 * scale, c - 1.5 * scale);
        let mut pb = tiny_skia::PathBuilder::new();
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            pb.move_to(c + dx * gap, c + dy * gap);
            pb.line_to(c + dx * end, c + dy * end);
        }
        if let Some(p) = pb.finish() {
            let mut st = tiny_skia::Stroke { width: 2.0 * scale + 2.0, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            pm.stroke_path(&p, &paint(0x000000, 190), &st, tiny_skia::Transform::identity(), None);
            st.width = 2.0 * scale;
            pm.stroke_path(&p, &paint(0xffffff, 255), &st, tiny_skia::Transform::identity(), None);
        }
        fill_circle(&mut pm, c, c, 1.4 * scale + 1.0, 0x000000, 190);
        fill_circle(&mut pm, c, c, 1.4 * scale, 0xffffff, 255);
    }
    Some(pix)
}

/// The mouse pointer the overlay asks for.
#[derive(Clone, Copy, PartialEq)]
pub enum Cursor {
    Arrow,
    Hand,
    Cross,
    Move,
    IBeam,
    SizeWE,
    SizeNS,
    SizeNWSE,
    SizeNESW,
}

/// A key press, as far as the overlay cares.
#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Esc,
    Enter,
    Left,
    Right,
    Up,
    Down,
    Delete,
    /// A letter key, in upper case (for the shortcuts with Ctrl, or Cmd on a Mac).
    Letter(u8),
    Other,
}


impl Overlay {
    /// A new overlay over `shot`. `monitors` are the screens in the shot's own coordinates,
    /// `wins` the windows on them, front to back.
    pub fn new(shot: Shot, scale: f32, video: bool, sel: Option<R>, wins: Vec<R>, monitors: Vec<R>, color: u32, width: f32) -> Overlay {
        Overlay {
            shot,
            scale,
            text: !video && TEXT_NEXT.swap(false, std::sync::atomic::Ordering::SeqCst),
            opened_at: None,
            words: None,
            pick: None,
            pick_from: None,
            picked: String::new(),
            video,
            sel,
            drag: Drag::None,
            marks: Vec::new(),
            cur: None,
            cur_blur: None,
            wins,
            monitors,
            // No tool is on at the start: the first drag inside the selection moves it.
            tool: Tool::None,
            typing: None,
            editing: None,
            color,
            width,
            mouse: (-1, -1),
            menu: None,
            prev_ext: None,
            prev_key: (None, None, None),
            selected: None,
            pending: Action::None,
            warned: None,
            drag_orig: None,
            palette: false,
            shapes: false,
            shape: crate::config::get().shape.min(4),
            move_marks: Vec::new(),
            bar_pos: None,
            bar_side: Side::from_saved(crate::config::get().bar_side),
            bar_from: None,
            animate: false,
            inval: None,
        }
    }

    pub fn lbutton_down(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        // What the click asks for happens when the button is let go. Closing on the
        // press let the release fall through to whatever lay underneath: over the
        // tray icon that opened the overlay again.
        // (a click anywhere else takes the warning about the marks back)
        if self.warned.is_some() && self.bar_hit(x, y).0 != self.warned {
            self.warned = None;
        }
        // With words read: inside the selection the mouse picks words; anywhere else the
        // words go, and the click does what it always does (a new area, in the first place).
        if self.words.is_some() && self.menu.is_none() {
            if self.bar_hit(x, y).1 {
                // (the small toolbar: its buttons, and its grip)
                self.pending = self.down(x, y);
                self.refresh();
                return;
            }
            if self.sel.map(|s| s.has(x, y)).unwrap_or(false) {
                let (fx, fy) = self.word_point(x, y);
                let room = self.px(3.0) as f32;
                let hit = self.words.as_ref().and_then(|(w, _)| w.at(fx, fy, room));
                // On the first or the last word of what is picked: that end is taken hold of,
                // and the other one stays. Anywhere else a new pick begins.
                let ends = self.pick.map(|(a, b)| (a.min(b), a.max(b)));
                let held = match (ends, hit) {
                    (Some((lo, hi)), Some(i)) if i == hi => Some((lo, hi)),
                    (Some((lo, hi)), Some(i)) if i == lo => Some((hi, lo)),
                    _ => None,
                };
                match held {
                    Some(p) => self.pick = Some(p),
                    None => {
                        let i = self.words.as_ref().and_then(|(w, _)| w.nearest(fx, fy));
                        self.pick = i.map(|i| (i, i));
                    }
                }
                self.pick_from = Some((x, y, false, held.is_some()));
                self.refresh();
                return;
            }
            self.drop_words();
        }
        self.pending = self.down(x, y);
        self.refresh();
    }

    /// The words the system read in the selection (in pixels of the selection's picture).
    /// False when there are none: the overlay stays as it is.
    pub fn set_words(&mut self, raw: Vec<crate::ui::words::Word>) -> bool {
        let Some(s) = self.sel else { return false };
        let words = crate::ui::words::Words::arrange(raw);
        if words.is_empty() {
            return false;
        }
        self.words = Some((words, (s.l.max(0), s.t.max(0))));
        self.pick = None;
        self.pick_from = None;
        self.tool = Tool::None;
        self.selected = None;
        self.refresh();
        true
    }

    fn drop_words(&mut self) {
        self.words = None;
        self.pick = None;
        self.pick_from = None;
    }

    /// A point of the overlay in the coordinates of the words.
    fn word_point(&self, x: i32, y: i32) -> (f32, f32) {
        let (ox, oy) = self.words.as_ref().map(|(_, o)| *o).unwrap_or((0, 0));
        ((x - ox) as f32, (y - oy) as f32)
    }

    /// What is to be copied: the words picked, or all of them when none is. False when there
    /// are no words.
    fn take_picked(&mut self) -> bool {
        match (&self.words, self.pick) {
            (Some((w, _)), Some((a, b))) => self.picked = w.text(a, b),
            (Some((w, _)), None) => self.picked = w.all(),
            _ => return false,
        }
        !self.picked.is_empty()
    }

    /// Scrolling capture and recordings take the screen afresh and keep none of the marks: a
    /// blur over something private would be gone from the result. With marks placed, the
    /// first asking only says so (on the toolbar's button); the second goes on.
    fn gate(&mut self, a: Action) -> Action {
        let live = match a {
            Action::Scroll => Some(Btn::Scroll),
            Action::Record => Some(Btn::Record),
            Action::Gif => Some(Btn::Gif),
            _ => None,
        };
        match live {
            Some(b) if !self.marks.is_empty() && self.warned != Some(b) => {
                self.warned = Some(b);
                self.refresh();
                Action::None
            }
            _ => {
                if a != Action::None {
                    self.warned = None;
                }
                a
            }
        }
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        if let (Some((px, py, moved, held)), Some((a, b0))) = (self.pick_from, self.pick) {
            // Picking words: up to the word nearest to the mouse (once it has left its spot).
            let far = moved || (x - px).abs() > self.px(3.0) || (y - py).abs() > self.px(3.0);
            if far {
                let (fx, fy) = self.word_point(x, y);
                let b = self.words.as_ref().and_then(|(w, _)| w.nearest(fx, fy)).unwrap_or(b0);
                self.pick = Some((a, b));
            }
            self.pick_from = Some((px, py, far, held));
            self.refresh();
            return;
        }
        self.moved(x, y);
        // With no button down, nothing changes until the mouse reaches something new.
        if !matches!(self.drag, Drag::None) || self.palette || self.shapes || self.hover_key() != self.prev_key || self.guides() {
            self.refresh();
        }
    }

    pub fn lbutton_up(&mut self, x: i32, y: i32) -> Action {
        self.mouse = (x, y);
        self.moved(x, y);
        if let Some((px, py, moved, held)) = self.pick_from.take() {
            // The words between the two ends stay picked. A plain click picks the word under
            // it (on an end of what is picked it changes nothing), and beside every word it
            // picks nothing.
            if !moved && !held {
                let (fx, fy) = self.word_point(px, py);
                let hit = self.words.as_ref().and_then(|(w, _)| w.at(fx, fy, self.px(3.0) as f32));
                self.pick = hit.map(|i| (i, i));
            }
            self.refresh();
            return Action::None;
        }
        // A plain click on the icon's spot again, with nothing done yet: the overlay goes.
        if let (Drag::New { ax, ay }, Some((ox, oy))) = (&self.drag, self.opened_at) {
            let near = |a: i32, b: i32| ((a - b).abs() as f32) <= SAME_SPOT * self.scale;
            let plain = near(*ax, x) && near(*ay, y);
            if plain && near(x, ox) && near(y, oy) && self.marks.is_empty() && self.words.is_none() {
                self.drag = Drag::None;
                return Action::Close;
            }
        }
        let picked = matches!(self.drag, Drag::New { .. });
        let framed = matches!(self.drag, Drag::New { .. } | Drag::Move { .. } | Drag::Resize { .. });
        self.up();
        self.refresh();
        // Opened to record: the recording starts as soon as the area is chosen.
        let mut a = std::mem::replace(&mut self.pending, Action::None);
        if a == Action::None && self.video && picked && self.sel.is_some() {
            a = Action::Record;
        }
        // Opened to copy text: the text is read as soon as the area is chosen or changed.
        if a == Action::None && self.text && framed && self.sel.is_some() {
            a = Action::Ocr;
        }
        self.gate(a)
    }

    pub fn rbutton_up(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        if matches!(self.drag, Drag::None) {
            // On a window that is only lit up, the right click takes it first, so
            // Copy, Save and the rest apply to it.
            if let Some(win) = self.hover_win() {
                self.sel = Some(win);
            }
            self.open_menu(x, y);
        }
        self.refresh();
    }

    /// The mouse wheel: one step up or down changes the size.
    pub fn wheel(&mut self, up: bool) {
        self.set_size(self.width + if up { 1.0 } else { -1.0 });
        self.refresh();
    }

    /// A key went down. `cmd` is Ctrl (Cmd on a Mac), `shift` is Shift.
    pub fn key_down(&mut self, k: Key, cmd: bool, shift: bool) -> Action {
        let a = self.key_action(k, cmd, shift);
        self.gate(a)
    }

    fn key_action(&mut self, k: Key, cmd: bool, shift: bool) -> Action {
        // While text is being typed: Esc drops it, Enter keeps it, and a shortcut
        // keeps it first and then does its own thing.
        if self.typing.is_some() {
            if k == Key::Esc {
                self.typing = None;
                // (an edit that is given up leaves the mark as it was, where it was)
                if let Some((at, mark)) = self.editing.take() {
                    self.marks.insert(at.min(self.marks.len()), mark);
                }
                self.refresh();
                return Action::None;
            }
            if k == Key::Enter {
                self.commit_text();
                self.refresh();
                return Action::None;
            }
            if !cmd {
                return Action::None;
            }
            self.commit_text();
            self.refresh();
        }
        if matches!(k, Key::Left | Key::Right | Key::Up | Key::Down) {
            // One pixel at a time, ten with Shift.
            let n = if shift { 10 } else { 1 };
            let (dx, dy) = match k {
                Key::Left => (-n, 0),
                Key::Right => (n, 0),
                Key::Up => (0, -n),
                _ => (0, n),
            };
            match self.selected.and_then(|i| self.marks.get_mut(i)) {
                Some(m) => m.translate(dx as f32, dy as f32),
                None => self.nudge(dx, dy),
            }
            self.refresh();
            return Action::None;
        }
        let letter = |c: u8| cmd && k == Key::Letter(c);
        // While the magnifier shows: C alone copies the colour under the pointer.
        if !cmd && k == Key::Letter(b'C') && self.guides() {
            if let Some(rgb) = self.color_at(self.mouse.0, self.mouse.1) {
                self.picked = format!("#{:06X}", rgb);
                return Action::CopyColor;
            }
        }
        // With words read: Enter and the copy key copy what is picked (all of it when nothing
        // is); the select-all key picks everything; Esc gives the words up (opened to copy
        // text, it closes as always).
        if let Some(n) = self.words.as_ref().map(|(w, _)| w.list.len()) {
            if k == Key::Enter || letter(b'C') {
                return if self.take_picked() { Action::TextPicked } else { Action::None };
            }
            if letter(b'A') {
                self.pick = Some((0, n.saturating_sub(1)));
                self.refresh();
                return Action::None;
            }
            if k == Key::Esc && !self.text && self.menu.is_none() {
                self.drop_words();
                self.refresh();
                return Action::None;
            }
        }
        if k == Key::Esc && self.shapes {
            self.shapes = false;
            self.refresh();
            Action::None
        } else if k == Key::Esc && self.palette {
            self.palette = false;
            self.refresh();
            Action::None
        } else if k == Key::Esc {
            if self.menu.take().is_some() {
                self.refresh();
                Action::None
            } else {
                Action::Close
            }
        } else if letter(b'A') {
            self.menu_pick(Mi::Full);
            self.refresh();
            Action::None
        } else if k == Key::Enter {
            if self.video {
                Action::Record
            } else if self.text {
                Action::Ocr
            } else {
                Action::Copy
            }
        } else if letter(b'C') {
            Action::Copy
        } else if letter(b'S') {
            Action::Save
        } else if letter(b'P') {
            Action::SavePdf
        } else if letter(b'T') && EXTRAS {
            Action::Ocr
        } else if letter(b'F') && EXTRAS {
            Action::Pin
        } else if letter(b'R') {
            Action::Record
        } else if letter(b'L') {
            Action::Scroll
        } else if letter(b'G') {
            Action::Gif
        } else if k == Key::Delete && self.selected.is_some() {
            if let Some(i) = self.selected.take() {
                if i < self.marks.len() {
                    self.marks.remove(i);
                    self.renumber();
                }
            }
            self.refresh();
            Action::None
        } else if letter(b'Z') {
            self.marks.pop();
            self.selected = None;
            self.refresh();
            Action::None
        } else {
            Action::None
        }
    }

    /// A typed character for the text tool (8 is backspace).
    pub fn type_char(&mut self, c: u32) {
        if let Some((_, _, s)) = self.typing.as_mut() {
            if c == 8 {
                s.pop();
            } else if c >= 32 && s.chars().count() < 200 {
                if let Some(ch) = char::from_u32(c) {
                    s.push(ch);
                }
            }
            self.refresh();
        }
    }


    /// Whether the guide lines show: dashed lines across the whole screen through the pointer,
    /// while an area is being chosen (before there is a selection, and while one is dragged).
    pub fn guides(&self) -> bool {
        self.menu.is_none() && !self.palette && !self.shapes && (self.sel.is_none() || matches!(self.drag, Drag::New { .. })) && crate::config::get().guides
    }

    pub fn bounds(&self) -> R {
        R { l: 0, t: 0, r: self.shot.w, b: self.shot.h }
    }

    pub fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// Which edges of the selection are under the mouse: 1 left, 2 right, 4 top, 8 bottom.
    pub fn edge_hit(&self, s: R, x: i32, y: i32) -> u8 {
        let out = self.px(7.0);
        let inn = self.px(3.0);
        if x < s.l - out || x > s.r + out || y < s.t - out || y > s.b + out {
            return 0;
        }
        let mut m = 0;
        if x <= s.l + inn {
            m |= 1;
        } else if x >= s.r - inn {
            m |= 2;
        }
        if y <= s.t + inn {
            m |= 4;
        } else if y >= s.b - inn {
            m |= 8;
        }
        m
    }

    pub fn bar_hit(&self, x: i32, y: i32) -> (Option<Btn>, bool) {
        if let Some(bar) = self.layout() {
            for (b, r) in &bar.items {
                if r.has(x, y) {
                    return (Some(*b), true);
                }
            }
            if bar.rect.has(x, y) {
                return (None, true);
            }
        }
        (None, false)
    }

    /// A hairline with its own gap sits above these items.
    pub fn menu_sep(m: Mi) -> bool {
        matches!(m, Mi::Full | Mi::Cancel)
    }

    pub fn menu_size(&self) -> (i32, i32) {
        let seps = MENU.iter().filter(|(m, _, _)| Self::menu_sep(*m)).count() as i32;
        (self.px(214.0), self.px(30.0) * MENU.len() as i32 + seps * self.px(9.0) + 2 * self.px(4.0))
    }

    pub fn open_menu(&mut self, x: i32, y: i32) {
        let (w, h) = self.menu_size();
        let m = self.monitor_of(R { l: x, t: y, r: x + 1, b: y + 1 });
        let e = self.px(6.0);
        self.menu = Some((x.min(m.r - w - e).max(m.l + e), y.min(m.b - h - e).max(m.t + e)));
    }

    pub fn menu_layout(&self) -> Option<(R, Vec<(Mi, R)>)> {
        let (mx, my) = self.menu?;
        let (w, h) = self.menu_size();
        let (rh, pad, gap) = (self.px(30.0), self.px(4.0), self.px(9.0));
        let mut y = my + pad;
        let mut items = Vec::new();
        for (m, _, _) in MENU.iter() {
            if Self::menu_sep(*m) {
                y += gap;
            }
            items.push((*m, R { l: mx + pad, t: y, r: mx + w - pad, b: y + rh }));
            y += rh;
        }
        Some((R { l: mx, t: my, r: mx + w, b: my + h }, items))
    }

    /// How high typed text is at the current size setting.
    pub fn text_px(&self) -> f32 {
        text_px(self.width, self.scale)
    }

    /// Sets the size (1 to 30) for what is drawn next and for the selected mark.
    pub fn set_size(&mut self, v: f32) {
        self.width = v.clamp(1.0, SIZE_MAX);
        if let Some(m) = self.selected.and_then(|i| self.marks.get_mut(i)) {
            m.set_size(self.width, self.scale);
        }
    }

    pub fn set_color(&mut self, c: u32) {
        self.color = c;
        if let Some(m) = self.selected.and_then(|i| self.marks.get_mut(i)) {
            m.set_color(c);
        }
    }

    /// The topmost placed mark under a point.
    pub fn mark_at(&self, x: i32, y: i32) -> Option<usize> {
        let tol = 7.0 * self.scale;
        (0..self.marks.len()).rev().find(|i| self.marks[*i].hit(x as f32, y as f32, tol))
    }

    /// The handle of the selected mark under a point.
    pub fn handle_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let idx = self.selected?;
        let tol = 9.0 * self.scale;
        self.marks.get(idx)?.handles().iter().position(|(hx, hy)| (hx - x as f32).abs() <= tol && (hy - y as f32).abs() <= tol).map(|w| (idx, w))
    }

    /// Numbers the steps 1, 2, 3 in the order they were placed (after one was removed).
    pub fn renumber(&mut self) {
        let mut next = 1;
        for m in &mut self.marks {
            if let Mark::Step { n, .. } = m {
                *n = next;
                next += 1;
            }
        }
    }

    /// Turns the text being typed into a mark on the picture.
    pub fn commit_text(&mut self) {
        if let Some((x, y, s)) = self.typing.take() {
            // (an edited mark goes back to its own place among the marks, not on top of them)
            let at = self.editing.take().map(|(at, _)| at.min(self.marks.len()));
            if !s.trim().is_empty() {
                let mark = Mark::Text { x: x as f32, y: y as f32, text: s, color: self.color, px: self.text_px() };
                let at = at.unwrap_or(self.marks.len());
                self.marks.insert(at, mark);
                self.selected = Some(at);
            }
        }
    }

    /// The palette: its panel and every swatch, above the toolbar (or under it at the top of
    /// the screen).
    /// The menu of shapes: its panel and a cell for each shape (as `shape` counts them), in a
    /// row above the toolbar (or under it at the top of the screen; beside a standing one).
    pub fn shapes_layout(&self) -> Option<(R, Vec<(u8, R)>)> {
        if !self.shapes {
            return None;
        }
        let bar = self.layout()?;
        let anchor = bar.items.iter().find(|(b, _)| *b == Btn::Rect)?.1;
        let (cell, pad) = (self.px(34.0), self.px(6.0));
        let n = 5;
        let (w, h) = if bar.vertical { (cell + 2 * pad, n * cell + 2 * pad) } else { (n * cell + 2 * pad, cell + 2 * pad) };
        let m = self.monitor_of(bar.rect);
        let e = self.px(8.0);
        let (x, y) = if bar.vertical {
            let mut x = bar.rect.r + self.px(10.0);
            if x + w > m.r - e {
                x = bar.rect.l - self.px(10.0) - w;
            }
            (x, (anchor.t - pad).min(m.b - h - e).max(m.t + e))
        } else {
            let x = (anchor.l - pad).min(m.r - w - e).max(m.l + e);
            let mut y = bar.rect.t - self.px(10.0) - h;
            if y < m.t + e {
                y = bar.rect.b + self.px(10.0);
            }
            (x, y)
        };
        let cells = (0..n)
            .map(|i| {
                let (cx, cy) = if bar.vertical { (x + pad, y + pad + i * cell) } else { (x + pad + i * cell, y + pad) };
                (i as u8, R { l: cx, t: cy, r: cx + cell, b: cy + cell })
            })
            .collect();
        Some((R { l: x, t: y, r: x + w, b: y + h }, cells))
    }

    /// A button's name, for the tests.
    pub fn btn_name(&self, b: Btn) -> &'static str {
        match b {
            Btn::Rect => "rect",
            Btn::Shapes => "shapes",
            Btn::Arrow => "arrow",
            Btn::Close => "close",
            _ => "other",
        }
    }

    /// The mark the rectangle button makes from (x1, y1) to (x2, y2), in the shape chosen.
    pub fn shape_mark(&self, x1: f32, y1: f32, x2: f32, y2: f32) -> Mark {
        let (color, width) = (self.color, self.width * self.scale);
        match ShapeKind::from_saved(self.shape) {
            Some(ShapeKind::Line) => Mark::Shape { l: x1, t: y1, r: x2, b: y2, color, width, kind: ShapeKind::Line },
            Some(kind) => Mark::Shape { l: x1.min(x2), t: y1.min(y2), r: x1.max(x2), b: y1.max(y2), color, width, kind },
            None => Mark::Rect { l: x1.min(x2), t: y1.min(y2), r: x1.max(x2), b: y1.max(y2), color, width },
        }
    }

    pub fn palette_layout(&self) -> Option<(R, Vec<(u32, R)>)> {
        if !self.palette {
            return None;
        }
        let bar = self.layout()?;
        let anchor = bar.items.iter().find(|(b, _)| *b == Btn::Palette)?.1;
        let (cell, pad) = (self.px(24.0), self.px(8.0));
        let colors = palette_colors();
        let rows = (colors.len() as i32 + PALETTE_COLS - 1) / PALETTE_COLS;
        let (w, h) = (PALETTE_COLS * cell + 2 * pad, rows * cell + 2 * pad);
        let m = self.monitor_of(bar.rect);
        let e = self.px(8.0);
        let (x, y) = if bar.vertical {
            let mut x = bar.rect.r + self.px(10.0);
            if x + w > m.r - e {
                x = bar.rect.l - self.px(10.0) - w;
            }
            (x, ((anchor.t + anchor.b) / 2 - h / 2).min(m.b - h - e).max(m.t + e))
        } else {
            let x = ((anchor.l + anchor.r) / 2 - w / 2).min(m.r - w - e).max(m.l + e);
            let mut y = bar.rect.t - self.px(10.0) - h;
            if y < m.t + e {
                y = bar.rect.b + self.px(10.0);
            }
            (x, y)
        };
        let swatches = colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (cx, cy) = (x + pad + (i as i32 % PALETTE_COLS) * cell, y + pad + (i as i32 / PALETTE_COLS) * cell);
                (c, R { l: cx, t: cy, r: cx + cell, b: cy + cell })
            })
            .collect();
        Some((R { l: x, t: y, r: x + w, b: y + h }, swatches))
    }

    pub fn win_at(&self, x: i32, y: i32) -> Option<R> {
        self.wins.iter().copied().find(|r| r.has(x, y))
    }

    pub fn menu_enabled(&self, m: Mi) -> bool {
        if matches!(m, Mi::Ocr | Mi::Pin) && !EXTRAS {
            return false;
        }
        matches!(m, Mi::Full | Mi::Cancel) || self.sel.is_some()
    }

    pub fn menu_pick(&mut self, m: Mi) -> Action {
        self.drop_words();
        match m {
            Mi::Copy => return Action::Copy,
            Mi::Save => return Action::Save,
            Mi::Pdf => return Action::SavePdf,
            Mi::Ocr => return Action::Ocr,
            Mi::Pin => return Action::Pin,
            Mi::Record => return Action::Record,
            Mi::Gif => return Action::Gif,
            Mi::Scroll => return Action::Scroll,
            Mi::Cancel => return Action::Close,
            Mi::Full => {
                let (x, y) = self.mouse;
                self.sel = Some(self.monitor_of(R { l: x, t: y, r: x + 1, b: y + 1 }));
            }
            Mi::Clear => {
                self.sel = None;
                self.marks.clear();
                self.selected = None;
            }
        }
        Action::None
    }

    pub fn cursor(&self) -> Cursor {
        let (x, y) = self.mouse;
        if let Some((_, items)) = self.menu_layout() {
            let on = items.iter().any(|(m, r)| r.has(x, y) && self.menu_enabled(*m));
            return if on { Cursor::Hand } else { Cursor::Arrow };
        }
        if self.words.is_some() && (self.pick_from.is_some() || self.sel.map(|s| s.has(x, y)).unwrap_or(false)) {
            return Cursor::IBeam;
        }
        match self.drag {
            Drag::Move { .. } => return Cursor::Move,
            Drag::Resize { mask, .. } => return Self::size_cursor(mask),
            Drag::New { .. } | Drag::Arrow | Drag::Blur { .. } | Drag::Handle { .. } => return Cursor::Cross,
            Drag::Mark { .. } | Drag::Bar { .. } => return Cursor::Move,
            Drag::Slider => return Cursor::Hand,
            Drag::None => {}
        }
        if let Some((r, swatches)) = self.palette_layout() {
            if r.has(x, y) {
                return if swatches.iter().any(|(_, s)| s.has(x, y)) { Cursor::Hand } else { Cursor::Arrow };
            }
        }
        let (btn, on_bar) = self.bar_hit(x, y);
        if btn.is_some() {
            return Cursor::Hand;
        }
        if on_bar {
            return Cursor::Move;
        }
        if let Some(s) = self.sel {
            if self.label_rect(s).0.has(x, y) {
                return Cursor::Move;
            }
            let m = self.edge_hit(s, x, y);
            if m != 0 {
                return Self::size_cursor(m);
            }
            if s.has(x, y) {
                return match self.tool {
                    Tool::None => Cursor::Move,
                    Tool::Text => Cursor::IBeam,
                    Tool::Step => Cursor::Hand,
                    _ => Cursor::Cross,
                };
            }
            if !self.marks.is_empty() {
                return Cursor::Arrow;
            }
        }
        Cursor::Cross
    }

    pub fn size_cursor(mask: u8) -> Cursor {
        match mask {
            5 | 10 => Cursor::SizeNWSE,
            6 | 9 => Cursor::SizeNESW,
            1 | 2 => Cursor::SizeWE,
            _ => Cursor::SizeNS,
        }
    }


    pub fn down(&mut self, x: i32, y: i32) -> Action {
        self.commit_text();
        if let Some((_, items)) = self.menu_layout() {
            // A click picks an item or, anywhere else, just closes the menu.
            let hit = items.into_iter().find(|(_, r)| r.has(x, y)).map(|(m, _)| m);
            self.menu = None;
            return match hit {
                Some(m) if self.menu_enabled(m) => self.menu_pick(m),
                _ => Action::None,
            };
        }
        if let Some((_, cells)) = self.shapes_layout() {
            // A shape is chosen (and drawn from now on, remembered for the next capture); a
            // click anywhere else just closes the menu.
            let hit = cells.into_iter().find(|(_, r)| r.has(x, y)).map(|(i, _)| i);
            self.shapes = false;
            if let Some(i) = hit {
                self.shape = i;
                self.tool = Tool::Rect;
                if crate::config::get().shape != i {
                    crate::config::update(|c| c.shape = i);
                }
                return Action::None;
            }
            if self.bar_hit(x, y).0 == Some(Btn::Shapes) {
                return Action::None;
            }
        }
        if let Some((_, swatches)) = self.palette_layout() {
            // A swatch sets the colour; a click anywhere else just closes the palette.
            let hit = swatches.into_iter().find(|(_, r)| r.has(x, y)).map(|(c, _)| c);
            self.palette = false;
            if let Some(c) = hit {
                let had = self.selected.is_some();
                self.set_color(c);
                if !had && matches!(self.tool, Tool::None | Tool::Blur) {
                    self.tool = Tool::Arrow;
                }
                return Action::None;
            }
            if self.bar_hit(x, y).0 == Some(Btn::Palette) {
                return Action::None;
            }
        }
        let (btn, on_bar) = self.bar_hit(x, y);
        if let Some(b) = btn {
            return self.click(b);
        }
        if on_bar {
            if let Some(bar) = self.layout() {
                self.drag = Drag::Bar { dx: x - bar.rect.l, dy: y - bar.rect.t };
            }
            return Action::None;
        }
        if let Some(s) = self.sel {
            if self.label_rect(s).0.has(x, y) {
                self.move_marks = self.marks.clone();
                self.drag = Drag::Move { mx: x, my: y, orig: s };
                return Action::None;
            }
            let m = self.edge_hit(s, x, y);
            if m != 0 {
                self.drag = Drag::Resize { mask: m, orig: s };
                return Action::None;
            }
            // A handle of the selected mark comes first: it turns or resizes that mark.
            if let Some((idx, which)) = self.handle_at(x, y) {
                self.drag = Drag::Handle { idx, which };
                return Action::None;
            }
            // A click on a placed mark selects it and a drag moves it, whichever tool is on, so
            // an earlier arrow can be put right after a later one was drawn. (A blurred area is
            // large: it only catches the click with no tool or the blur tool, or nothing could
            // be drawn over it.)
            if s.has(x, y) {
                if let Some(idx) = self.mark_at(x, y) {
                    let is_blur = matches!(self.marks[idx], Mark::Blur { .. });
                    if !is_blur || matches!(self.tool, Tool::None | Tool::Blur) {
                        // With the text tool, a click on text opens it for typing again.
                        if self.tool == Tool::Text {
                            if let Mark::Text { x: tx, y: ty, text, color, px } = self.marks[idx].clone() {
                                self.editing = Some((idx, self.marks.remove(idx)));
                                self.selected = None;
                                self.color = color;
                                self.width = ((px / self.scale - 10.0) / 2.4).clamp(1.0, SIZE_MAX);
                                self.typing = Some((tx as i32, ty as i32, text));
                                return Action::None;
                            }
                        }
                        self.selected = Some(idx);
                        self.drag_orig = Some(self.marks[idx].clone());
                        self.drag = Drag::Mark { idx, mx: x, my: y };
                        return Action::None;
                    }
                }
            }
            self.selected = None;
            if s.has(x, y) {
                if self.tool == Tool::Step {
                    // One click places the next number.
                    let n = self.marks.iter().filter(|m| matches!(m, Mark::Step { .. })).count() as u32 + 1;
                    self.marks.push(Mark::Step { x: x as f32, y: y as f32, n, color: self.color, r: step_r(self.width, self.scale) });
                    self.selected = Some(self.marks.len() - 1);
                } else if self.tool == Tool::Text {
                    // (the click marks the middle of the first line's left end)
                    let th = text::measure_px("Ag", self.text_px()).1;
                    self.typing = Some((x, y - th / 2, String::new()));
                } else if matches!(self.tool, Tool::Blur | Tool::Rect) {
                    self.cur_blur = Some(R { l: x, t: y, r: x, b: y });
                    self.drag = Drag::Blur { ax: x, ay: y };
                } else if self.tool == Tool::Arrow {
                    let (fx, fy) = (x as f32, y as f32);
                    self.cur = Some(Arrow {
                        x1: fx,
                        y1: fy,
                        x2: fx,
                        y2: fy,
                        color: self.color,
                        width: self.width * self.scale,
                    });
                    self.drag = Drag::Arrow;
                } else {
                    // (what is drawn on the picture travels with the frame)
                    self.move_marks = self.marks.clone();
                    self.drag = Drag::Move { mx: x, my: y, orig: s };
                }
                return Action::None;
            }
            if !self.marks.is_empty() {
                return Action::None;
            }
        }
        self.sel = Some(R { l: x, t: y, r: x, b: y });
        self.drag = Drag::New { ax: x, ay: y };
        Action::None
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        let bd = self.bounds();
        let cx = x.clamp(bd.l, bd.r);
        let cy = y.clamp(bd.t, bd.b);
        match self.drag {
            Drag::None => {}
            Drag::New { ax, ay } => {
                self.sel = Some(R { l: ax, t: ay, r: cx, b: cy }.norm());
            }
            Drag::Move { mx, my, orig } => {
                let dx = (x - mx).clamp(bd.l - orig.l, bd.r - orig.r);
                let dy = (y - my).clamp(bd.t - orig.t, bd.b - orig.b);
                self.sel = Some(R { l: orig.l + dx, t: orig.t + dy, r: orig.r + dx, b: orig.b + dy });
                let mut marks = self.move_marks.clone();
                for m in &mut marks {
                    m.translate(dx as f32, dy as f32);
                }
                self.marks = marks;
            }
            Drag::Resize { mask, orig } => {
                let mut s = orig;
                if mask & 1 != 0 {
                    s.l = cx;
                }
                if mask & 2 != 0 {
                    s.r = cx;
                }
                if mask & 4 != 0 {
                    s.t = cy;
                }
                if mask & 8 != 0 {
                    s.b = cy;
                }
                self.sel = Some(s.norm());
            }
            Drag::Blur { ax, ay } => {
                if let Some(s) = self.sel {
                    self.cur_blur = Some(R { l: ax, t: ay, r: x.clamp(s.l, s.r), b: y.clamp(s.t, s.b) }.norm());
                }
            }
            Drag::Arrow => {
                if let (Some(a), Some(s)) = (self.cur.as_mut(), self.sel) {
                    a.x2 = x.clamp(s.l, s.r) as f32;
                    a.y2 = y.clamp(s.t, s.b) as f32;
                }
            }
            Drag::Bar { dx, dy } => {
                // Near a side of the selection the bar sticks to it (upright at the left and
                // the right); away from all of them it follows the mouse, lying down.
                let was = (self.bar_side, self.bar_pos.is_some());
                let shown = self.layout();
                match self.side_near(x, y) {
                    Some(side) => {
                        self.bar_side = Some(side);
                        self.bar_pos = None;
                    }
                    None => {
                        // (it was upright: held by its grip from here on)
                        let (dx, dy) = if shown.as_ref().map(|b| b.vertical).unwrap_or(false) {
                            let held = (self.px(12.0), self.px(20.0));
                            self.drag = Drag::Bar { dx: held.0, dy: held.1 };
                            held
                        } else {
                            (dx, dy)
                        };
                        self.bar_side = None;
                        self.bar_pos = Some((x - dx, y - dy, false));
                    }
                }
                if was != (self.bar_side, self.bar_pos.is_some()) && self.animate && !crate::ui::anim::reduced() {
                    // (a turn takes longer than a glide)
                    let turns = self.layout_target().map(|b| b.vertical) != shown.as_ref().map(|b| b.vertical);
                    self.bar_from = shown.map(|b| (b, std::time::Instant::now(), if turns { BAR_TURN } else { BAR_GLIDE }));
                }
            }
            Drag::Slider => {
                if let Some(r) = self.layout().and_then(|b| b.items.into_iter().find(|(b, _)| *b == Btn::Slider).map(|(_, r)| r)) {
                    let pad = self.px(10.0);
                    // (lying down it grows to the right, standing up it grows downwards)
                    let f = if r.h() > r.w() {
                        (y - r.t - pad) as f32 / (r.h() - 2 * pad).max(1) as f32
                    } else {
                        (x - r.l - pad) as f32 / (r.w() - 2 * pad).max(1) as f32
                    };
                    self.set_size((1.0 + f.clamp(0.0, 1.0) * (SIZE_MAX - 1.0)).round());
                }
            }
            Drag::Mark { idx, mx, my } => {
                // The mark follows the mouse but stays inside the selection.
                if let (Some(orig), Some(s)) = (self.drag_orig.clone(), self.sel) {
                    let (l, t, r, b) = orig.bbox();
                    let dx = ((x - mx) as f32).clamp((s.l as f32 - l).min(0.0), (s.r as f32 - r).max(0.0));
                    let dy = ((y - my) as f32).clamp((s.t as f32 - t).min(0.0), (s.b as f32 - b).max(0.0));
                    let mut m = orig;
                    m.translate(dx, dy);
                    if let Some(slot) = self.marks.get_mut(idx) {
                        *slot = m;
                    }
                }
            }
            Drag::Handle { idx, which } => {
                if let (Some(m), Some(s)) = (self.marks.get_mut(idx), self.sel) {
                    m.set_handle(which, x.clamp(s.l, s.r) as f32, y.clamp(s.t, s.b) as f32);
                }
            }
        }
    }

    pub fn up(&mut self) {
        // The side the toolbar was left on is remembered for the next capture (left away from
        // every side, it goes back to choosing its own place next time).
        if matches!(self.drag, Drag::Bar { .. }) {
            let side = self.bar_side.map(Side::saved).unwrap_or(0);
            if crate::config::get().bar_side != side {
                crate::config::update(|c| c.bar_side = side);
            }
        }
        match self.drag {
            Drag::New { .. } | Drag::Resize { .. } => {
                if let Some(s) = self.sel {
                    if s.w() < 3 || s.h() < 3 {
                        // A plain click: take the window under the mouse, if there is one.
                        let clicked = matches!(self.drag, Drag::New { .. });
                        self.sel = if clicked { self.win_at(self.mouse.0, self.mouse.1) } else { None };
                        self.marks.clear();
                        self.selected = None;
                    }
                }
            }
            Drag::Blur { ax, ay } => {
                if let Some(b) = self.cur_blur.take() {
                    let line = self.tool == Tool::Rect && ShapeKind::from_saved(self.shape) == Some(ShapeKind::Line);
                    let (ex, ey) = self.drag_end(ax, ay);
                    let long = ((ex - ax) as f32).hypot((ey - ay) as f32) >= 6.0;
                    if if line { long } else { b.w() >= 4 && b.h() >= 4 } {
                        let (l, t, r, b) = (b.l as f32, b.t as f32, b.r as f32, b.b as f32);
                        self.selected = Some(self.marks.len());
                        self.marks.push(if self.tool == Tool::Rect {
                            self.shape_mark(ax as f32, ay as f32, ex as f32, ey as f32)
                        } else {
                            Mark::Blur { l, t, r, b }
                        });
                    }
                }
            }
            Drag::Arrow => {
                if let Some(a) = self.cur.take() {
                    let (dx, dy) = (a.x2 - a.x1, a.y2 - a.y1);
                    if dx * dx + dy * dy >= 36.0 {
                        self.marks.push(Mark::Arrow(a));
                        self.selected = Some(self.marks.len() - 1);
                    }
                }
            }
            _ => {}
        }
        self.cur = None;
        self.cur_blur = None;
        self.drag_orig = None;
        self.drag = Drag::None;
    }

    pub fn click(&mut self, b: Btn) -> Action {
        match b {
            // A second click on the tool in use switches it off again.
            Btn::Arrow => self.tool = if self.tool == Tool::Arrow { Tool::None } else { Tool::Arrow },
            Btn::Rect => self.tool = if self.tool == Tool::Rect { Tool::None } else { Tool::Rect },
            Btn::Shapes => {
                self.shapes = !self.shapes;
                self.palette = false;
            }
            Btn::Text => self.tool = if self.tool == Tool::Text { Tool::None } else { Tool::Text },
            Btn::Step => self.tool = if self.tool == Tool::Step { Tool::None } else { Tool::Step },
            Btn::Blur => self.tool = if self.tool == Tool::Blur { Tool::None } else { Tool::Blur },
            Btn::Scroll => return Action::Scroll,
            // A colour or thickness is for drawing: with no drawing tool on, the arrow comes on.
            // With a mark selected, the colour and the size change that mark. Otherwise they are
            // for what is drawn next, and with no drawing tool on the arrow comes on.
            Btn::Color(i) => {
                let had = self.selected.is_some();
                self.set_color(COLORS[i]);
                if !had && matches!(self.tool, Tool::None | Tool::Blur) {
                    self.tool = Tool::Arrow;
                }
            }
            Btn::Slider => {
                self.drag = Drag::Slider;
                let (x, y) = self.mouse;
                self.moved(x, y);
            }
            Btn::Undo => {
                self.marks.pop();
                self.selected = None;
            }
            // (with words read, the toolbar's Copy copies the text picked)
            Btn::Copy if self.words.is_some() => return if self.take_picked() { Action::TextPicked } else { Action::None },
            Btn::Copy => return Action::Copy,
            Btn::Save => return Action::Save,
            Btn::Pdf => return Action::SavePdf,
            Btn::Ocr => return Action::Ocr,
            Btn::Pin => return Action::Pin,
            Btn::Record => return Action::Record,
            Btn::Gif => return Action::Gif,
            Btn::Palette => {
                self.palette = !self.palette;
                self.shapes = false;
            }
            Btn::Close => return Action::Close,
        }
        Action::None
    }

    /// Where a drag that began at (ax, ay) has reached: the mouse, kept inside the selection.
    fn drag_end(&self, ax: i32, ay: i32) -> (i32, i32) {
        match self.sel {
            Some(s) => (self.mouse.0.clamp(s.l, s.r), self.mouse.1.clamp(s.t, s.b)),
            None => (ax, ay),
        }
    }

    /// The monitor the selection is on, in overlay coordinates: the one that holds most of
    /// it, or the nearest one when it lies on none.
    pub fn monitor_of(&self, s: R) -> R {
        let area = |m: &R| ((s.r.min(m.r) - s.l.max(m.l)).max(0) as i64) * ((s.b.min(m.b) - s.t.max(m.t)).max(0) as i64);
        let far = |m: &R| {
            let dx = (m.l - s.r).max(s.l - m.r).max(0) as i64;
            let dy = (m.t - s.b).max(s.t - m.b).max(0) as i64;
            dx * dx + dy * dy
        };
        let best = self.monitors.iter().max_by_key(|m| area(m)).filter(|m| area(m) > 0);
        best.or_else(|| self.monitors.iter().min_by_key(|m| far(m))).copied().unwrap_or_else(|| self.bounds())
    }


    /// The toolbar and where it goes.
    ///
    /// It lies under the selection, or above it when there is no room below. When the selection
    /// leaves no room above or below, the bar stands upright beside it instead: on the right, or
    /// on the left when the selection reaches the right edge of the screen. Only when no side
    /// has room does it lie inside the selection, at the bottom. Dragged by hand, it stays where
    /// it was put, in the direction it had.
    pub fn layout(&self) -> Option<Bar> {
        let to = self.layout_target()?;
        let Some((from, since, time)) = &self.bar_from else { return Some(to) };
        let t = since.elapsed().as_secs_f32() / time;
        if t >= 1.0 || from.items.len() != to.items.len() {
            return Some(to);
        }
        let ease = crate::ui::anim::ease_in_out;
        if from.vertical == to.vertical {
            // A glide: every part between where it was and where it goes, arriving a little
            // past its place and settling back.
            let k = settle(t, 0.9);
            let mix = |a: i32, b: i32| a + ((b - a) as f32 * k).round() as i32;
            let between = |a: R, b: R| R { l: mix(a.l, b.l), t: mix(a.t, b.t), r: mix(a.r, b.r), b: mix(a.b, b.b) };
            return Some(Bar {
                rect: between(from.rect, to.rect),
                items: from.items.iter().zip(&to.items).map(|((_, a), (btn, b))| (*btn, between(*a, *b))).collect(),
                seps: from.seps.iter().zip(&to.seps).map(|(a, b)| mix(*a, *b)).collect(),
                vertical: to.vertical,
                grow: Vec::new(),
            });
        }
        // A turn: the bar folds up along its length into a small puck while its items shrink
        // away, the puck travels to the new place, and there it unfolds in the other direction,
        // its items popping back in one after the other from the grip's end.
        let fold = ease(t / 0.5); // 0 to 1 over the first half
        let open = ((t - 0.38) / 0.62).clamp(0.0, 1.0); // 0 to 1 from a little before the middle
        let unfold = settle(open, 0.7);
        let mid = |r: R| ((r.l + r.r) as f32 / 2.0, (r.t + r.b) as f32 / 2.0);
        let (c0, c1) = (mid(from.rect), mid(to.rect));
        let go = ease(t);
        let c = (c0.0 + (c1.0 - c0.0) * go, c0.1 + (c1.1 - c0.1) * go);
        let (long0, thick) = if from.vertical { (from.rect.h() as f32, from.rect.w() as f32) } else { (from.rect.w() as f32, from.rect.h() as f32) };
        let long1 = if to.vertical { to.rect.h() as f32 } else { to.rect.w() as f32 };
        // (along the old direction it shrinks to the puck; along the new one it grows from it)
        let old_len = long0 + (thick - long0) * fold;
        let new_len = thick + (long1 - thick) * unfold;
        let (w, h) = if to.vertical { (old_len, new_len) } else { (new_len, old_len) };
        let rect = R { l: (c.0 - w / 2.0).round() as i32, t: (c.1 - h / 2.0).round() as i32, r: (c.0 + w / 2.0).round() as i32, b: (c.1 + h / 2.0).round() as i32 };
        // The items of the old direction until the puck is closed, then those of the new one:
        // each keeps its share of the way along the bar as that shortens or lengthens.
        let closing = open <= 0.0;
        let (src, src_rect, len, full, upright) = if closing { (&from.items, from.rect, old_len, long0, from.vertical) } else { (&to.items, to.rect, new_len, long1, to.vertical) };
        let sc = mid(src_rect);
        let squeeze = ((len - thick) / (full - thick).max(1.0)).clamp(0.0, 1.2);
        let n = src.len() as f32;
        let mut grow = Vec::with_capacity(src.len());
        let items = src
            .iter()
            .enumerate()
            .map(|(i, (btn, r))| {
                let m = mid(*r);
                let g = if closing {
                    1.0 - ease(t / 0.3)
                } else {
                    // (a wave from the grip's end to the far end)
                    settle((open - 0.12 - 0.5 * i as f32 / n) / 0.36, 1.4).max(0.0)
                };
                grow.push(g);
                let (mx, my) = if upright { (c.0, c.1 + (m.1 - sc.1) * squeeze) } else { (c.0 + (m.0 - sc.0) * squeeze, c.1) };
                let (hw, hh) = (r.w() as f32 / 2.0, r.h() as f32 / 2.0);
                (*btn, R { l: (mx - hw).round() as i32, t: (my - hh).round() as i32, r: (mx + hw).round() as i32, b: (my + hh).round() as i32 })
            })
            .collect();
        Some(Bar { rect, items, seps: Vec::new(), vertical: upright, grow })
    }

    /// True while the toolbar is gliding: the window then calls `tick` for every frame.
    pub fn animating(&self) -> bool {
        self.bar_from.as_ref().map(|(_, since, time)| since.elapsed().as_secs_f32() < *time).unwrap_or(false)
    }

    /// One frame of whatever is gliding.
    pub fn tick(&mut self) {
        if self.bar_from.is_some() && !self.animating() {
            self.bar_from = None;
        }
        self.refresh();
    }

    /// The side of the selection whose band the point is in, if the toolbar has room there:
    /// the nearest one when two bands meet at a corner.
    fn side_near(&self, x: i32, y: i32) -> Option<Side> {
        let sel = self.sel?;
        let (long, thick) = self.bar_size();
        let (gap, reach, inside) = (self.px(10.0), self.px(18.0), self.px(8.0));
        let along = self.px(24.0);
        let mut best: Option<(i32, Side)> = None;
        for side in [Side::Below, Side::Above, Side::Right, Side::Left] {
            if self.side_place(side, sel, long, thick).is_none() {
                continue;
            }
            // How far the point is from the side's line, outwards; and whether it is beside it.
            let (out, beside) = match side {
                Side::Below => (y - sel.b, x >= sel.l - along && x <= sel.r + along),
                Side::Above => (sel.t - y, x >= sel.l - along && x <= sel.r + along),
                Side::Right => (x - sel.r, y >= sel.t - along && y <= sel.b + along),
                Side::Left => (sel.l - x, y >= sel.t - along && y <= sel.b + along),
            };
            if beside && out >= -inside && out <= gap + thick + reach {
                let d = (out - gap - thick / 2).abs();
                if best.map(|(b, _)| d < b).unwrap_or(true) {
                    best = Some((d, side));
                }
            }
        }
        best.map(|(_, s)| s)
    }

    /// How long and how thick the toolbar is.
    fn bar_size(&self) -> (i32, i32) {
        let (bs, cw, pad, sep) = (self.px(31.0), self.px(24.0), self.px(5.0), self.px(9.0));
        // (the grip, five tools, five colours and the palette, the slider, undo, six actions,
        // close; five separators between the six groups)
        let long = pad + self.px(13.0) + 5 * bs + 6 * cw + self.px(116.0) + bs + 6 * bs + bs + 5 * sep + pad;
        (long, bs + 2 * pad)
    }

    /// Where the toolbar stands at a side of the selection (its corner, and whether upright),
    /// centred on that side and kept on the screen; None when it has no room there.
    fn side_place(&self, side: Side, sel: R, long: i32, thick: i32) -> Option<(i32, i32, bool)> {
        let m = self.monitor_of(sel);
        let (edge, gap) = (self.px(8.0), self.px(10.0));
        let hx = ((sel.l + sel.r) / 2 - long / 2).min(m.r - long - edge).max(m.l + edge);
        let vy = ((sel.t + sel.b) / 2 - long / 2).min(m.b - long - edge).max(m.t + edge);
        let fits_upright = long + 2 * edge <= m.b - m.t;
        match side {
            Side::Below => (sel.b + gap + thick <= m.b - edge).then_some((hx, sel.b + gap, false)),
            Side::Above => (sel.t - gap - thick >= m.t + edge).then_some((hx, sel.t - gap - thick, false)),
            Side::Right => (fits_upright && sel.r + gap + thick <= m.r - edge).then_some((sel.r + gap, vy, true)),
            Side::Left => (fits_upright && sel.l - gap - thick >= m.l + edge).then_some((sel.l - gap - thick, vy, true)),
        }
    }

    /// Where the toolbar is going (see `layout`, which also glides it there).
    fn layout_target(&self) -> Option<Bar> {
        let sel = self.sel?;
        // (opened to copy text: nothing to choose until the words are read, so no toolbar)
        if self.text && self.words.is_none() {
            return None;
        }
        if matches!(self.drag, Drag::New { .. } | Drag::Move { .. } | Drag::Resize { .. }) {
            return None;
        }
        let bs = self.px(31.0);
        let cw = self.px(24.0);
        let pad = self.px(5.0);
        let sep = self.px(9.0);
        let gap = self.px(10.0);
        let out: &[Btn] = if EXTRAS {
            &[Btn::Copy, Btn::Save, Btn::Pdf, Btn::Ocr, Btn::Pin, Btn::Scroll, Btn::Record, Btn::Gif]
        } else {
            &[Btn::Copy, Btn::Save, Btn::Pdf, Btn::Scroll, Btn::Record, Btn::Gif]
        };
        let groups: Vec<&[Btn]> = if self.words.is_some() {
            // With words read: only what there is to do with them.
            vec![&[Btn::Copy], &[Btn::Close]]
        } else {
            vec![
                &[Btn::Arrow, Btn::Rect, Btn::Shapes, Btn::Text, Btn::Step, Btn::Blur],
                &[Btn::Color(0), Btn::Color(1), Btn::Color(2), Btn::Color(3), Btn::Color(4), Btn::Palette],
                &[Btn::Slider],
                &[Btn::Undo],
                out,
                &[Btn::Close],
            ]
        };
        // Along the bar: every button's offset and length, and the offsets of the separators.
        let mut rel: Vec<(Btn, i32, i32)> = Vec::new();
        let mut seps_rel = Vec::new();
        // (room at the near end for the grip the bar is dragged by)
        let mut x = pad + self.px(13.0);
        for (gi, g) in groups.iter().enumerate() {
            if gi > 0 {
                seps_rel.push(x + sep / 2);
                x += sep;
            }
            for b in g.iter() {
                let w = match b {
                    Btn::Color(_) | Btn::Palette => cw,
                    Btn::Shapes => self.px(14.0),
                    Btn::Slider => self.px(116.0),
                    _ => bs,
                };
                rel.push((*b, x, w));
                x += w;
            }
        }
        let long = x + pad;
        let thick = bs + 2 * pad;

        let m = self.monitor_of(sel);
        let edge = self.px(8.0);
        let (bx, by, vertical) = match self.bar_pos {
            Some((x, y, vertical)) => {
                let b = self.bounds();
                let (w, h) = if vertical { (thick, long) } else { (long, thick) };
                (x.min(b.r - w).max(b.l), y.min(b.b - h).max(b.t), vertical)
            }
            None => {
                // The side it was put on by hand, when it has room there; otherwise its own
                // choice: below, above, right, left; and inside at the bottom when no side has
                // room. Centred on the selection and kept on the screen.
                let own = [Side::Below, Side::Above, Side::Right, Side::Left];
                let wanted = self.bar_side.and_then(|s| self.side_place(s, sel, long, thick));
                match wanted.or_else(|| own.into_iter().find_map(|s| self.side_place(s, sel, long, thick))) {
                    Some(place) => place,
                    None => {
                        let hx = ((sel.l + sel.r) / 2 - long / 2).min(m.r - long - edge).max(m.l + edge);
                        (hx, sel.b - gap - thick, false)
                    }
                }
            }
        };
        let (bw, bh) = if vertical { (thick, long) } else { (long, thick) };
        Some(Bar {
            rect: R { l: bx, t: by, r: bx + bw, b: by + bh },
            items: rel
                .into_iter()
                .map(|(b, at, len)| {
                    let r = if vertical {
                        R { l: bx + pad, t: by + at, r: bx + pad + bs, b: by + at + len }
                    } else {
                        R { l: bx + at, t: by + pad, r: bx + at + len, b: by + pad + bs }
                    };
                    (b, r)
                })
                .collect(),
            seps: seps_rel.into_iter().map(|v| if vertical { by + v } else { bx + v }).collect(),
            vertical,
            grow: Vec::new(),
        })
    }

    /// The label with the selection's size (and the move sign), and where it sits: above the
    /// top-left corner, or just inside it at the top of the screen.
    pub fn label_rect(&self, s: R) -> (R, String) {
        let txt = if self.words.is_some() {
            "Drag over the text you want, then Copy (Enter)".to_string()
        } else if self.text {
            format!("Text in {} × {}", s.w(), s.h())
        } else {
            format!("{} × {}", s.w(), s.h())
        };
        let (tw, th) = text::measure(&txt, Font::Small, self.scale);
        let (pw, ph) = (tw + self.px(36.0), th + 2 * self.px(5.0));
        let mut y = s.t - ph - self.px(9.0);
        if y < self.monitor_of(s).t + self.px(4.0) {
            y = s.t + self.px(9.0);
        }
        let x = s.l.max(0);
        (R { l: x, t: y, r: x + pw, b: y + ph }, txt)
    }

    /// Moves the frame by (dx, dy), with everything drawn on it, as far as the screen allows.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        let Some(s) = self.sel else { return };
        let b = self.bounds();
        let dx = dx.clamp(b.l - s.l, b.r - s.r);
        let dy = dy.clamp(b.t - s.t, b.b - s.b);
        self.sel = Some(R { l: s.l + dx, t: s.t + dy, r: s.r + dx, b: s.b + dy });
        for m in &mut self.marks {
            m.translate(dx as f32, dy as f32);
        }
    }

    /// A small glass pill with text; returns where the text goes.
    pub fn pill(&self, pm: &mut PixmapMut, txt: &str, x: i32, y: i32) -> (i32, i32) {
        let (w, h) = (self.shot.w as usize, self.shot.h as usize);
        let (tw, th) = text::measure(txt, Font::Small, self.scale);
        let (px_, py_) = (self.px(9.0), self.px(5.0));
        let (pw, ph) = (tw + 2 * px_, th + 2 * py_);
        let bd = glass::backdrop(pm.as_ref().data(), w, h, x, y, pw, ph);
        glass::panel(pm, bd.as_ref(), x as f32, y as f32, pw as f32, ph as f32, 7.0 * self.scale, self.scale * 0.5, 160);
        (x + px_, y + py_)
    }

    pub fn pill_size(&self, txt: &str) -> (i32, i32) {
        let (tw, th) = text::measure(txt, Font::Small, self.scale);
        (tw + 2 * self.px(9.0), th + 2 * self.px(5.0))
    }

    /// Before anything is selected, the window under the mouse lights up: a click takes it.
    pub fn hover_win(&self) -> Option<R> {
        if self.sel.is_none() && matches!(self.drag, Drag::None) && self.menu.is_none() {
            self.win_at(self.mouse.0, self.mouse.1)
        } else {
            None
        }
    }

    /// What decides the look while the mouse only moves: the lit window and the hovered items.
    pub fn hover_key(&self) -> (Option<R>, Option<Btn>, Option<usize>) {
        let (x, y) = self.mouse;
        let item = self.menu_layout().and_then(|(_, items)| items.iter().position(|(_, r)| r.has(x, y)));
        (self.hover_win(), if self.menu.is_none() { self.bar_hit(x, y).0 } else { None }, item)
    }

    /// The part of the screen that everything drawn over the dimmed picture fits in.
    pub fn extent(&self) -> Option<R> {
        let mut e: Option<R> = None;
        let mut add = |r: R, m: i32| {
            let r = R { l: r.l - m, t: r.t - m, r: r.r + m, b: r.b + m };
            e = Some(match e {
                Some(x) => R { l: x.l.min(r.l), t: x.t.min(r.t), r: x.r.max(r.r), b: x.b.max(r.b) },
                None => r,
            });
        };
        // (the guide lines cross the whole screen)
        if self.guides() {
            add(self.bounds(), 0);
        }
        if let Some(s) = self.sel {
            add(s, self.px(130.0)); // handles, and the size label beside it
            if self.words.is_some() {
                add(self.label_rect(s).0, self.px(30.0)); // (a long label over a narrow selection)
            }
        } else if let Some(hv) = self.hover_win() {
            add(hv, self.px(6.0));
        }
        if let Some(bar) = self.layout() {
            // its shadow and its tooltip: under a lying bar, beside a standing one (and wide)
            add(bar.rect, self.px(if bar.vertical { 380.0 } else { 110.0 }));
        }
        if let Some((r, _)) = self.menu_layout() {
            add(r, self.px(50.0));
        }
        if let Some((r, _)) = self.palette_layout() {
            add(r, self.px(50.0));
        }
        if let Some((r, _)) = self.shapes_layout() {
            add(r, self.px(50.0));
        }
        e
    }

    /// Redraws only the part that changed (what was drawn before, and what is drawn now), so
    /// dragging stays smooth on large screens.
    ///
    /// This only notes the part as needing paint (the window picks it up with `take_inval`).
    /// The drawing itself happens when the system asks the window to paint, once the mouse
    /// messages are dealt with: a fast mouse sends many moves between two frames, and drawing
    /// for each of them made resizing stutter.
    pub fn refresh(&mut self) {
        self.prev_key = self.hover_key();
        if let Some(d) = self.dirty() {
            self.inval = Some(match self.inval {
                Some(a) => R { l: a.l.min(d.l), t: a.t.min(d.t), r: a.r.max(d.r), b: a.b.max(d.b) },
                None => d,
            });
        }
    }

    /// The part of the window that needs painting since the last call, if any.
    pub fn take_inval(&mut self) -> Option<R> {
        self.inval.take()
    }


    /// Dashed lines across the screen through the pointer, with a gap around it so that the
    /// pointer itself stays clear: light dashes on a dark line, to show on any background.
    /// The colour of the screen (as it was captured) at a point of the overlay.
    pub fn color_at(&self, x: i32, y: i32) -> Option<u32> {
        if x < 0 || y < 0 || x >= self.shot.w || y >= self.shot.h {
            return None;
        }
        let i = ((y * self.shot.w + x) * 4) as usize;
        let p = self.shot.px.get(i..i + 3)?;
        Some((p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32)
    }

    /// The magnifier beside the pointer while an area is chosen: the pixels around the pointer,
    /// large, with the one under it framed; under them where that pixel is on the screen and
    /// its colour (C copies it). It keeps to the screen the pointer is on.
    fn draw_loupe(&self, pm: &mut PixmapMut, labels: &mut Vec<(String, i32, i32, Font, u32)>) {
        let (mx, my) = self.mouse;
        let Some(rgb) = self.color_at(mx, my) else { return };
        let sc = self.scale;
        const N: i32 = 15;
        let cell = self.px(8.0).max(4);
        let pad = self.px(8.0);
        let grid = N * cell;
        let (lw, lh) = (grid + 2 * pad, grid + 2 * pad + self.px(40.0));
        let m = self.monitor_of(R { l: mx, t: my, r: mx + 1, b: my + 1 });
        let off = self.px(24.0);
        let mut x = mx + off;
        if x + lw > m.r {
            x = mx - off - lw;
        }
        let mut y = my + off;
        if y + lh > m.b {
            y = my - off - lh;
        }
        let (x, y) = (x.max(m.l), y.max(m.t));
        let (w, h) = (self.shot.w as usize, self.shot.h as usize);
        let bd = glass::backdrop(pm.as_ref().data(), w, h, x, y, lw, lh);
        glass::panel(pm, bd.as_ref(), x as f32, y as f32, lw as f32, lh as f32, 10.0 * sc, sc, 190);
        // The pixels, each a square; outside the screen they stay dark.
        let (gx, gy) = (x + pad, y + pad);
        for j in 0..N {
            for i in 0..N {
                let c = self.color_at(mx - N / 2 + i, my - N / 2 + j).unwrap_or(0x101010);
                fill_rect(pm, (gx + i * cell) as f32, (gy + j * cell) as f32, cell as f32, cell as f32, c, 255);
            }
        }
        stroke_rrect(pm, gx as f32 - 0.5, gy as f32 - 0.5, grid as f32 + 1.0, grid as f32 + 1.0, 0.01, 1.0, 0xffffff, 60);
        // The pixel under the pointer: framed black and white, to show on any colour.
        let (cx, cy) = ((gx + (N / 2) * cell) as f32, (gy + (N / 2) * cell) as f32);
        let t = sc.round().max(1.0);
        stroke_rrect(pm, cx - t, cy - t, cell as f32 + 2.0 * t, cell as f32 + 2.0 * t, 0.01, t, 0x000000, 200);
        stroke_rrect(pm, cx, cy, cell as f32, cell as f32, 0.01, t, 0xffffff, 230);
        // Under it: where the pixel is, and its colour.
        let line_h = text::measure("Ag", Font::Small, sc).1;
        let ty = gy + grid + self.px(7.0);
        // (on a Mac in points from the corner of this screen, as macOS's own tools say it; on
        // Windows in pixels of the desktop)
        #[cfg(target_os = "macos")]
        let at = format!("{}, {}", ((mx + self.shot.x) as f32 / sc).round() as i32, ((my + self.shot.y) as f32 / sc).round() as i32);
        #[cfg(not(target_os = "macos"))]
        let at = format!("{}, {}", mx + self.shot.x, my + self.shot.y);
        labels.push((at, gx, ty, Font::Small, ink()));
        let hex = format!("#{:06X}", rgb);
        let (hw, _) = text::measure(&hex, Font::Small, sc);
        let sw = self.px(12.0);
        let hx = gx + grid - hw;
        fill_rrect(pm, (hx - self.px(6.0) - sw) as f32, (ty + (line_h - sw) / 2) as f32, sw as f32, sw as f32, 3.0 * sc, rgb, 255);
        stroke_rrect(pm, (hx - self.px(6.0) - sw) as f32, (ty + (line_h - sw) / 2) as f32, sw as f32, sw as f32, 3.0 * sc, 1.0, 0xffffff, 90);
        labels.push((hex, hx, ty, Font::Small, ink()));
        labels.push(("C copies the colour".into(), gx, ty + line_h + self.px(2.0), Font::Small, muted()));
    }

    fn draw_guides(&self, pm: &mut PixmapMut) {
        let (mx, my) = self.mouse;
        let (w, h) = (self.shot.w as f32, self.shot.h as f32);
        let (x, y) = (mx as f32 + 0.5, my as f32 + 0.5);
        let gap = self.px(14.0) as f32;
        let mut pb = tiny_skia::PathBuilder::new();
        for (a, b) in [((0.0, y), (x - gap, y)), ((x + gap, y), (w, y)), ((x, 0.0), (x, y - gap)), ((x, y + gap), (x, h))] {
            if (a.0 - b.0).abs() + (a.1 - b.1).abs() > 1.0 {
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
            }
        }
        let Some(path) = pb.finish() else { return };
        let sc = self.scale.max(1.0);
        let under = tiny_skia::Stroke { width: 1.0 * sc, ..Default::default() };
        pm.stroke_path(&path, &paint(0x000000, 90), &under, tiny_skia::Transform::identity(), None);
        let dash = tiny_skia::StrokeDash::new(vec![5.0 * sc, 4.0 * sc], 0.0);
        let over = tiny_skia::Stroke { width: 1.0 * sc, dash, ..Default::default() };
        pm.stroke_path(&path, &paint(0xffffff, 200), &over, tiny_skia::Transform::identity(), None);
    }

    /// What was drawn at the last paint together with what is to be drawn now.
    pub fn dirty(&self) -> Option<R> {
        let b = self.bounds();
        let d = match (self.prev_ext, self.extent()) {
            (Some(a), Some(c)) => R { l: a.l.min(c.l), t: a.t.min(c.t), r: a.r.max(c.r), b: a.b.max(c.b) },
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => return None,
        };
        let d = R { l: d.l.max(b.l), t: d.t.max(b.t), r: d.r.min(b.r), b: d.b.min(b.b) };
        (d.w() > 0 && d.h() > 0).then_some(d)
    }

    /// Brings the frame up to date before it is copied to the screen.
    pub fn update_frame(&mut self, frame: &mut [u8]) {
        if let Some(dirty) = self.dirty() {
            self.compose(frame, dirty);
        }
        self.prev_ext = self.extent();
    }

    /// Draws the frame (BGRA, the size of the shot); only pixels inside `clip` are restored
    /// from the dimmed picture first.
    pub fn compose(&self, frame: &mut [u8], clip: R) {
        let (w, h) = (self.shot.w as usize, self.shot.h as usize);
        let (cl, cr) = (clip.l.clamp(0, w as i32) as usize, clip.r.clamp(0, w as i32) as usize);
        let (ct, cb) = (clip.t.clamp(0, h as i32) as usize, clip.b.clamp(0, h as i32) as usize);
        if cr > cl {
            for row in ct..cb {
                let a = (row * w + cl) * 4;
                let e = (row * w + cr) * 4;
                // (the dimmed picture is worked out here, not kept as a second copy in memory)
                for (d, s) in frame[a..e].iter_mut().zip(&self.shot.px[a..e]) {
                    *d = ((*s as u16 * 140) >> 8) as u8;
                }
            }
        }
        let hov = self.hover_win();
        if let Some(s) = self.sel.or(hov) {
            let (l, r) = (s.l.clamp(cl as i32, cr as i32) as usize, s.r.clamp(cl as i32, cr as i32) as usize);
            let (t, b) = (s.t.clamp(ct as i32, cb as i32) as usize, s.b.clamp(ct as i32, cb as i32) as usize);
            if r > l {
                for row in t..b {
                    let a = (row * w + l) * 4;
                    let e = (row * w + r) * 4;
                    frame[a..e].copy_from_slice(&self.shot.px[a..e]);
                }
            }
        }

        let mut labels: Vec<(String, i32, i32, Font, u32)> = Vec::new();
        let sc = self.scale;
        {
            let Some(mut pm) = PixmapMut::from_bytes(frame, w as u32, h as u32) else { return };
            for m in &self.marks {
                draw_mark(&mut pm, m, 0.0, 0.0);
            }
            // The words read: a thin line under each (this can be picked); the picked ones on a
            // coloured ground. Two different signs, so that one is not taken for the other.
            if let Some((words, (ox, oy))) = &self.words {
                let picked = self.pick.map(|(a, b)| (a.min(b), a.max(b)));
                let pad = sc.round().max(1.0);
                let thick = (1.5 * sc).round().max(1.0);
                for (i, wd) in words.list.iter().enumerate() {
                    let on = picked.map(|(a, b)| i >= a && i <= b).unwrap_or(false);
                    let (x, y) = (*ox as f32 + wd.x, *oy as f32 + wd.y);
                    if on {
                        fill_rrect(&mut pm, x - pad, y - pad, wd.w + 2.0 * pad, wd.h + 2.0 * pad, 2.0 * sc, ACCENT, 120);
                    } else {
                        fill_rect(&mut pm, x, (y + wd.h + pad).round(), wd.w, thick, ACCENT, 110);
                    }
                }
            }
            // The selected mark: a thin frame around text and blur, round handles where an
            // arrow or a rectangle can be reshaped. None of this is part of the picture.
            if let Some(m) = self.selected.and_then(|i| self.marks.get(i)) {
                if matches!(m, Mark::Text { .. } | Mark::Blur { .. }) {
                    let (l, t, r, b) = m.bbox();
                    stroke_rrect(&mut pm, l - 3.0 * sc, t - 2.0 * sc, r - l + 6.0 * sc, b - t + 4.0 * sc, 3.0 * sc, 1.0, 0xffffff, 190);
                    stroke_rrect(&mut pm, l - 3.0 * sc - 1.0, t - 2.0 * sc - 1.0, r - l + 6.0 * sc + 2.0, b - t + 4.0 * sc + 2.0, 3.0 * sc, 1.0, 0x000000, 90);
                }
                for (hx, hy) in m.handles() {
                    fill_circle(&mut pm, hx, hy, 5.5 * sc, 0x000000, 110);
                    fill_circle(&mut pm, hx, hy, 4.5 * sc, 0xffffff, 255);
                    fill_circle(&mut pm, hx, hy, 2.5 * sc, ACCENT, 255);
                }
            }
            if let Some(wr) = hov {
                stroke_rrect(&mut pm, wr.l as f32, wr.t as f32, wr.w() as f32, wr.h() as f32, 0.01, (2.0 * sc).round(), ACCENT, 235);
                // The lit window is only an offer: say what takes it, so a window that fills the
                // screen is not mistaken for a selection that is already made.
                let hint = "Click to select this window, or drag to select an area";
                let (pw, _) = self.pill_size(hint);
                if wr.w() > pw + self.px(24.0) && wr.h() > self.px(80.0) {
                    let (tx, ty) = self.pill(&mut pm, hint, (wr.l + wr.r) / 2 - pw / 2, wr.t + self.px(16.0));
                    labels.push((hint.to_string(), tx, ty, Font::Small, ink()));
                }
            }
            if self.guides() {
                self.draw_guides(&mut pm);
                self.draw_loupe(&mut pm, &mut labels);
            }
            if let Some(b) = &self.cur_blur {
                let (l, t, r, bt) = (b.l as f32, b.t as f32, b.r as f32, b.b as f32);
                if self.tool == Tool::Rect {
                    let m = match self.drag {
                        Drag::Blur { ax, ay } => {
                            let (ex, ey) = self.drag_end(ax, ay);
                            self.shape_mark(ax as f32, ay as f32, ex as f32, ey as f32)
                        }
                        _ => self.shape_mark(l, t, r, bt),
                    };
                    draw_mark(&mut pm, &m, 0.0, 0.0);
                } else {
                    glass::blur_rect(&mut pm, l, t, r - l, bt - t);
                    stroke_rrect(&mut pm, l, t, r - l, bt - t, 0.01, 1.0, 0xffffff, 150);
                }
            }
            if let Some((tx, ty, s)) = &self.typing {
                // The text so far, and a caret after it.
                let px = self.text_px();
                let (tw, th) = text::measure_px(if s.is_empty() { "|" } else { s }, px);
                let tw = if s.is_empty() { 0 } else { tw };
                text::draw_px(pm.data_mut(), w as i32, h as i32, *tx, *ty, s, px, self.color);
                fill_rect(&mut pm, (*tx + tw) as f32 + sc, *ty as f32, (1.5 * sc).round().max(1.0), th as f32, self.color, 255);
            }
            if let Some(a) = &self.cur {
                draw_arrow(&mut pm, a, 0.0, 0.0);
            }

            if let Some(s) = self.sel {
                // The frame and its handles.
                let (l, t, sw, sh) = (s.l as f32, s.t as f32, s.w() as f32, s.h() as f32);
                let edge = if self.video { VIDEO } else { ACCENT };
                let bwid = sc.round().max(1.0);
                fill_rect(&mut pm, l - bwid, t - bwid, sw + 2.0 * bwid, bwid, edge, 255);
                fill_rect(&mut pm, l - bwid, t + sh, sw + 2.0 * bwid, bwid, edge, 255);
                fill_rect(&mut pm, l - bwid, t, bwid, sh, edge, 255);
                fill_rect(&mut pm, l + sw, t, bwid, sh, edge, 255);
                if !matches!(self.drag, Drag::New { .. }) && s.w() > 20 && s.h() > 20 {
                    let hr = 4.0 * sc;
                    for (hx, hy) in [
                        (l, t),
                        (l + sw / 2.0, t),
                        (l + sw, t),
                        (l, t + sh / 2.0),
                        (l + sw, t + sh / 2.0),
                        (l, t + sh),
                        (l + sw / 2.0, t + sh),
                        (l + sw, t + sh),
                    ] {
                        fill_circle(&mut pm, hx, hy, hr + bwid, edge, 255);
                        fill_circle(&mut pm, hx, hy, hr, 0xffffff, 255);
                    }
                }

                // The size of the selection, with a move sign: this label is also the handle the
                // frame is dragged by.
                let (lr, txt) = self.label_rect(s);
                let bd = glass::backdrop(pm.as_ref().data(), w, h, lr.l, lr.t, lr.w(), lr.h());
                glass::panel(&mut pm, bd.as_ref(), lr.l as f32, lr.t as f32, lr.w() as f32, lr.h() as f32, 7.0 * sc, sc * 0.5, 160);
                let hot = lr.has(self.mouse.0, self.mouse.1) || matches!(self.drag, Drag::Move { .. });
                draw_icon(&mut pm, Icon::Move, lr.l as f32 + 15.0 * sc, (lr.t + lr.b) as f32 / 2.0, 13.0 * sc, if hot { ink() } else { muted() });
                // Painted right away with its own pill, so the toolbar (and the menu) can cover it.
                let th = text::measure(&txt, Font::Small, sc).1;
                text::draw(pm.data_mut(), w as i32, h as i32, lr.l + self.px(27.0), (lr.t + lr.b - th) / 2, &txt, Font::Small, ink(), 255, sc);
            }

            if let Some(bar) = self.layout() {
                let r = bar.rect;
                let (bx, by, bw, bh) = (r.l as f32, r.t as f32, r.w() as f32, r.h() as f32);
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), bx, by, bw, bh, 11.0 * sc, sc, 160);
                for sp in &bar.seps {
                    if bar.vertical {
                        fill_rect(&mut pm, bx + 11.0 * sc, *sp as f32, bw - 22.0 * sc, 1.0, layer(), la(26));
                    } else {
                        fill_rect(&mut pm, *sp as f32, by + 11.0 * sc, 1.0, bh - 22.0 * sc, layer(), la(26));
                    }
                }
                // Six dots at the near end: the place to drag the bar by.
                for a in 0..2 {
                    for c in 0..3 {
                        let (along, across) = ((8.0 + a as f32 * 4.5) * sc, (c as f32 - 1.0) * 4.5 * sc);
                        let (gx, gy) = if bar.vertical { (bx + bw / 2.0 + across, by + along) } else { (bx + along, by + bh / 2.0 + across) };
                        fill_circle(&mut pm, gx, gy, 1.3 * sc, layer(), la(110));
                    }
                }
                let sliding = matches!(self.drag, Drag::Slider);
                let hover = if sliding {
                    Some(Btn::Slider)
                } else if matches!(self.drag, Drag::None) && self.menu.is_none() {
                    self.bar_hit(self.mouse.0, self.mouse.1).0
                } else {
                    None
                };
                for (n, (b, br)) in bar.items.iter().enumerate() {
                    let (x, y, bw_, bh_) = (br.l as f32, br.t as f32, br.w() as f32, br.h() as f32);
                    let (cx, cy) = (x + bw_ / 2.0, y + bh_ / 2.0);
                    // (while the bar turns: how large this item is drawn; gone, it is skipped,
                    // and only at its size does it get its highlight, its label and its slider)
                    let g = bar.grow.get(n).copied().unwrap_or(1.0);
                    if g < 0.04 {
                        continue;
                    }
                    let whole = g > 0.9;
                    let active = match b {
                        Btn::Arrow => self.tool == Tool::Arrow,
                        Btn::Rect => self.tool == Tool::Rect,
                        Btn::Text => self.tool == Tool::Text,
                        Btn::Step => self.tool == Tool::Step,
                        Btn::Blur => self.tool == Tool::Blur,
                        _ => false,
                    };
                    let main = *b == Btn::Record && self.video;
                    let is_tool = matches!(b, Btn::Arrow | Btn::Rect | Btn::Text | Btn::Step | Btn::Blur);
                    if !whole {
                        // (no highlights on an item that is still arriving)
                    } else if active && is_tool {
                        // (the accent marks the tool; a chosen width gets a quiet layer)
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, ACCENT, 64);
                        stroke_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, 1.0, 0x97c0ff, 90);
                    } else if active {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, layer(), la(28));
                    } else if main {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, VIDEO, 60);
                        stroke_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, 1.0, VIDEO, 110);
                    }
                    if whole && hover == Some(*b) && *b != Btn::Slider {
                        fill_rrect(&mut pm, x + 1.0, y + 1.0, bw_ - 2.0, bh_ - 2.0, 7.0 * sc, layer(), la(20));
                    }
                    let fg = if active && is_tool { tool_ink() } else { ink() };
                    let isz = 16.5 * sc * g;
                    match b {
                        Btn::Arrow => draw_icon(&mut pm, Icon::Arrow, cx, cy, isz, fg),
                        Btn::Blur => draw_icon(&mut pm, Icon::Blur, cx, cy, isz, fg),
                        Btn::Step => draw_icon(&mut pm, Icon::Step, cx, cy, isz, fg),
                        Btn::Scroll => draw_icon(&mut pm, Icon::Scroll, cx, cy, isz, fg),
                        Btn::Rect => draw_icon(&mut pm, shape_icon(self.shape), cx, cy, isz, fg),
                        Btn::Shapes => draw_icon(&mut pm, Icon::Chevron, cx, cy, 13.0 * sc * g, if self.shapes { ink() } else { muted() }),
                        Btn::Text => draw_icon(&mut pm, Icon::Text, cx, cy, isz, fg),
                        Btn::Undo => {
                            let c = if self.marks.is_empty() { dimmed() } else { ink() };
                            draw_icon(&mut pm, Icon::Undo, cx, cy, isz, c)
                        }
                        Btn::Copy => draw_icon(&mut pm, Icon::Copy, cx, cy, isz, fg),
                        Btn::Save => draw_icon(&mut pm, Icon::Save, cx, cy, isz, fg),
                        Btn::Pdf => draw_icon(&mut pm, Icon::Pdf, cx, cy, isz, fg),
                        Btn::Ocr => draw_icon(&mut pm, Icon::Ocr, cx, cy, isz, fg),
                        Btn::Pin => draw_icon(&mut pm, Icon::Pin, cx, cy, isz, fg),
                        Btn::Record => draw_icon(&mut pm, Icon::Video, cx, cy, isz, VIDEO),
                        Btn::Gif if !whole => fill_circle(&mut pm, cx, cy, 5.0 * sc * g, VIDEO, 255),
                        Btn::Slider if !whole => fill_circle(&mut pm, cx, cy, 6.0 * sc * g, 0xffffff, 255),
                        Btn::Gif => {
                            // The word itself in a small frame, in the recording colour.
                            let (gw, gh) = text::measure("GIF", Font::Small, sc);
                            let (fw, fh) = (gw as f32 + 8.0 * sc, gh as f32 + 2.0 * sc);
                            stroke_rrect(&mut pm, (cx - fw / 2.0).round(), (cy - fh / 2.0).round(), fw.round(), fh.round(), 4.0 * sc, (1.4 * sc).max(1.0), VIDEO, 255);
                            labels.push(("GIF".to_string(), (cx - gw as f32 / 2.0).round() as i32, (cy - gh as f32 / 2.0).round() as i32, Font::Small, VIDEO));
                        }
                        Btn::Palette => {
                            // A small colour wheel for "more colours"; a ring in the colour in use
                            // when that colour came from the palette.
                            draw_color_wheel(&mut pm, cx, cy, 7.6 * sc * g);
                            if whole && !COLORS.contains(&self.color) {
                                stroke_circle(&mut pm, cx, cy, 10.4 * sc, 1.5 * sc, self.color, 255);
                            }
                        }
                        Btn::Close => draw_icon(&mut pm, Icon::Close, cx, cy, isz, muted()),
                        Btn::Color(i) => {
                            let c = COLORS[*i];
                            fill_circle(&mut pm, cx, cy, 6.3 * sc * g, c, 255);
                            stroke_circle(&mut pm, cx, cy, 6.3 * sc * g, 1.0, layer(), la(70));
                            if whole && c == self.color {
                                stroke_circle(&mut pm, cx, cy, 9.2 * sc, 1.5 * sc, ink(), 255);
                            }
                        }
                        Btn::Slider => {
                            // A track that fills up to the knob; the knob grows a little with the size.
                            let pad = 10.0 * sc;
                            let f = (self.width - 1.0) / (SIZE_MAX - 1.0);
                            let kr = (5.5 + 3.0 * f) * sc;
                            let (kx, ky) = if bar.vertical {
                                let (y0, y1) = (y + pad, y + bh_ - pad);
                                let ky = y0 + (y1 - y0) * f;
                                fill_rrect(&mut pm, cx - 2.0 * sc, y0, 4.0 * sc, y1 - y0, 2.0 * sc, layer(), la(46));
                                fill_rrect(&mut pm, cx - 2.0 * sc, y0, 4.0 * sc, (ky - y0).max(4.0 * sc), 2.0 * sc, ACCENT, 255);
                                (cx, ky)
                            } else {
                                let (x0, x1) = (x + pad, x + bw_ - pad);
                                let kx = x0 + (x1 - x0) * f;
                                fill_rrect(&mut pm, x0, cy - 2.0 * sc, x1 - x0, 4.0 * sc, 2.0 * sc, layer(), la(46));
                                fill_rrect(&mut pm, x0, cy - 2.0 * sc, (kx - x0).max(4.0 * sc), 4.0 * sc, 2.0 * sc, ACCENT, 255);
                                (kx, cy)
                            };
                            fill_circle(&mut pm, kx, ky, kr + 1.0, 0x000000, 70);
                            fill_circle(&mut pm, kx, ky, kr, 0xffffff, 255);
                        }
                    }
                }
                // (no tooltip for a button whose own menu is open: it would lie over the menu)
                let hover = hover.filter(|b| !(*b == Btn::Shapes && self.shapes) && !(*b == Btn::Palette && self.palette));
                if let Some(b) = self.warned.or(hover) {
                    let txt = if self.warned == Some(b) {
                        "Marks are not kept in this. Click again to go on without them".to_string()
                    } else if sliding {
                        format!("Size {}", self.width as i32)
                    } else {
                        crate::ui::keys(b.tip())
                    };
                    let (pw, ph) = self.pill_size(&txt);
                    let br = bar.items.iter().find(|(bb, _)| *bb == b).map(|(_, r)| *r).unwrap_or(r);
                    let m = self.monitor_of(r);
                    let (tx, ty) = if bar.vertical {
                        let mut tx = r.r + self.px(8.0);
                        if tx + pw > m.r - self.px(4.0) {
                            tx = r.l - self.px(8.0) - pw;
                        }
                        (tx, ((br.t + br.b) / 2 - ph / 2).min(m.b - ph - self.px(4.0)).max(m.t + self.px(4.0)))
                    } else {
                        let tx = ((br.l + br.r) / 2 - pw / 2).min(m.r - pw - self.px(4.0)).max(m.l + self.px(4.0));
                        let mut ty = r.b + self.px(8.0);
                        if ty + ph > m.b - self.px(4.0) {
                            ty = r.t - self.px(8.0) - ph;
                        }
                        (tx, ty)
                    };
                    let (lx, ly) = self.pill(&mut pm, &txt, tx, ty);
                    labels.push((txt, lx, ly, Font::Small, ink()));
                }
            }
            if let Some((r, cells)) = self.shapes_layout() {
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), r.l as f32, r.t as f32, r.w() as f32, r.h() as f32, 10.0 * sc, sc, 160);
                let g = (2.0 * sc).round();
                for (i, cr) in &cells {
                    let (x, y, cw_, ch_) = (cr.l as f32 + g, cr.t as f32 + g, cr.w() as f32 - 2.0 * g, cr.h() as f32 - 2.0 * g);
                    if *i == self.shape {
                        fill_rrect(&mut pm, x, y, cw_, ch_, 7.0 * sc, ACCENT, 64);
                        stroke_rrect(&mut pm, x, y, cw_, ch_, 7.0 * sc, 1.0, 0x97c0ff, 90);
                    } else if cr.has(self.mouse.0, self.mouse.1) {
                        fill_rrect(&mut pm, x, y, cw_, ch_, 7.0 * sc, layer(), la(24));
                    }
                    let (cx, cy) = ((cr.l + cr.r) as f32 / 2.0, (cr.t + cr.b) as f32 / 2.0);
                    // (the highlighter and the filled box show their colour, as they draw)
                    if *i == 3 {
                        // (a stroke of the highlighter under the pen)
                        fill_rect(&mut pm, cx - 9.0 * sc, cy + 5.0 * sc, 18.0 * sc, 4.0 * sc, self.color, 150);
                    } else if *i == 4 {
                        fill_rrect(&mut pm, cx - 7.0 * sc, cy - 5.0 * sc, 14.0 * sc, 10.0 * sc, 2.0 * sc, self.color, 255);
                    }
                    if *i != 4 {
                        let up = if *i == 3 { 2.0 * sc } else { 0.0 };
                        draw_icon(&mut pm, shape_icon(*i), cx, cy - up, 17.0 * sc, ink());
                    }
                }
            }
            if let Some((r, swatches)) = self.palette_layout() {
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), r.l as f32, r.t as f32, r.w() as f32, r.h() as f32, 10.0 * sc, sc, 160);
                let g = (2.5 * sc).round();
                for (c, sr) in &swatches {
                    let (x, y, sw_) = (sr.l as f32 + g, sr.t as f32 + g, sr.w() as f32 - 2.0 * g);
                    fill_rrect(&mut pm, x, y, sw_, sw_, 5.0 * sc, *c, 255);
                    stroke_rrect(&mut pm, x, y, sw_, sw_, 5.0 * sc, 1.0, layer(), la(40));
                    // The colour in use, and the one under the mouse, get a white ring.
                    if *c == self.color || sr.has(self.mouse.0, self.mouse.1) {
                        stroke_rrect(&mut pm, x - g, y - g, sw_ + 2.0 * g, sw_ + 2.0 * g, 7.0 * sc, (1.5 * sc).max(1.0), ink(), 255);
                    }
                }
            }
        }
        // The text so far goes on now, so that the menu covers it (the size label used to show
        // through the menu's first row).
        for (t, x, y, font, rgb) in labels.drain(..) {
            text::draw(frame, w as i32, h as i32, x, y, &t, font, rgb, 255, sc);
        }
        {
            let Some(mut pm) = PixmapMut::from_bytes(frame, w as u32, h as u32) else { return };
            if let Some((r, items)) = self.menu_layout() {
                let bd = glass::backdrop(pm.as_ref().data(), w, h, r.l, r.t, r.w(), r.h());
                glass::panel(&mut pm, bd.as_ref(), r.l as f32, r.t as f32, r.w() as f32, r.h() as f32, 10.0 * sc, sc, 160);
                let body_h = text::measure("Ag", Font::Body, sc).1;
                let small_h = text::measure("Ag", Font::Small, sc).1;
                for (i, (m, ir)) in items.iter().enumerate() {
                    let (_, label, key) = MENU[i];
                    let key = crate::ui::keys(key);
                    let on = self.menu_enabled(*m);
                    if on && ir.has(self.mouse.0, self.mouse.1) {
                        fill_rrect(&mut pm, ir.l as f32, ir.t as f32, ir.w() as f32, ir.h() as f32, 6.0 * sc, layer(), la(22));
                    }
                    if Self::menu_sep(*m) {
                        fill_rect(&mut pm, (ir.l + self.px(6.0)) as f32, (ir.t - self.px(5.0)) as f32, (ir.w() - self.px(12.0)) as f32, 1.0, layer(), la(20));
                    }
                    labels.push((label.to_string(), ir.l + self.px(11.0), ir.t + (ir.h() - body_h) / 2, Font::Body, if on { ink() } else { dimmed() }));
                    if !key.is_empty() {
                        let kw = text::measure(&key, Font::Small, sc).0;
                        labels.push((key, ir.r - self.px(11.0) - kw, ir.t + (ir.h() - small_h) / 2, Font::Small, if on { muted() } else { dimmed() }));
                    }
                }
            }
        }

        for (t, x, y, font, rgb) in &labels {
            text::draw(frame, w as i32, h as i32, *x, *y, t, *font, *rgb, 255, sc);
        }
    }
}