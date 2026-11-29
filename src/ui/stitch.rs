//! Lining up two pictures of a scrolled page (for the scrolling capture).

/// One number per row of the picture. The whole width counts except a strip at the right,
/// where a scroll bar would be: it moves differently from the page.
pub fn row_hashes(px: &[u8], w: usize, h: usize) -> Vec<u64> {
    let (x0, x1) = (0, w - (w / 16).clamp(8, 40).min(w / 2));
    (0..h)
        .map(|y| {
            let row = &px[(y * w + x0) * 4..(y * w + x1) * 4];
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            for p in row.chunks_exact(4) {
                // (the alpha byte is left out)
                hash = (hash ^ (p[0] as u64 | (p[1] as u64) << 8 | (p[2] as u64) << 16)).wrapping_mul(0x100_0000_01b3);
            }
            hash
        })
        .collect()
}

/// How many rows the content moved up between two pictures, if they line up.
///
/// Row y of the new picture should equal row y + d of the old one. The top fifth is left out
/// (headers that stay in place), and rows that look like their neighbour (blank space) do not
/// count as evidence, so an empty stretch cannot fake a match.
pub fn shift(a: &[u64], b: &[u64]) -> Option<usize> {
    let h = a.len();
    let y0 = h / 5;
    let mut best: Option<(usize, usize)> = None; // (d, rows of evidence)
    for d in 1..h.saturating_sub(y0 + 16) {
        let (mut same, mut total, mut evidence) = (0usize, 0usize, 0usize);
        for y in y0..h - d {
            total += 1;
            if b[y] == a[y + d] {
                same += 1;
                if y > 0 && b[y] != b[y - 1] {
                    evidence += 1;
                }
            }
        }
        if total >= 16 && same * 100 >= total * 94 && evidence >= 6 && best.map(|(_, e)| evidence > e).unwrap_or(true) {
            best = Some((d, evidence));
        }
    }
    best.map(|(d, _)| d)
}

/// How many upright strips a picture is cut into for `row_bands`.
pub const BANDS: usize = 16;

/// The same as `row_hashes`, but with one number per strip of each row: the picture is cut
/// into upright strips of equal width, so that parts of a window that stay in place while the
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
/// As `shift`, but a row counts as moved when at least half of its strips did: the page itself
/// decides, whatever stands still beside it. The top fifth is left out (headers that stay in
/// place), so are the last `bottom` rows (a bar that stays at the bottom), and rows that look
/// like their neighbour (blank space) are no evidence. `near` is how far the page was asked to
/// move: that neighbourhood is tried first, which is much quicker than trying everything.
pub fn shift_bands(a: &[[u64; BANDS]], b: &[[u64; BANDS]], bottom: usize, near: usize) -> Option<usize> {
    let h = a.len().min(b.len()).saturating_sub(bottom);
    let y0 = h / 5;
    let top = h.saturating_sub(y0 + 16);
    let try_range = |from: usize, to: usize| -> Option<usize> {
        let mut best: Option<(usize, usize)> = None; // (d, rows of evidence)
        for d in from.max(1)..to.min(top) {
            let (mut same, mut total, mut evidence) = (0usize, 0usize, 0usize);
            for y in y0..h - d {
                total += 1;
                let hits = b[y].iter().zip(&a[y + d]).filter(|(p, q)| p == q).count();
                if hits * 2 >= BANDS {
                    same += 1;
                    if y > 0 && b[y] != b[y - 1] {
                        evidence += 1;
                    }
                }
            }
            if total >= 16 && same * 100 >= total * 94 && evidence >= 6 && best.map(|(_, e)| evidence > e).unwrap_or(true) {
                best = Some((d, evidence));
            }
        }
        best.map(|(d, _)| d)
    };
    try_range(near.saturating_sub(8), near + 9).or_else(|| try_range(1, top))
}
