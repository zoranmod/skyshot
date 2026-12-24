//! Settings on a screen that is lower than the window: a small laptop, or a larger one at 150 %
//! and more. The panel is then as high as the screen has room for (`set_room`), and what does
//! not fit is rolled under its header with the wheel, the page keys and Tab. The header with
//! the × stays, and so do the tabs at the left, as long as all of them fit. Where the screen
//! has room for the tallest tab (`H`), nothing here does anything.
//!
//! This is a part of the Settings window (a child module: it reaches the window's own list of
//! shapes): the tab is laid out as ever, and its list is moved before it is drawn (`rolled`).

use super::*;

/// How far the panel stays from the top and the foot of the screen's free part where it does
/// not fit whole.
const EDGE: f32 = 8.0;
/// How far a notch of the wheel rolls the tab: two rows.
pub const NOTCH: f32 = 2.0 * ROW;
/// Room left round a part that Tab reached and that had to be rolled into view.
const SHOWN_PAD: f32 = 10.0;
/// The least height at which the column of tabs stands whole, with the version under it. In a
/// lower window the tabs roll with the rest.
const SIDE_LEAST: f32 = TOP + TABS.len() as f32 * 40.0 + 30.0;

thread_local! {
    /// How high the panel may be (`set_room`).
    static ROOM: std::cell::Cell<f32> = const { std::cell::Cell::new(H) };
    /// The tab that was rolled, and how far.
    static ROLL: std::cell::Cell<Option<(usize, Glide)>> = const { std::cell::Cell::new(None) };
}

/// The system tells how high the free part of the window's screen is (without the taskbar, or
/// the menu bar and the Dock).
pub fn set_room(free: f32) {
    ROOM.with(|r| r.set(if free >= H { H } else { (free - 2.0 * EDGE).floor().max(HEAD + 2.0 * ROW) }));
}

/// How high the panel may be here.
pub fn room() -> f32 {
    ROOM.with(|r| r.get())
}

/// Down to where the parts of a tab reach.
fn low(cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) -> f32 {
    cards.iter().map(|c| c[0] + c[1]).chain(its.iter().map(|(_, r)| r[1] + r[3])).fold(0.0f32, f32::max)
}

/// The height a tab has where there is room for all of it: down to its lowest card or part,
/// with room under it, and never less than the column of tabs with the version under it needs.
pub(super) fn whole(cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) -> f32 {
    (low(cards, its) + 26.0).max(TOP + TABS.len() as f32 * 40.0 + 74.0)
}

/// Whether the tabs at the left roll too: they do not fit the panel.
fn tabs_roll() -> bool {
    room() < SIDE_LEAST
}

/// Where the foot of the column of tabs is, for a panel `hh` high.
pub(super) fn side_foot(hh: f32, cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) -> f32 {
    if tabs_roll() { whole(cards, its) } else { hh }
}

/// How far a tab can be rolled: 0 when all of it is seen.
fn most(cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) -> f32 {
    let all = if tabs_roll() { whole(cards, its) } else { low(cards, its) + 26.0 };
    (all - whole(cards, its).min(room())).max(0.0)
}

/// How far `tab` is rolled, on its way.
fn glide(tab: usize) -> Glide {
    ROLL.with(|r| r.get()).filter(|(t, _)| *t == tab).map(|(_, g)| g).unwrap_or_else(|| Glide::at(0.0))
}

/// Whether it still rolls.
pub(super) fn busy() -> bool {
    ROLL.with(|r| r.get()).is_some_and(|(_, g)| g.busy())
}

/// The window closed: the next one begins at the top.
pub(super) fn closed() {
    ROLL.with(|r| r.set(None));
}

fn to(tab: usize, y: f32, most: f32, smooth: bool) -> bool {
    let mut g = glide(tab);
    let y = y.clamp(0.0, most);
    let moves = g.target() != y;
    g.go(y, crate::ui::anim::SWAP_S, smooth && !crate::ui::anim::reduced());
    ROLL.with(|r| r.set(Some((tab, g))));
    moves
}

/// Rolls the tab down by `by` (up when it is negative), in a short glide or, for a finger on a
/// touchpad, at once. True when it moves.
pub fn turn(v: &View, s: f32, by: f32, smooth: bool) -> bool {
    let (cards, its) = build(v, s);
    to(v.tab, glide(v.tab).target() + by, most(&cards, &its), smooth)
}

/// Rolls the tab by what is seen of it at once, less a row (Page Down; Page Up when not `down`).
pub fn page(v: &View, s: f32, down: bool) -> bool {
    let by = room() - HEAD - ROW;
    turn(v, s, if down { by } else { -by }, true)
}

