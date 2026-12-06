//! Lining up two pictures of a scrolled page (for the scrolling capture).

/// How many upright strips a picture is cut into for `row_bands`.
pub const BANDS: usize = 16;

/// How far (in units, points on a Mac) the pointer has to be moved from where the capture
/// keeps it to stop a scrolling capture: a deliberate move, not a hand twitching on the mouse.
pub const STOP_MOVE: f32 = 40.0;

/// One number per upright strip of each row of the picture: the picture is cut into strips
/// of equal width, so that parts of a window that stay in place while the
/// page moves (a sidebar, the window's edges, a scroll bar) only spoil their own strips.
pub fn row_bands(px: &[u8], w: usize, h: usize) -> Vec<[u64; BANDS]> {
    let bw = (w / BANDS).max(1);
    (0..h)
        .map(|y| {
            let mut out = [0u64; BANDS];
            for (i, slot) in out.iter_mut().enumerate() {
                let (x0, x1) = ((i * bw).min(w), ((i + 1) * bw).min(w));
                let mut hash = 0xcbf2_9ce4_8422_2325u64;
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    // (the alpha byte is left out)
                    hash = (hash ^ (p[0] as u64 | (p[1] as u64) << 8 | (p[2] as u64) << 16)).wrapping_mul(0x100_0000_01b3);
                }
                *slot = hash;
            }
            out
        })
        .collect()
}

/// How many rows at the bottom of two pictures are the same in both: a bar that stays in
/// place while the page moves under it (0 when the bottom moved like the rest).
pub fn still_bottom(a: &[[u64; BANDS]], b: &[[u64; BANDS]]) -> usize {
    let h = a.len().min(b.len());
    (0..h).rev().take_while(|y| a[*y] == b[*y]).count()
}

/// How many rows the content moved up between two pictures, by their `row_bands`.
///
/// Row y of the new picture should equal row y + d of the old one. Only the strips that changed
/// between the two pictures have a say (a sidebar that stands still has none), and a row counts as moved when most of those strips
/// did. The top eighth is left out (headers that stay in place), so are the last `bottom` rows
/// (a bar that stays at the bottom), and rows that look like their neighbour (blank space) are
/// no evidence. A part of the rows may fail (something that popped up over the page): the
/// shift that most rows agree on wins. `near` is how far the page was asked to move: that
/// neighbourhood is tried first, which is much quicker than trying everything.
pub fn shift_bands(a: &[[u64; BANDS]], b: &[[u64; BANDS]], bottom: usize, near: usize) -> Option<usize> {
    let h = a.len().min(b.len()).saturating_sub(bottom);
    // (an eighth at the top is left out here, so that pictures may overlap by less)
    let y0 = h / 8;
    let top = h.saturating_sub(y0 + 16);
    // The strips in which at least a fifth of the rows changed: the page itself.
    let mut moving = [false; BANDS];
    let mut n_moving = 0;
    for (i, m) in moving.iter_mut().enumerate() {
        let changed = (y0..h).filter(|y| a[*y][i] != b[*y][i]).count();
        *m = changed * 5 >= h - y0;
        n_moving += *m as usize;
    }
    if n_moving == 0 {
        return None;
    }
    let try_range = |from: usize, to: usize| -> Option<usize> {
        let mut best: Option<(usize, usize, usize)> = None; // (d, share of rows in 1/1000, evidence)
        for d in from.max(1)..to.min(top) {
            let (mut same, mut total, mut evidence) = (0usize, 0usize, 0usize);
            for y in y0..h - d {
                total += 1;
                let hits = (0..BANDS).filter(|i| moving[*i] && b[y][*i] == a[y + d][*i]).count();
                if hits * 5 >= n_moving * 3 {
                    same += 1;
                    if y > 0 && b[y] != b[y - 1] {
                        evidence += 1;
                    }
                }
            }
            let share = same * 1000 / total.max(1);
            if total >= 16 && share >= 750 && evidence >= 6 && best.map(|(_, s, e)| (share, evidence) > (s, e)).unwrap_or(true) {
                best = Some((d, share, evidence));
            }
        }
        best.map(|(d, _, _)| d)
    };
    try_range(near.saturating_sub(8), near + 9).or_else(|| try_range(1, top))
}

/// Paints over what stood still at the sides of the area while the page moved (a sidebar, the
/// window's own edges) in the rows just added from `cur`, so that it shows once, at the top,
/// instead of over and over down the picture. `rows` is the height of the part that moves;
/// `gap` is how wide a stretch that does move (a scroll bar at the very edge) may be without
/// ending a side.
#[allow(dead_code)] // (one of the two systems does not use it yet)
pub fn clear_sides(prev: &[u8], cur: &[u8], added: &mut [u8], w: usize, rows: usize, gap: usize) {
    let (left, right) = still_sides(prev, cur, w, rows, gap);
    paint_sides(cur, added, w, rows, left, right);
}

