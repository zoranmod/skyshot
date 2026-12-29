//! What shows while a recording runs: a red frame around the area and a small control with a
//! clock, pause and stop. Here is how they are drawn; their windows are the platform's.

use crate::draw::*;
use crate::text::{self, Font};
use tiny_skia::PixmapMut;

// The stop control, in design units.
pub const PW: f32 = 172.0;
pub const PH: f32 = 40.0;
pub const PM: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button {
    Pause,
    Stop,
    /// A sound of the recording (0 the computer's, 1 the microphone): a click mutes it for this
    /// recording, another brings it back.
    Sound(u8),
}

/// How much longer the control is for each sound it records: its button, an icon and four
/// bars of its level (the equalizer).
pub const SND_W: f32 = 44.0;
/// Where the first sound's button has its middle, in units from the control's left edge (after
/// the dot and the clock).
const SND_X: f32 = 110.0;

/// The film's sound: 48 kHz, two channels.
pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
/// The largest mix buffer is one second, even after hours of silence.
pub const SOUND_BLOCK: i64 = RATE as i64;

use std::collections::VecDeque;

/// A packet placed on the film's timeline: the frame it begins at (may be before the film).
pub struct Piece {
    pub at: i64,
    pub samples: Vec<f32>,
}

/// Mixes into `out` (two channels interleaved, the film's frames from `from` on) what the
/// pieces have there. What lies wholly before `from` came too late and is
/// dropped; a piece reaching past the end of `out` keeps its rest for the next call.
/// Returns how many frames came too late and were dropped.
pub fn place(pieces: &mut VecDeque<Piece>, from: i64, out: &mut [f32]) -> i64 {
    let frames = (out.len() / CHANNELS) as i64;
    let end = from + frames;
    let mut late = 0;
    pieces.retain_mut(|p| {
        let len = (p.samples.len() / CHANNELS) as i64;
        if p.at + len <= from {
            // Pre-roll belongs before the film and is never a late delivery.
            late += (p.at + len).max(0) - p.at.max(0);
            return false;
        }
        late += (from - p.at.max(0)).max(0);
        if p.at >= end {
            return true;
        }
        let a = p.at.max(from);
        let b = (p.at + len).min(end);
        for f in a..b {
            for c in 0..CHANNELS {
                out[((f - from) as usize) * CHANNELS + c] += p.samples[((f - p.at) as usize) * CHANNELS + c];
            }
        }
        if p.at + len > end {
            // (the rest of it, for the next part of the film)
            let cut = ((end - p.at) as usize) * CHANNELS;
            p.samples.drain(..cut);
            p.at = end;
            return true;
        }
        false
    });
    late
}

/// The sounds of the recording that runs, for its control: which there are, how loud each is
/// now and whether it is muted for this recording. The system's sound capture tells it what
/// it hears (`heard`); the control reads it.
pub struct Sounds {
    on: [AtomicBool; 2],
    level: [AtomicU32; 2],
    at: [AtomicU64; 2],
    /// When each was muted and brought back, in turn, on the clock the system stamps its packets
    /// by (100 ns): sound reaches the film some time after it was heard.
    turns: [Mutex<Vec<u64>>; 2],
    // Left by the recorder for its own completion, even if the film is later discarded.
    warning: Mutex<Option<(&'static str, &'static str)>>,
}

/// So much before a click that mutes and after one that brings back is left out with it (100 ns):
/// a packet may lie up to 20 ms from its own moment (win/audio.rs `JOIN`).
const MUTED_ROUND: i128 = 200_000;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

pub static SOUNDS: Sounds = Sounds::new();

/// Milliseconds on a clock of the program's own, for how old a level is.
fn ms() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

impl Sounds {
    pub const fn new() -> Sounds {
        Sounds {
            on: [AtomicBool::new(false), AtomicBool::new(false)],
            level: [AtomicU32::new(0), AtomicU32::new(0)],
            at: [AtomicU64::new(0), AtomicU64::new(0)],
            turns: [Mutex::new(Vec::new()), Mutex::new(Vec::new())],
            warning: Mutex::new(None),
        }
    }