/// Rolls the tab so that `item`, which Tab reached, is seen.
pub(super) fn show(v: &View, s: f32, item: Item) {
    let (cards, its) = build(v, s);
    let most = most(&cards, &its);
    let Some((_, r)) = its.iter().find(|(i, _)| *i == item).filter(|_| most > 0.0) else { return };
    let (seen, at) = ((HEAD + SHOWN_PAD, room() - SHOWN_PAD), glide(v.tab).target());
    to(v.tab, at.min(r[1] - seen.0).max(r[1] + r[3] - seen.1), most, true);
}

/// The part under (x, y) (design units, from the panel's corner): as it is once the tab has
/// slid in and rolled to where it goes.
pub fn item_at(v: &View, s: f32, x: f32, y: f32) -> Option<Item> {
    let mut v = v.clone();
    v.slide = 0.0;
    let (cards, its) = build(&v, s);
    let most = most(&cards, &its);
    let off = glide(v.tab).target().min(most);
    items(&v, s).into_iter().find(|(i, r)| {
        let stays = *i == Item::Close || (matches!(i, Item::Tab(_)) && !tabs_roll());
        // (what lies under the header, or past the foot, is not there to be pressed)
        let seen = stays || most == 0.0 || (HEAD..room()).contains(&y);
        let y = if stays { y } else { y + off };
        seen && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
    }).map(|(i, _)| i)
}

/// Moves a shape `up` pixels higher, and says where it begins from the left (a round one: its
/// middle).
fn lift(op: &mut Op, up: i32) -> f32 {
    let at: &mut [f32] = match op {
        Op::Ground(_) | Op::Cover(_) => return 0.0,
        Op::Preset(_, _, [x, y, ..], ..) | Op::Text(_, x, y, ..) | Op::Big(_, x, y, ..) => {
            *y -= up;
            return *x as f32;
        }
        Op::RRect(r, ..) | Op::Spinner(r, _) => r,
        Op::Stroke(r, ..) | Op::Tile(r, ..) => r,
        Op::Rect(r, ..) | Op::Icon(_, r, _) | Op::Chevron(r, _) => r,
        Op::Circle(r, ..) | Op::Logo(r) => r,
        Op::Glass(r, _) => r,
    };
    at[1] -= up as f32;
    at[0]
}

/// How far the tab is rolled now, on its way included.
pub(super) fn rolled_by(v: &View, cards: &[[f32; 2]], its: &[(Item, [f32; 4])]) -> f32 {
    glide(v.tab).val().clamp(0.0, most(cards, its))
}

