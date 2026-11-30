//! Motion: the few curves and helpers every moving thing uses (docs/DESIGN.md, "Motion").
//! A window that has something moving asks its system for frames only while it moves; when
//! the system asks for less motion (`set_reduced`), everything arrives at once.

// (the welcome will use the curves the Settings window does not need yet)
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};

static REDUCED: AtomicBool = AtomicBool::new(false);

/// The system says whether the user asked for less motion (each system tells at its start).
pub fn set_reduced(on: bool) {
    REDUCED.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// For things that arrive: fast at first, settling at the end.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// For things that travel: gentle at both ends.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// For marks that pop: a little past the end, then back.
pub fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.70158;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

/// Moves `cur` towards `target` so that the whole way (0 to 1) takes `time` seconds; `dt` is
/// the time since the last frame. True while it is still on its way.
pub fn approach(cur: &mut f32, target: f32, dt: f32, time: f32) -> bool {
    if reduced() || time <= 0.0 {
        *cur = target;
        return false;
    }
    let step = dt / time;
    if (*cur - target).abs() <= step {
        *cur = target;
        false
    } else {
        *cur += step * (target - *cur).signum();
        true
    }
}

/// How far a thing that started `since` seconds ago and takes `time` seconds has come, 0 to 1.
pub fn progress(since: f32, time: f32) -> f32 {
    if reduced() || time <= 0.0 {
        1.0
    } else {
        (since / time).clamp(0.0, 1.0)
    }
}

/// Cross-fades: `dst` (the new picture) becomes `old` at t = 0 and stays itself at t = 1.
/// Both are premultiplied pixels of the same size.
pub fn blend_from(dst: &mut [u8], old: &[u8], t: f32) {
    let k = (t.clamp(0.0, 1.0) * 256.0) as u32;
    if k >= 256 || dst.len() != old.len() {
        return;
    }
    for (d, o) in dst.iter_mut().zip(old) {
        *d = ((*d as u32 * k + *o as u32 * (256 - k)) >> 8) as u8;
    }
}

/// Between two values.
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A value that glides to where it is sent: fast at first, settling at the end.
#[derive(Clone, Copy)]
pub struct Glide {
    from: f32,
    to: f32,
    since: std::time::Instant,
    time: f32,
}

impl Glide {
    pub fn at(v: f32) -> Glide {
        Glide { from: v, to: v, since: std::time::Instant::now(), time: 0.0 }
    }

    /// Sends it to `v` over `time` seconds (at once when nothing is animated).
    pub fn go(&mut self, v: f32, time: f32, animate: bool) {
        if self.to == v {
            return;
        }
        *self = Glide { from: if animate { self.val() } else { v }, to: v, since: std::time::Instant::now(), time };
    }

    pub fn val(&self) -> f32 {
        if self.time <= 0.0 || self.from == self.to {
            return self.to;
        }
        let t = self.since.elapsed().as_secs_f32() / self.time;
        self.from + (self.to - self.from) * ease_out(t)
    }

    pub fn busy(&self) -> bool {
        self.from != self.to && self.since.elapsed().as_secs_f32() < self.time
    }
}