    /// A recording begins with these sounds (none: its control is as it was), none muted.
    pub fn reset(&self, on: [bool; 2]) {
        *self.warning() = None;
        for i in 0..2 {
            self.on[i].store(on[i], Ordering::SeqCst);
            self.turns(i).clear();
            self.level[i].store(0, Ordering::Relaxed);
        }
    }

    pub fn warning(&self) -> MutexGuard<'_, Option<(&'static str, &'static str)>> {
        self.warning.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The loudest sample (0 to 1) of what sound `i` just gave.
    pub fn heard(&self, i: usize, peak: f32) {
        self.level[i].store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.at[i].store(ms(), Ordering::Relaxed);
    }

    /// How loud sound `i` is now, 0 to 1: nothing once it has given nothing for a moment (the
    /// computer's sound gives no packets while nothing plays).
    pub fn level(&self, i: usize) -> f32 {
        if ms().saturating_sub(self.at[i].load(Ordering::Relaxed)) > 200 {
            return 0.0;
        }
        f32::from_bits(self.level[i].load(Ordering::Relaxed))
    }

    fn turns(&self, i: usize) -> MutexGuard<'_, Vec<u64>> {
        self.turns[i].lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_muted(&self, i: usize) -> bool {
        self.turns(i).len() % 2 == 1
    }

    /// Mutes sound `i` for this recording, or brings it back, from the moment `now` on.
    pub fn toggle_mute(&self, i: usize, now: u64) {
        self.turns(i).push(now);
    }

    /// Silences what of `samples` (two channels, `rate` a second, heard from `from` on) sound `i`
    /// gave while it was muted, whether it still is or not.
    pub fn hush(&self, i: usize, from: u64, rate: u32, samples: &mut [f32]) {
        for t in self.turns(i).chunks(2) {
            let at = |t: i128| ((t - from as i128) * rate as i128).div_euclid(10_000_000).clamp(0, samples.len() as i128 / 2) as usize * 2;
            let (a, b) = (at(t[0] as i128 - MUTED_ROUND), t.get(1).map_or(samples.len(), |b| at(*b as i128 + MUTED_ROUND)));
            samples[a..b.max(a)].fill(0.0);
        }
    }

    /// The sounds the control shows, in their order.
    pub fn shown(&self) -> Vec<u8> {
        (0..2u8).filter(|i| self.on[*i as usize].load(Ordering::SeqCst)).collect()
    }
}