/// The list of a tab that does not fit the panel, as it is seen now: what is under the header
/// moved up, the ground laid over what then reaches into the header and past the foot, and the
/// header, the tabs, and a thin bar for how far it is rolled on top. The groups of options on
/// their way, and the parts, move with it. A tab that fits is left as it is.
pub(super) fn rolled(ops: &mut Vec<Laid>, lays: &mut [Lay], v: &View, cards: &[[f32; 2]], its: &mut [(Item, [f32; 4])], (lh, s): (i32, f32)) {
    let most = most(cards, its);
    let Some(Laid { op: Op::Ground(hh), .. }) = ops.first().filter(|_| most > 0.0) else { return };
    let hh = *hh;
    let now = rolled_by(v, cards, its);
    let up = (now * s).round() as i32;
    let px = |d: f32| ((M + d) * s).round() as i32;
    let (head, foot, side) = (px(HEAD), px(hh) - (2.0 * s).round() as i32, px(SIDE) as f32);
    let mut out: Vec<Laid> = Vec::with_capacity(ops.len() + 6);
    let mut stays: Vec<Laid> = Vec::new();
    for mut l in ops.drain(..) {
        if matches!(l.op, Op::Ground(_)) {
            out.push(l);
        } else if l.y0 < head || (!tabs_roll() && lift(&mut l.op, 0) < side) {
            stays.push(l);
        } else {
            lift(&mut l.op, up);
            (l.y0, l.y1) = ((l.y0 - up).max(head), (l.y1 - up).min(foot));
            if l.y0 < l.y1 {
                out.push(l);
            }
        }
    }
    out.push(Laid { op: Op::Cover(hh), y0: 0, y1: head });
    out.push(Laid { op: Op::Cover(hh), y0: foot, y1: lh });
    out.append(&mut stays);
    // (a hairline under the header once something lies under it, and the bar: as in the
    // clipboard history)
    let mut pm = Rec { ops: Vec::new(), lh, line: [0; 4] };
    let line = (la(16) as f32 * (now / EDGE).min(1.0)) as u8;
    if line > 0 {
        let from = if tabs_roll() { px(0.0) as f32 } else { side };
        fill_rect(&mut pm, from + 1.0, head as f32 - 1.0, px(W) as f32 - 2.0 - from, 1.0, layer(), line);
    }
    let (track, seen) = (hh - HEAD - 16.0, hh - HEAD);
    let (len, at) = (track * seen / (seen + most), track * now / (seen + most));
    fill_rrect(&mut pm, (M + W - P / 2.0 - 1.5) * s, (M + HEAD + 8.0 + at) * s, 3.0 * s, len * s, 1.5 * s, layer(), la(60));
    out.append(&mut pm.ops);
    *ops = out;
    for lay in lays {
        lay.up = up;
        (lay.at[1], lay.at[3]) = ((lay.at[1] - up).max(head), (lay.at[3] - up).min(foot));
        lay.at[3] = lay.at[3].max(lay.at[1]);
    }
    for (_, r) in its {
        r[1] -= up as f32 / s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screens (pixels), at every scaling Windows offers; its taskbar is 48 units high.
    const SCREENS: [(f32, f32); 4] = [(1366.0, 768.0), (1920.0, 1080.0), (1920.0, 1200.0), (2560.0, 1440.0)];
    const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
    const TASKBAR: f32 = 48.0;

    fn view(tab: usize) -> View {
        View { tab, hover: None, hover_a: 1.0, knobs: [0.0; SWITCHES], slide: 0.0, height: 0.0, focus: None }
    }

    /// Whatever the screen and its scaling, the window is as high as the screen's free part at
    /// most, and everything in it can be reached: the × at once, every other part, and the foot
    /// of every tab, once it is rolled there with the wheel. Where the window fits, nothing rolls.
    #[test]
    fn everything_is_within_reach_on_a_low_screen() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::ui::anim::test_reduced(Some(true));
        let mut rolled = 0;
        for (wide, high) in SCREENS {
            for s in SCALES {
                let (free, w) = (high / s - TASKBAR, wide / s);
                set_room(free);
                assert!(room() <= free && (free < H || room() == H), "{wide} x {high} at {s}");
                for tab in 0..TABS.len() {
                    let v = view(tab);
                    closed();
                    let hh = tab_height(&v, s);
                    assert!(hh <= room(), "tab {tab} is {hh} high, {free} are free");
                    let foot = {
                        let (cards, its) = build(&v, s);
                        low(&cards, &its)
                    };
                    for (item, r) in items(&v, s) {
                        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                        let over = |rolled: f32| item_at(&v, s, x, y - rolled);
                        // (what lies over the row it is in is found first: the same as when all
                        // of the tab is seen)
                        let want = items(&v, s).into_iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(i, _)| i);
                        closed();
                        let stays = item == Item::Close || (matches!(item, Item::Tab(_)) && !tabs_roll());
                        if item == Item::Close {
                            // (the screen may be narrower than the window: half of what is over at each side)
                            assert!(r[0] + r[2] <= W - ((W - w) / 2.0).max(0.0), "the × at {wide} x {high}, {s}");
                        }
                        // (a notch at a time, until it is seen or nothing moves any more)
                        while !stays && y - glide(tab).target() > room() - SHOWN_PAD && turn(&v, s, NOTCH, true) {
                            rolled += 1;
                        }
                        let at = if stays { 0.0 } else { glide(tab).target() };
                        assert_eq!(over(at), want, "{item:?} of tab {tab} at {wide} x {high}, {s}");
                    }
                    // (the foot of the tab, with the room under it; and back up to its top)
                    while page(&v, s, true) {}
                    assert!(foot - glide(tab).target() <= hh - 20.0, "the foot of tab {tab} at {wide} x {high}, {s}");
                    if free >= H {
                        assert_eq!(glide(tab).target(), 0.0, "nothing rolls where it fits");
                    }
                    while page(&v, s, false) {}
                    assert_eq!(glide(tab).target(), 0.0);
                }
            }
        }
        assert!(rolled > 0);
        closed();
        set_room(H);
        crate::ui::anim::test_reduced(None);
    }

    /// Tab goes through every part of a tab that does not fit, and each it reaches is seen.
    #[test]
    fn what_tab_reaches_is_rolled_into_view() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::ui::anim::test_reduced(Some(true));
        for free in [320.0, 500.0, 672.0] {
            set_room(free);
            for tab in 0..TABS.len() {
                for back in [false, true] {
                    let mut v = view(tab);
                    for _ in 0..items(&v, 1.0).len() {
                        let Some(i) = focus_step(&v, 1.0, back) else { break };
                        v.focus = Some(i);
                        let Some((_, r)) = build(&v, 1.0).1.into_iter().find(|(k, _)| *k == i) else { continue };
                        let y = r[1] - glide(tab).target();
                        assert!(y >= HEAD && y + r[3] <= tab_height(&v, 1.0), "{i:?} of tab {tab} with {free} free: {y} to {}", y + r[3]);
                    }
                }
            }
        }
        closed();
        set_room(H);
        crate::ui::anim::test_reduced(None);
    }

    /// A rolled tab, drawn over the frame before it, is pixel for pixel the one drawn whole;
    /// the header stays as it was, nothing is drawn past the panel's foot, and where the tab
    /// is at its top it looks as it does on a high screen, down to the foot.
    #[test]
    fn a_rolled_tab_is_drawn_under_the_header_and_over_the_foot() {
        let _one = crate::config::PRESET_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::ui::anim::test_clock(Some(60_000_000));
        crate::ui::anim::test_reduced(Some(true));
        for (s, free) in [(1.0f32, 672.0f32), (1.5, 500.0), (2.0, 336.0)] {
            let (lw, lh) = (((W + 2.0 * M) * s).round() as i32, ((H + 2.0 * M) * s).round() as i32);
            let new = || vec![0u8; (lw * lh * 4) as usize];
            let row = |y: f32| (((M + y) * s).round() as i32 * lw * 4) as usize;
            for tab in 0..TABS.len() {
                // (another test may change the theme, which is everybody's, for a moment: tried
                // again when it did)
                let tried = (0..40).find_map(|_| {
                    let th = theme();
                    let v = view(tab);
                    closed();
                    set_room(H);
                    let mut high = new();
                    draw(&mut high, lw, lh, s, &v, None);
                    closed();
                    set_room(free);
                    let mut kept = new();
                    draw(&mut kept, lw, lh, s, &v, None);
                    let top = kept.clone();
                    let mut empty = new();
                    let hh = tab_height(&v, s);
                    let mut frames = Vec::new();
                    for by in [37.0, 60.0, 400.0, -90.0] {
                        turn(&v, s, by, true);
                        draw(&mut kept, lw, lh, s, &v, None);
                        LAST.with(|l| l.borrow_mut().take());
                        let mut whole = new();
                        draw(&mut whole, lw, lh, s, &v, None);
                        LAST.with(|l| l.borrow_mut().take());
                        frames.push((by, glide(tab).target() > 0.0, kept.clone(), whole));
                    }
                    play(&mut empty, &Ctx { lw, lh, s, bd: None }, &[Laid { op: Op::Ground(hh), y0: 0, y1: lh }], None);
                    if theme() != th {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        return None;
                    }
                    Some((high, top, empty, hh, frames))
                });
                let (high, top, empty, hh, frames) = tried.expect("the theme never stayed");
                let what = format!("tab {tab} at {s} with {free} free");
                // (the header, and the content from the edge of the tabs to the bar at the right)
                assert!(top[..row(HEAD)] == high[..row(HEAD)], "{what}: the header");
                let cols = (((M + SIDE + 4.0) * s) as usize * 4)..(((M + W - P) * s) as usize * 4);
                for y in (row(HEAD)..row(hh - 30.0)).step_by(lw as usize * 4) {
                    assert!(top[y + cols.start..y + cols.end] == high[y + cols.start..y + cols.end], "{what}: at its top, row {}", y / (lw as usize * 4));
                }
                for (by, rolled, kept, whole) in frames {
                    assert!(kept == whole, "{what}, rolled by {by}: not as drawn whole");
                    assert!(kept[..row(HEAD - 2.0)] == top[..row(HEAD - 2.0)], "{what}, rolled by {by}: the header moved");
                    assert!(kept[row(hh - 1.0)..] == empty[row(hh - 1.0)..], "{what}, rolled by {by}: something past the foot");
                    assert_eq!(rolled, kept[row(HEAD)..row(hh - 3.0)] != top[row(HEAD)..row(hh - 3.0)], "{what}, rolled by {by}");
                }
            }
        }
        closed();
        set_room(H);
        crate::ui::anim::test_reduced(None);
        crate::ui::anim::test_clock(None);
    }
}