/// How many columns at the left and at the right of the area stood still between two pictures
/// while the page moved: (left, right), 0 where there is no such side.
pub fn still_sides(prev: &[u8], cur: &[u8], w: usize, rows: usize, gap: usize) -> (usize, usize) {
    // Which columns stood still: at most four rows in a hundred changed (a sidebar that marks
    // where the reader is changes a little).
    let mut changed = vec![0u32; w];
    for y in 0..rows {
        let (ra, rb) = (&prev[y * w * 4..(y + 1) * w * 4], &cur[y * w * 4..(y + 1) * w * 4]);
        for (x, (p, q)) in ra.chunks_exact(4).zip(rb.chunks_exact(4)).enumerate() {
            changed[x] += (p[..3] != q[..3]) as u32;
        }
    }
    let still: Vec<bool> = changed.iter().map(|n| *n as usize * 25 <= rows).collect();
    // How far the still part reaches in from each edge.
    let reach = |cols: &mut dyn Iterator<Item = usize>| -> usize {
        let (mut reach, mut moving, mut n) = (0, 0, 0);
        for x in cols {
            n += 1;
            if still[x] {
                reach = n;
                moving = 0;
            } else {
                moving += 1;
                if moving > gap {
                    break;
                }
            }
        }
        reach
    };
    // A side has to end in a clean gutter: a stretch where nothing changed at all. Without
    // this the ends of the page's own lines of text, which change only here and there, would
    // count as part of the side and be painted over.
    let clean = |n: usize, col: &dyn Fn(usize) -> usize| -> usize {
        let mut n = n;
        while n > 0 && !(n >= 16 && (n - 16..n).all(|i| changed[col(i)] == 0)) {
            n -= 1;
        }
        n
    };
    let left = clean(reach(&mut (0..w)), &|i| i);
    let right = clean(reach(&mut (0..w).rev()), &|i| w - 1 - i);
    // (a page that did not move at all has no sides; a few pixels of edge are not worth it)
    if left + right >= w {
        return (0, 0);
    }
    (if left >= 40 { left } else { 0 }, if right >= 40 { right } else { 0 })
}

/// Paints the first `left` and the last `right` columns of the rows in `added` plain, each
/// column in the colour most of it has in `cur`.
pub fn paint_sides(cur: &[u8], added: &mut [u8], w: usize, rows: usize, left: usize, right: usize) {
    for x in (0..left).chain(w - right..w) {
        let c = column_colour(cur, w, rows, x);
        for row in added.chunks_exact_mut(w * 4) {
            row[x * 4..x * 4 + 3].copy_from_slice(&c);
        }
    }
}

/// The colour most of a column has: its background. (Every fourth row is plenty.)
fn column_colour(cur: &[u8], w: usize, rows: usize, x: usize) -> [u8; 3] {
    let mut seen: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
    for y in (0..rows).step_by(4) {
        let i = (y * w + x) * 4;
        *seen.entry([cur[i], cur[i + 1], cur[i + 2]]).or_insert(0) += 1;
    }
    seen.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c).unwrap_or([255; 3])
}

/// A sidebar that stood still and then starts to leave (at the end of the page it is pushed
/// up with the page) would show a piece of itself once more. `still` is the last picture in
/// which the side stood still, in the columns `x0..x1`. This finds how far up the side has
/// gone since then, and paints plain the rows of `added` (the last `d` rows of `cur`) that
/// lie within it. Rows below the side (a footer as wide as the page) are left alone.
#[allow(dead_code)] // (one of the two systems does not use it yet)
pub fn clear_leaving_side(still: &[u8], cur: &[u8], added: &mut [u8], w: usize, rows: usize, d: usize, x0: usize, x1: usize) {
    if x1 <= x0 || d == 0 || d > rows {
        return;
    }
    // One number per row of the strip, and whether the row has anything in it.
    let strip = |px: &[u8]| -> Vec<(u64, bool)> {
        (0..rows)
            .map(|y| {
                let r = &px[(y * w + x0) * 4..(y * w + x1) * 4];
                let mut hash = 0xcbf2_9ce4_8422_2325u64;
                let mut plain = true;
                for p in r.chunks_exact(4) {
                    hash = (hash ^ (p[0] as u64 | (p[1] as u64) << 8 | (p[2] as u64) << 16)).wrapping_mul(0x100_0000_01b3);
                    plain &= p[..3] == r[..3];
                }
                (hash, !plain)
            })
            .collect()
    };
    let (a, b) = (strip(still), strip(cur));
    // From where to where the side reached when it stood still.
    let (Some(first), Some(last)) = (a.iter().position(|r| r.1), a.iter().rposition(|r| r.1)) else { return };
    // How far up it has gone: the shift at which the most rows with something in them are the
    // same in both pictures.
    let mut best = (0usize, 0usize);
    for m in 0..rows.saturating_sub(24) {
        let n = (0..rows - m).filter(|y| b[*y].1 && b[*y].0 == a[*y + m].0).count();
        if n > best.1 {
            best = (m, n);
        }
    }
    let (m, n) = best;
    if n < 24 {
        return;
    }
    let colours: Vec<[u8; 3]> = (x0..x1).map(|x| column_colour(cur, w, rows, x)).collect();
    for (k, row) in added.chunks_exact_mut(w * 4).enumerate() {
        let y = rows - d + k;
        if (first..=last).contains(&(y + m)) {
            for (x, c) in (x0..x1).zip(&colours) {
                row[x * 4..x * 4 + 3].copy_from_slice(c);
            }
        }
    }
}

/// Whether two pictures are the same but for a few rows (a blinking caret, a spinner).
pub fn settled(a: &[u8], b: &[u8], w: usize) -> bool {
    let row = w * 4;
    let rows = a.len() / row;
    a.len() == b.len() && a.chunks_exact(row).zip(b.chunks_exact(row)).filter(|(p, q)| p != q).count() * 50 <= rows
}