/// Notes said once a recording is saved whose sound is not what was asked for: (title, line).
/// The same on both systems but for where to look. Windows: win/rec.rs; the Mac: mac/rec.rs.
pub const SOUND_NO_AAC: (&str, &str) = (
    "Recorded without sound",
    if cfg!(target_os = "macos") { "macOS could not make the film's sound here. Try again; if it stays, restart Skyshot." } else { "Windows has no AAC encoder here. On Windows N, install the Media Feature Pack." },
);
pub const SOUND_MIC_FAILED: (&str, &str) = (
    "Recorded without the microphone",
    if cfg!(target_os = "macos") {
        "macOS did not let Skyshot use it. Check System Settings > Privacy & Security > Microphone, and that a microphone is connected."
    } else {
        "Windows did not let Skyshot use it. Check Settings > Privacy & security > Microphone, and that a microphone is connected."
    },
);
pub const SOUND_SYSTEM_FAILED: (&str, &str) = (
    "Recorded without the computer's sound",
    if cfg!(target_os = "macos") { "macOS did not give Skyshot the sound. Try again; if it stays, restart Skyshot." } else { "Windows did not give Skyshot the sound. Try again; if it stays, restart Skyshot." },
);
/// A device that went during the recording (unplugged) with none to take its place. Where the
/// default one changed, the recording goes on with the new one's sound and says nothing.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (Windows only: a Mac follows its speakers)
pub const SOUND_SYSTEM_LOST: (&str, &str) = (
    "Recorded without part of the computer's sound",
    "The speakers changed during the recording, and no others could be recorded from then on. Check that speakers or headphones are connected.",
);
pub const SOUND_MIC_LOST: (&str, &str) = (
    "Recorded without part of the microphone",
    "The microphone was disconnected during the recording, and no other could be recorded from then on.",
);
pub const SOUND_MIC_SILENT: (&str, &str) = (
    "The microphone was silent",
    if cfg!(target_os = "macos") { "It gave no sound at all. Check that it is not muted, in macOS or on the microphone itself." } else { "It gave no sound at all. Check that it is not muted, in Windows or on the microphone itself." },
);
/// A microphone is silent when its loudest sample stays under this in a film longer than
/// `MIC_SILENT_AFTER_S` seconds.
pub const MIC_SILENT_PEAK: f32 = 0.0005;
pub const MIC_SILENT_AFTER_S: f64 = 3.0;
/// Only a completed frame or a departed control may retire the timer.
pub fn arrived<T>(control: &std::cell::RefCell<Option<T>>, advance: impl FnOnce(&mut T) -> bool) -> bool {
    let Ok(mut g) = control.try_borrow_mut() else { return false };
    g.as_mut().is_none_or(advance)
}

#[test]
fn an_arrival_tick_during_painting_keeps_the_timer() {
    let control = std::cell::RefCell::new(Some(2));
    let step = |left: &mut i32| {
        *left -= 1;
        *left == 0
    };
    {
        let _painting = control.borrow_mut();
        assert!(!arrived(&control, step), "a nested tick retired the timer");
    }
    assert!(!arrived(&control, step));
    assert!(arrived(&control, step));
    control.borrow_mut().take();
    assert!(arrived(&control, step));
}

/// Reopen a countdown selection after Stop or to retry an unsuitable area.
/// A lost screen or a broken recording must not start a fresh capture.
pub fn selection_after<T>(area: Option<T>, why: crate::steady::Why) -> Option<T> {
    use crate::steady::Why;
    area.filter(|_| matches!(why, Why::Fine | Why::Setup))
}

/// Keep the location on a line of its own so it can still be opened.
/// An early stop takes priority over a sound warning.
pub fn saved_note(why: crate::steady::Why, sound: Option<(&'static str, &'static str)>) -> Option<(&'static str, String)> {
    let elsewhere = crate::output::film_elsewhere();
    let warning = crate::steady::ended_note(why, true).or(sound);
    match (warning, elsewhere) {
        (Some((title, words)), Some((_, path))) if why != crate::steady::Why::Fine => Some((title, format!("{words} {path}"))),
        (Some((title, _)), Some((_, path))) => Some((title, path)),
        (Some((title, words)), None) => Some((title, words.to_string())),
        (None, note) => note,
    }
}

/// How long the control is, in units, with `n` sounds.
pub fn width(n: usize) -> f32 {
    PW + n as f32 * SND_W
}

/// How long the control of the recording that runs is (its sounds counted).
pub fn pill_w() -> f32 {
    width(SOUNDS.shown().len())
}

/// The button under a mouse position (window pixels, x only: the control is one row).
pub fn button_at(px: i32, scale: f32) -> Option<Button> {
    button_among(px, scale, &SOUNDS.shown())
}

/// The same, with `shown` the sounds the control has.
fn button_among(px: i32, scale: f32, shown: &[u8]) -> Option<Button> {
    let x = (px as f32 - (PM * scale).round()) / scale;
    let pw = width(shown.len());
    if (x - (pw - 20.0)).abs() <= 16.0 {
        Some(Button::Stop)
    } else if (x - (pw - 54.0)).abs() <= 16.0 {
        Some(Button::Pause)
    } else {
        shown.iter().enumerate().find(|(k, _)| (x - (SND_X + *k as f32 * SND_W)).abs() <= SND_W / 2.0 - 3.0).map(|(_, i)| Button::Sound(*i))
    }
}

/// The button under a mouse position (window pixels, both axes): within the round button's
/// 14 units, and `HIT_SLACK` more, up and down as well as across, so that a click in the
/// see-through margin around the capsule (its shadow) is no Stop. (`button_at` looks at x only.)
pub fn button_at_xy(px: i32, py: i32, scale: f32) -> Option<Button> {
    let y = (py as f32 - (PM * scale).round()) / scale;
    if (y - PH / 2.0).abs() > 14.0 + HIT_SLACK {
        return None;
    }
    button_at(px, scale)
}

/// How far outside a round button of the control a click still counts, in units.
pub const HIT_SLACK: f32 = 2.0;

/// The red frame just outside the recorded area of w x h pixels, in a buffer that is `g`
/// pixels larger on every side.
pub fn render_frame(buf: &mut [u8], lw: i32, lh: i32, g: i32, w: i32, h: i32, s: f32) {
    buf.fill(0);
    if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
        let bw = (2.0 * s).round().max(2.0);
        let (o, fw, fh) = (g as f32 - bw, w as f32 + 2.0 * bw, h as f32 + 2.0 * bw);
        fill_rect(&mut pm, o, o, fw, bw, RED, 255);
        fill_rect(&mut pm, o, o + fh - bw, fw, bw, RED, 255);
        fill_rect(&mut pm, o, o + bw, bw, fh - 2.0 * bw, RED, 255);
        fill_rect(&mut pm, o + fw - bw, o + bw, bw, fh - 2.0 * bw, RED, 255);
    }
}

/// The note shown once above a recording's control that Windows cannot keep out of captures.
#[cfg_attr(not(windows), allow(dead_code))] // (the Mac always keeps its control out)
pub const IN_FILM: &str = "Shown in the recording on this Windows";

/// The size of the window (pixels) for a note `text` in a capsule as the control's, its shadow's
/// margin round it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn note_size(text: &str, s: f32) -> (i32, i32) {
    let (tw, _) = text::measure(text, Font::Body, s);
    (((tw as f32 / s + 32.0 + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32)
}

/// That note: `text` in the middle of the control's glass capsule.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn render_note(buf: &mut [u8], lw: i32, lh: i32, s: f32, text: &str) {
    buf.fill(0);
    let o = (PM * s).round();
    let pw = (lw as f32 - 2.0 * o) / s;
    if let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) {
        capsule(&mut pm, o, pw, s);
    }
    let (tw, th) = text::measure(text, Font::Body, s);
    text::draw(buf, lw, lh, (lw - tw) / 2, (o + PH * s / 2.0).round() as i32 - th / 2, text, Font::Body, ink(), 255, s);
}

/// The body of such a control: a glass capsule `pw` units long and `PH` high with its soft
/// shadow, `o` pixels in from the window's corner. (Scrolling by hand has the same: ui/hand.rs.)
pub fn capsule(pm: &mut PixmapMut, o: f32, pw: f32, s: f32) {
    for i in (1..=8).rev() {
        let g = i as f32 * 1.5 * s;
        let f = 1.0 - i as f32 / 9.0;
        fill_rrect(pm, o - g, o - g + 3.0 * s, pw * s + 2.0 * g, PH * s + 2.0 * g, PH * s / 2.0 + g, 0x000000, (16.0 * f * f).round().max(1.0) as u8);
    }
    fill_rrect(pm, o, o, pw * s, PH * s, PH * s / 2.0, glass_rgb(), 240);
    stroke_rrect(pm, o, o, pw * s, PH * s, PH * s / 2.0, 1.0, layer(), la(40));
}

/// How the control looks beyond what it says: how far the Pause / Play glyph has crossed to the
/// one of the state it is in now (0: still the other, 1: there), and how lit each round button
/// is (Pause, then Stop: 0 to 1 with the pointer on it, up to 1.5 held down, `anim::lit`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub swap: f32,
    pub lit: [f32; 2],
    /// How lit each sound's button is (the computer's, the microphone), as `lit`.
    pub sound_lit: [f32; 2],
    /// How high each sound's bars stand, 0 to 1 (its level, eased), and the moment they are
    /// drawn at (seconds: the four bars of one sound move a little apart).
    pub bars: [f32; 2],
    pub t: f32,
}

impl Look {
    /// At rest: the glyph of the state it is in, and the button the pointer is on lit.
    pub fn at_rest(hover: Option<Button>) -> Look {
        let on = |b: Button| (hover == Some(b)) as u8 as f32;
        Look { swap: 1.0, lit: [on(Button::Pause), on(Button::Stop)], sound_lit: [on(Button::Sound(0)), on(Button::Sound(1))], bars: [0.0; 2], t: 0.0 }
    }
}

/// How high the four bars of a sound stand, 0 to 1 each, at `level` (0 to 1) and moment `t`:
/// the level as the ear hears it, each bar a share of it that sways a little on its own; a
/// floor of their own so that a quiet sound still shows its four.
pub fn bar_heights(level: f32, t: f32) -> [f32; 4] {
    const SHARE: [f32; 4] = [0.62, 1.0, 0.8, 0.5];
    let l = level.clamp(0.0, 1.0).sqrt();
    let mut h = [0.0; 4];
    for (i, v) in h.iter_mut().enumerate() {
        let sway = 0.8 + 0.2 * (t * 9.0 + i as f32 * 1.9).sin();
        *v = (0.14 + 0.86 * l * SHARE[i] * sway).clamp(0.14, 1.0);
    }
    h
}

/// How long the Pause and Play glyphs take to cross over when the recording is paused or goes
/// on (the state and the clock change at once; DESIGN: hover and small changes, 90 ms). Not
/// `anim::SWAP_S`, the 180 ms of a whole page's content crossing over: a glyph is a small change.
pub const GLYPH_S: f32 = crate::ui::anim::HOVER_IN;

/// The control: `secs` of recorded time, a dot that blinks, the two buttons; or "Saving…"
/// once it was stopped.
pub fn render(buf: &mut [u8], lw: i32, lh: i32, s: f32, secs: u64, paused: bool, blink: bool, stopping: bool, hover: Option<Button>) {
    render_with(buf, lw, lh, s, secs, paused, blink, stopping, Look::at_rest(hover));
}

/// An icon `a` of the way there (0 to 1): the icon drawn on its own, then laid on.
fn icon_a(pm: &mut PixmapMut, icon: Icon, cx: f32, cy: f32, size: f32, rgb: u32, a: f32) {
    if a >= 0.999 {
        draw_icon(pm, icon, cx, cy, size, rgb);
        return;
    }
    if a <= 0.004 {
        return;
    }
    let n = (size.ceil() as u32 + 4).max(4);
    let Some(mut tmp) = tiny_skia::Pixmap::new(n, n) else { return };
    draw_icon(&mut tmp.as_mut(), icon, n as f32 / 2.0, n as f32 / 2.0, size, rgb);
    let paint = tiny_skia::PixmapPaint { opacity: a, ..Default::default() };
    pm.draw_pixmap((cx - n as f32 / 2.0).round() as i32, (cy - n as f32 / 2.0).round() as i32, tmp.as_ref(), &paint, tiny_skia::Transform::identity(), None);
}

/// The control as `render` draws it, with its glyph crossing over and its buttons lit as `look`
/// says.
pub fn render_with(buf: &mut [u8], lw: i32, lh: i32, s: f32, secs: u64, paused: bool, blink: bool, stopping: bool, look: Look) {
    let label = if stopping { "Saving…".to_string() } else { format!("{:02}:{:02}", secs / 60, secs % 60) };
    buf.fill(0);
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        // (the control starts on a whole pixel at every scaling, so its edge stays sharp)
        let o = (PM * s).round();
        let u = |v: f32| o + v * s;
        let shown = SOUNDS.shown();
        let pw = width(shown.len());
        capsule(&mut pm, o, pw, s);
        if !stopping {
            // A blinking red dot while it records, a steady amber one while it is paused.
            if paused {
                fill_circle(&mut pm, u(20.0), u(PH / 2.0), 5.0 * s, 0xf3c969, 255);
            } else {
                // (with less motion it does not blink: steady red)
                fill_circle(&mut pm, u(20.0), u(PH / 2.0), 5.0 * s, RED, if blink || crate::ui::anim::reduced() { 255 } else { 90 });
            }
            // Each sound: its icon and four bars of how loud it is; muted, struck through and
            // flat. (Pointed at, the glowing tile of the rest of Skyshot, blue.)
            for (k, i) in shown.iter().enumerate() {
                let (cx, cy) = (u(SND_X + k as f32 * SND_W), u(PH / 2.0));
                let lit = look.sound_lit[*i as usize];
                hover_tile(&mut pm, cx - (SND_W / 2.0 - 4.0) * s, cy - 14.0 * s, (SND_W - 8.0) * s, 28.0 * s, 14.0 * s, lit, false, true, s);
                let off = SOUNDS.is_muted(*i as usize);
                let icon = match (i, off) {
                    (0, false) => Icon::Speaker,
                    (0, true) => Icon::SpeakerOff,
                    (_, false) => Icon::Mic,
                    _ => Icon::MicOff,
                };
                let ink_s = if lit > 0.5 { lit_ink(false) } else if off { muted() } else { ink() };
                draw_icon(&mut pm, icon, cx - 7.0 * s, cy, 15.0 * s, ink_s);
                let hs = if off { [0.14; 4] } else { bar_heights(look.bars[*i as usize], look.t) };
                for (j, hgt) in hs.iter().enumerate() {
                    let bh = (12.0 * hgt).max(2.0) * s;
                    let bx = cx + (3.5 + j as f32 * 3.5) * s;
                    fill_rrect(&mut pm, bx, cy - bh / 2.0, 2.0 * s, bh, 1.0 * s, if off { muted() } else { ACCENT }, 255);
                }
            }
            let [pause, stop] = look.lit;
            let (cx, cy) = (u(pw - 54.0), u(PH / 2.0));
            // (pointed at: the round glowing tile of the rest of Skyshot, red on Stop; held
            // down: firmer still until it is let go)
            fill_circle(&mut pm, cx, cy, 14.0 * s, layer(), la(32));
            hover_tile(&mut pm, cx - 14.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s, 14.0 * s, pause, false, true, s);
            let ink_p = if pause > 0.5 { lit_ink(false) } else { ink() };
            // (paused or going on: the old glyph gives way to the new one, in place)
            let swap = look.swap.clamp(0.0, 1.0);
            let (now, was) = if paused { (Icon::Play, Icon::Pause) } else { (Icon::Pause, Icon::Play) };
            icon_a(&mut pm, was, cx, cy, 17.0 * s, ink_p, 1.0 - swap);
            icon_a(&mut pm, now, cx, cy, 17.0 * s, ink_p, swap);
            let (cx, cy) = (u(pw - 20.0), u(PH / 2.0));
            hover_tile(&mut pm, cx - 14.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s, 14.0 * s, stop, true, true, s);
            fill_circle(&mut pm, cx, cy, 14.0 * s, RED, (215.0 + 40.0 * stop.min(1.0)) as u8);
            // (held down: the deeper red of a button that ends something)
            if stop > 1.0 {
                fill_circle(&mut pm, cx, cy, 14.0 * s, RED_FILL, ((stop - 1.0) * 2.0 * 200.0).min(200.0) as u8);
            }
            draw_icon(&mut pm, Icon::Stop, cx, cy, 17.0 * s, 0xffffff);
        }
    }
    let (tw, th) = text::measure(&label, Font::Strong, s);
    let o = (PM * s).round();
    // "Saving…" sits in the middle; the time sits beside the red dot.
    let tx = if stopping { o + (pill_w() * s - tw as f32) / 2.0 } else { o + 34.0 * s };
    text::draw(buf, lw, lh, tx.round() as i32, (o + PH * s / 2.0).round() as i32 - th / 2, &label, Font::Strong, ink(), 255, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_recording_does_not_take_a_fresh_capture() {
        use crate::steady::Why::*;
        for reason in [DiskFull, Broke, ScreenGone, Refused] {
            assert_eq!(selection_after(Some(42), reason), None, "{reason:?}");
        }
        for reason in [Fine, Setup] {
            assert_eq!(selection_after(Some(42), reason), Some(42));
            assert_eq!(selection_after(None::<u32>, reason), None);
        }
    }

    /// With sounds the control is longer by a button for each, between the clock and Pause:
    /// a click on one is that sound (to mute it), Pause and Stop stay at the right end; a quiet
    /// sound still shows its four bars, a loud one fills them; without sounds nothing moved.
    #[test]
    fn the_sounds_have_their_buttons_and_bars() {
        let s = 1.5;
        let o = (PM * s).round();
        let px = |v: f32| (o + v * s).round() as i32;
        // (a control of its own, not the one of the recording: the tests run side by side)
        let snd = Sounds::new();
        assert_eq!(width(snd.shown().len()), PW);
        assert_eq!(button_among(px(PW - 54.0), s, &snd.shown()), Some(Button::Pause));
        snd.reset([true, true]);
        let pw = width(snd.shown().len());
        assert_eq!(pw, PW + 2.0 * SND_W);
        assert_eq!(button_among(px(SND_X), s, &snd.shown()), Some(Button::Sound(0)));
        assert_eq!(button_among(px(SND_X + SND_W), s, &snd.shown()), Some(Button::Sound(1)));
        assert_eq!(button_among(px(pw - 54.0), s, &snd.shown()), Some(Button::Pause));
        assert_eq!(button_among(px(pw - 20.0), s, &snd.shown()), Some(Button::Stop));
        // (only the microphone: it takes the first place)
        snd.reset([false, true]);
        assert_eq!(button_among(px(SND_X), s, &snd.shown()), Some(Button::Sound(1)));
        assert!(!snd.is_muted(1));
        snd.toggle_mute(1, 0);
        assert!(snd.is_muted(1));
        snd.reset([false, false]);
        assert!(!snd.is_muted(1), "a new recording begins with nothing muted");
        // (the bars: a floor for silence, higher with more sound, never past full)
        let quiet = bar_heights(0.0, 0.3);
        let loud = bar_heights(1.0, 0.3);
        assert!(quiet.iter().all(|h| (*h - 0.14).abs() < 1e-6));
        assert!(loud.iter().zip(&quiet).all(|(l, q)| l > q) && loud.iter().all(|h| *h <= 1.0));
        // (a level not heard again for a moment falls to nothing: loopback is silent then)
        snd.heard(0, 0.8);
        assert!(snd.level(0) > 0.7);
    }

    /// What was heard while a sound was muted is silent also when it is brought back before that
    /// sound reaches the film, and what was heard before the click is not.
    #[test]
    fn a_mute_counts_from_the_click() {
        let snd = Sounds::new();
        snd.reset([true, true]);
        // (muted from 1 s to 2 s and from 3 s on; the sound by the tenth of a second)
        [1u64, 2, 3].iter().for_each(|s| snd.toggle_mute(1, s * 10_000_000));
        let heard = |i: usize, from: u64| {
            let mut v = vec![1.0f32; 480 * 2];
            snd.hush(i, from * 1_000_000, 4_800, &mut v);
            v.iter().filter(|v| **v != 0.0).count() / 2
        };
        assert_eq!([0, 9, 10, 19, 20, 21, 29, 30, 99].map(|t| heard(1, t)), [480, 384, 0, 0, 384, 480, 384, 0, 0]);
        assert_eq!(heard(0, 15), 480, "the other sound");
        snd.reset([true, true]);
        assert_eq!(heard(1, 15), 480, "a new recording");
    }

    /// A click counts on Pause or Stop only on the round button, not anywhere in its column:
    /// above or below it, in the capsule's shadow, it is nothing.
    #[test]
    fn a_click_hits_the_round_buttons_only_where_they_are() {
        for s in [1.0f32, 1.5, 2.0] {
            let o = (PM * s).round();
            let px = |v: f32| (o + v * s).round() as i32;
            let (stop, pause, mid) = (px(PW - 20.0), px(PW - 54.0), px(PH / 2.0));
            assert!(button_at_xy(stop, mid, s) == Some(Button::Stop), "{s}");
            assert!(button_at_xy(pause, mid, s) == Some(Button::Pause), "{s}");
            // (on the button's edge: still it)
            assert!(button_at_xy(stop, px(PH / 2.0 + 14.0), s) == Some(Button::Stop), "{s}");
            // (in the shadow above and below the capsule, at the same x: nothing)
            assert!(button_at_xy(stop, px(-6.0), s).is_none(), "{s}");
            assert!(button_at_xy(stop, px(PH + 6.0), s).is_none(), "{s}");
            assert!(button_at_xy(pause, (o - 10.0 * s) as i32, s).is_none(), "{s}");
        }
    }

    /// Paused or going on, the glyph crosses over in place: at the start of the way it is
    /// still the old one, at its end the new one; the rest of the control is the same picture.
    #[test]
    fn the_pause_glyph_crosses_to_play_and_a_held_button_is_firmer() {
        let s = 1.5;
        let (w, h) = (((PW + 2.0 * PM) * s).round() as i32, ((PH + 2.0 * PM) * s).round() as i32);
        let pic = |paused: bool, look: Look| {
            let mut b = vec![0u8; (w * h * 4) as usize];
            render_with(&mut b, w, h, s, 5, paused, true, false, look);
            b
        };
        // (the glyph's square, round Pause)
        let o = (PM * s).round();
        let (cx, cy) = ((o + (PW - 54.0) * s) as i32, (o + PH / 2.0 * s) as i32);
        let glyph = |b: &[u8]| -> Vec<u8> {
            let r = (9.0 * s) as i32;
            (cy - r..cy + r).flat_map(|y| (cx - r..cx + r).flat_map(move |x| { let k = ((y * w + x) * 4) as usize; [k, k + 1, k + 2] })).map(|k| b[k]).collect()
        };
        let rest = Look::at_rest(None);
        // just paused: still the Pause glyph; then Play
        assert_eq!(glyph(&pic(true, Look { swap: 0.0, ..rest })), glyph(&pic(false, rest)));
        assert_eq!(glyph(&pic(true, rest)), glyph(&pic(true, Look { swap: 1.0, ..rest })));
        let half = glyph(&pic(true, Look { swap: 0.5, ..rest }));
        assert!(half != glyph(&pic(true, rest)) && half != glyph(&pic(false, rest)), "half way is neither");
        // the old picture of a control at rest is unchanged
        let mut a = vec![0u8; (w * h * 4) as usize];
        render(&mut a, w, h, s, 5, false, true, false, Some(Button::Stop));
        assert!(a == pic(false, Look::at_rest(Some(Button::Stop))));
        // held down: the tile under Pause is firmer than with the pointer only on it
        let sum = |b: &[u8]| glyph(b).iter().map(|v| *v as u64).sum::<u64>();
        let on = pic(false, Look { lit: [1.0, 0.0], ..rest });
        let held = pic(false, Look { lit: [crate::ui::anim::lit(1.0, 1.0), 0.0], ..rest });
        assert!(sum(&held) != sum(&on), "pressed looks like pointed at");
    }
}
