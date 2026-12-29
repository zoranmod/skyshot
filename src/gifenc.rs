//! Animated GIFs from a stream of screen pictures, fast enough for a recording's 12 frames a
//! second at 4K. Making a frame the plain way (a new palette for the whole picture, every
//! pixel matched to it, then compressed) takes 0.1 s at 1080p and 0.4 s at 4K, so a GIF
//! came out at a few frames a second. Here:
//!
//! - each frame holds only the rectangle that changed since the picture before, and inside it
//!   what stayed the same is see-through: it keeps the colours it was shown in, so nothing that
//!   stands still flickers between palettes;
//! - a palette is kept for as long as the new colours fit it, and made again (from a sample of
//!   the changed pixels) only when they do not;
//! - matching pixels to the palette runs on several threads, and the compression of one frame
//!   on its own thread while the next is being matched.
//!
//! A picture that did not change at all writes no frame: the one before is shown that much
//! longer.

use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

/// A picture: one u32 per pixel, 0x00RRGGBB (GDI's B, G, R bytes with the fourth one cleared,
/// so that equal pixels are equal numbers).
pub type Picture = Vec<u32>;

/// How many pictures may be on their way at once: the one before (what changed is found
/// against it), the one being made into a frame, and the one being read from the screen.
const PICTURES: usize = 3;

/// Writes the GIF on its own threads; pictures go in with `push`, in order.
pub struct Recorder<W: Write + Send + 'static> {
    to_maker: Option<SyncSender<(Picture, Duration)>>,
    free: Receiver<Picture>,
    made: usize,
    // Stay here until submitted. A dropped screen read must not lose a pool slot.
    current: Option<Picture>,
    len: usize,
    maker: Option<JoinHandle<Option<W>>>,
}

impl<W: Write + Send + 'static> Recorder<W> {
    /// A GIF of `w` x `h` pixels that plays in a loop, written into `out`.
    pub fn new(out: W, w: u16, h: u16) -> Option<Self> {
        let mut enc = gif::Encoder::new(out, w, h, &[]).ok()?;
        enc.set_repeat(gif::Repeat::Infinite).ok()?;
        let (to_maker, pictures) = sync_channel::<(Picture, Duration)>(1);
        let (give_back, free) = sync_channel::<Picture>(PICTURES);
        let maker = std::thread::Builder::new().name("gif frames".into()).spawn(move || make(enc, w as usize, h as usize, pictures, give_back)).ok()?;
        Some(Recorder { to_maker: Some(to_maker), free, made: 0, current: None, len: w as usize * h as usize, maker: Some(maker) })
    }

    /// A picture to fill. None when every one is still being made into a frame: the machine
    /// is behind, and this moment is better left out than waited for (the frame before then
    /// shows until the next one, so the GIF keeps its time). With `wait`, it waits all the
    /// same (the last picture of a recording is never left out).
    pub fn picture(&mut self, wait: bool) -> Option<&mut [u32]> {
        if self.current.is_none() {
            self.current = self.next_picture(wait);
        }
        self.current.as_deref_mut()
    }

    fn next_picture(&mut self, wait: bool) -> Option<Picture> {
        if let Ok(p) = self.free.try_recv() {
            return Some(p);
        }
        if self.made < PICTURES {
            self.made += 1;
            return Some(vec![0; self.len]);
        }
        if wait {
            return self.free.recv().ok();
        }
        None
    }

    /// Hands over a picture taken at `at` (from the start of the recording, pauses left out).
    /// False when the GIF can no longer be written (a full disk): the recording should end.
    pub fn push(&mut self, at: Duration) -> bool {
        let Some(p) = self.current.take() else { return false };
        self.to_maker.as_ref().is_some_and(|t| t.send((p, at)).is_ok())
    }

    /// Ends the GIF, the last frame shown until `end`, and gives back what it was written into.
    pub fn finish(mut self, end: Duration) -> Option<W> {
        // (the end goes as a picture of no pixels)
        if let Some(t) = self.to_maker.take() {
            let _ = t.send((Vec::new(), end));
        }
        self.maker.take()?.join().ok()?
    }
}

impl<W: Write + Send + 'static> Drop for Recorder<W> {
    fn drop(&mut self) {
        // (dropped without `finish`: the threads end, the file as far as it got)
        self.to_maker.take();
        if let Some(m) = self.maker.take() {
            let _ = m.join();
        }
    }
}

/// Hundredths of a second, the GIF's unit, counted from the start (so that rounding each
/// frame's time never adds up to a drift).
fn cs(d: Duration) -> u64 {
    (d.as_millis() as u64 + 5) / 10
}

/// The frame maker's thread: pictures in, frames out to the writer's thread.
fn make<W: Write + Send + 'static>(enc: gif::Encoder<W>, w: usize, h: usize, pictures: Receiver<(Picture, Duration)>, give_back: SyncSender<Picture>) -> Option<W> {
    let (to_writer, frames) = sync_channel::<gif::Frame<'static>>(1);
    let writer = std::thread::Builder::new().name("gif writer".into()).spawn(move || write(enc, frames)).ok()?;
    let mut maker = Maker::new(w, h);
    // (a frame waits here until the next one comes: only then is it known how long it shows)
    let mut pending: Option<(gif::Frame<'static>, Duration)> = None;
    let mut broken = false;
    while let Ok((p, at)) = pictures.recv() {
        if p.is_empty() {
            if let Some((f, from)) = pending.take() {
                broken |= !send(&to_writer, f, cs(at).saturating_sub(cs(from)));
            }
            break;
        }
        let (frame, done) = maker.frame(p);
        if let Some(old) = done {
            let _ = give_back.try_send(old);
        }
        let Some(frame) = frame else { continue };
        if let Some((f, from)) = pending.take() {
            if !send(&to_writer, f, cs(at).saturating_sub(cs(from))) {
                broken = true;
                break;
            }
        }
        pending = Some((frame, at));
    }
    drop(to_writer);
    let out = writer.join().ok()?;
    if broken {
        return None;
    }
    out
}

/// The least and the most a frame shows, in hundredths of a second: players take less for a
/// tenth of a second, and a GIF has no number for more (655.35 s).
pub(crate) const SHOWS: (u64, u64) = (2, u16::MAX as u64);

/// Hands a frame to the writer, to be shown for `long` hundredths of a second: what one frame
/// cannot say goes into further ones of a single see-through pixel. False when the GIF can no
/// longer be written.
fn send(to_writer: &SyncSender<gif::Frame<'static>>, mut f: gif::Frame<'static>, mut long: u64) -> bool {
    loop {
        // (the rest is never less than a frame may show)
        let now = if long > SHOWS.1 { (long - SHOWS.0).min(SHOWS.1) } else { long.max(SHOWS.0) };
        f.delay = now as u16;
        if to_writer.send(f).is_err() {
            return false;
        }
        long = long.saturating_sub(now);
        if long == 0 {
            return true;
        }
        f = gif::Frame::from_palette_pixels(1, 1, vec![0], vec![0; 6], Some(0));
    }
}

/// The writer's thread: compresses each frame and writes it; the file flushed at the end.
fn write<W: Write>(mut enc: gif::Encoder<W>, frames: Receiver<gif::Frame<'static>>) -> Option<W> {
    while let Ok(f) = frames.recv() {
        // (a frame that cannot be written ends the GIF: the maker sees this thread gone)
        enc.write_frame(&f).ok()?;
    }
    enc.into_inner().ok()
}

/// What a palette is: up to 255 colours (R, G, B), then one see-through slot.
pub struct Palette {
    rgb: Vec<u8>,
    /// How many colours (the see-through slot is the one after them).
    n: usize,
    /// For each colour already looked up: the colour (high 24 bits) and its palette entry (low
    /// 8). Pictures of the screen repeat their colours, so each is matched once.
    near: Vec<AtomicU32>,
    /// For each entry, how far (squared, on average) the pixels it was made from lay from it:
    /// what later pixels given that entry must stay close to for the palette to be kept. (Per
    /// entry, as a photo's pixels lie further from their colours than flat areas' do, and a
    /// palette made for both serves each as it did.)
    base: Vec<f32>,
    /// And the furthest of them: a pixel well beyond it is of a colour the palette lacks.
    reach: Vec<f32>,
    /// How many pixels it was made for.
    from: u64,
    /// The colour cube cut in 16 x 16 x 16 cells, and for each the entries that may be nearest
    /// to a colour in it (`list[start[c]..start[c + 1]]`): a colour is matched against a few
    /// entries, not all of them. (A 4K photo has millions of colours, each matched once.)
    start: Vec<u32>,
    list: Vec<u8>,
}

/// How far beyond its entry's furthest pixel a pixel may lie (squared distance, about 17
/// levels in each of R, G and B) before it counts as badly matched.
const FAR: f32 = 3.0 * 17.0 * 17.0;

/// Entries of the colour lookup (a power of two).
const NEAR_BITS: u32 = 18;
/// An entry no colour was stored in (entry 255 is the see-through slot, never a colour's).
const EMPTY: u32 = 0xff;

impl Palette {
    /// A palette of these colours (R, G, B; up to 255 of them).
    fn new(rgb: Vec<u8>) -> Palette {
        let n = rgb.len() / 3;
        debug_assert!((1..=255).contains(&n));
        let (mut start, mut list) = (Vec::with_capacity(4097), Vec::new());
        for cell in 0..4096u32 {
            start.push(list.len() as u32);
            let lo = [(cell >> 8) * 16, (cell >> 4 & 15) * 16, (cell & 15) * 16];
            // An entry may be nearest to some colour of the cell only if its nearest point of
            // the cell is no further than the furthest point is from the entry that is best
            // at its worst.
            let mut bound = u32::MAX;
            for p in rgb.chunks_exact(3) {
                let mut d = 0;
                for k in 0..3 {
                    let (v, a, b) = (p[k] as u32, lo[k], lo[k] + 15);
                    let m = v.abs_diff(a).max(v.abs_diff(b));
                    d += m * m;
                }
                bound = bound.min(d);
            }
            for (i, p) in rgb.chunks_exact(3).enumerate() {
                let mut d = 0;
                for k in 0..3 {
                    let (v, a, b) = (p[k] as u32, lo[k], lo[k] + 15);
                    let m = if v < a { a - v } else { v.saturating_sub(b) };
                    d += m * m;
                }
                if d <= bound {
                    list.push(i as u8);
                }
            }
        }
        start.push(list.len() as u32);
        Palette { rgb, n, near: (0..1 << NEAR_BITS).map(|_| AtomicU32::new(EMPTY)).collect(), base: vec![0.0; 256], reach: vec![0.0; 256], from: 0, start, list }
    }

    /// The see-through entry.
    fn clear(&self) -> u8 {
        self.n as u8
    }

    /// The nearest colour's entry to `c` (0x00RRGGBB), and how far it lies (squared).
    #[inline]
    fn index(&self, c: u32) -> (u8, u32) {
        let slot = &self.near[(c.wrapping_mul(0x9E37_79B1) >> (32 - NEAR_BITS)) as usize];
        let e = slot.load(Ordering::Relaxed);
        let i = if e >> 8 == c && e & 0xff != EMPTY {
            (e & 0xff) as u8
        } else {
            let i = self.nearest(c);
            slot.store(c << 8 | i as u32, Ordering::Relaxed);
            i
        };
        (i, dist(c, &self.rgb[i as usize * 3..i as usize * 3 + 3]))
    }

    fn nearest(&self, c: u32) -> u8 {
        let cell = ((c >> 20 & 15) << 8 | (c >> 12 & 15) << 4 | (c >> 4 & 15)) as usize;
        let mut best = (u32::MAX, 0);
        for &i in &self.list[self.start[cell] as usize..self.start[cell + 1] as usize] {
            let d = dist(c, &self.rgb[i as usize * 3..i as usize * 3 + 3]);
            if d < best.0 {
                best = (d, i);
                if d == 0 {
                    break;
                }
            }
        }
        best.1
    }

    /// The colours with the see-through slot, as the GIF stores them.
    fn table(&self) -> Vec<u8> {
        let mut t = self.rgb.clone();
        t.extend_from_slice(&[0, 0, 0]);
        t
    }
}

#[inline]
fn dist(c: u32, p: &[u8]) -> u32 {
    let d = |a: u32, b: u8| {
        let d = a as i32 - b as i32;
        (d * d) as u32
    };
    d(c >> 16 & 0xff, p[0]) + d(c >> 8 & 0xff, p[1]) + d(c & 0xff, p[2])
}

/// The frame of a rectangle's pixels matched to `pal`; see-through where they did not change
/// when there was a picture before.
fn frame(pal: &Palette, idx: Vec<u8>, rect: Rect, over: bool) -> gif::Frame<'static> {
    let mut f = gif::Frame::from_palette_pixels(rect.2 as u16, rect.3 as u16, idx, pal.table(), over.then(|| pal.clear()));
    f.left = rect.0 as u16;
    f.top = rect.1 as u16;
    // (each frame lies over the ones before it)
    f.dispose = gif::DisposalMethod::Keep;
    f
}

/// Where a picture changed since the one before: left, top, width, height.
type Rect = (usize, usize, usize, usize);

/// The rectangle in which `a` and `b` (pictures `w` wide) differ; None when they are the same.
pub fn changed(a: &[u32], b: &[u32], w: usize) -> Option<Rect> {
    let h = a.len() / w;
    let row = |y: usize| (&a[y * w..y * w + w], &b[y * w..y * w + w]);
    let top = (0..h).find(|&y| row(y).0 != row(y).1)?;
    let bottom = (top..h).rev().find(|&y| row(y).0 != row(y).1)?;
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let (ra, rb) = row(y);
        if ra == rb {
            continue;
        }
        // (only what lies outside the columns already known needs looking at)
        if let Some(l) = (0..left).find(|&x| ra[x] != rb[x]) {
            left = l;
        }
        if let Some(r) = (right..w).rev().find(|&x| ra[x] != rb[x]) {
            right = r;
        }
    }
    let right = right.max(left);
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// Pictures in, frames out: the picture before, and the palette in use.
pub struct Maker {
    w: usize,
    h: usize,
    before: Option<Picture>,
    palette: Option<Palette>,
    threads: usize,
    /// How many palettes were made, and how many frames kept the one before (for the tests and
    /// the measuring).
    pub palettes: u32,
    pub kept: u32,
}

/// About how many pixels a new palette is learnt from.
const SAMPLE: usize = 96 * 1024;

impl Maker {
    pub fn new(w: usize, h: usize) -> Maker {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
        Maker { w, h, before: None, palette: None, threads, palettes: 0, kept: 0 }
    }

    /// The frame for picture `p` (None when nothing changed), and the picture that is no longer
    /// needed (to be filled again).
    pub fn frame(&mut self, p: Picture) -> (Option<gif::Frame<'static>>, Option<Picture>) {
        assert_eq!(p.len(), self.w * self.h);
        let rect = match &self.before {
            // (the first frame is the whole picture, nothing see-through: a GIF cut there starts
            // whole, see trim::gif_cut)
            None => (0, 0, self.w, self.h),
            Some(b) => match changed(b, &p, self.w) {
                Some(r) => r,
                None => return (None, Some(p)),
            },
        };
        let before = self.before.take();
        let frame = self.encode(&p, before.as_deref(), rect);
        self.before = Some(p);
        (Some(frame), before)
    }

    fn encode(&mut self, p: &[u32], before: Option<&[u32]>, rect: Rect) -> gif::Frame<'static> {
        let n = rect.2 * rect.3;
        // Kept when the changed pixels fit it about as well as those it was made from did:
        // first a quick look at a few of them, then all of them as they are matched.
        if let Some(pal) = &self.palette {
            if self.fit_sample(pal, p, before, rect).fits() {
                let (idx, fit) = self.map(pal, p, before, rect);
                if fit.fits() {
                    self.kept += 1;
                    return frame(pal, idx, rect, before.is_some());
                }
            }
        }
        let mut pal = self.learn(p, before, rect, SAMPLE);
        let (mut idx, mut fit) = self.map(&pal, p, before, rect);
        // (a sample with few colours that missed some: learnt again from a larger one)
        if fit.bad > 0 && pal.n < 255 && n > SAMPLE {
            pal = self.learn(p, before, rect, SAMPLE * 8);
            (idx, fit) = self.map(&pal, p, before, rect);
        }
        for _ in 0..2 {
            // Each colour moved to the middle of the pixels it was given (a step of k-means):
            // NeuQuant learns from a sample, this from every pixel.
            if fit.sum == 0.0 {
                break;
            }
            let mut rgb = pal.rgb.clone();
            for (c, (s, &(_, k, _))) in rgb.chunks_exact_mut(3).zip(fit.sums.iter().zip(&fit.entries)) {
                if k > 0 {
                    for j in 0..3 {
                        c[j] = ((s[j] + k / 2) / k) as u8;
                    }
                }
            }
            pal = Palette::new(rgb);
            (idx, fit) = self.map(&pal, p, before, rect);
        }
        pal.base = fit.entries.iter().map(|&(sum, k, _)| if k == 0 { 0.0 } else { (sum / k as f64) as f32 }).collect();
        pal.reach = fit.entries.iter().map(|e| e.2).collect();
        pal.from = fit.count;
        self.palettes += 1;
        let f = frame(&pal, idx, rect, before.is_some());
        // A palette made for a few pixels (a pointer, a small new colour) serves their frame
        // only: kept, it would fit nothing larger, and the one made for much of the picture
        // still serves what comes next.
        if self.palette.as_ref().is_none_or(|old| pal.from * 4 >= old.from) {
            self.palette = Some(pal);
        }
        f
    }

    /// A new palette from the changed pixels of the rectangle: up to about `most` of them,
    /// spread over it.
    fn learn(&self, p: &[u32], before: Option<&[u32]>, rect: Rect, most: usize) -> Palette {
        let (l, t, rw, rh) = rect;
        let n = rw * rh;
        // (a step that does not divide the width, so the sample does not fall in columns)
        let mut step = (n / most.max(1)).max(1);
        while step > 1 && rw % step == 0 {
            step += 1;
        }
        let mut rgba = Vec::with_capacity((n / step + 1) * 4);
        let mut i = 0;
        while i < n {
            let at = (t + i / rw) * self.w + l + i % rw;
            let c = p[at];
            if before.is_none_or(|b| b[at] != c) {
                rgba.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
            }
            i += step;
        }
        // (whole rows of 256 for the frame it is learnt through, at most 65 535 of them; at
        // least one pixel)
        rgba.truncate(256 * 4 * 65_535);
        if rgba.is_empty() {
            rgba.extend_from_slice(&[0, 0, 0, 255]);
        }
        while rgba.len() % 1024 != 0 {
            let fill: [u8; 4] = rgba[rgba.len() - 4..].try_into().unwrap();
            rgba.extend_from_slice(&fill);
        }
        let rows = rgba.len() / 1024;
        // NeuQuant through the gif crate: an exact palette when there are 256 colours or fewer.
        // (learning from some 50 000 of them, speed 2 on the usual sample, then two steps of
        // k-means over every pixel, see `encode`: closer colours than speed 20 on the whole
        // picture, in half the time)
        let speed = (rgba.len() / 4 / (SAMPLE / 2)).clamp(2, 30) as i32;
        let f = gif::Frame::from_rgba_speed(256, rows as u16, &mut rgba, speed);
        let mut rgb = f.palette.unwrap_or_default();
        if rgb.len() > 255 * 3 {
            // One entry gives way to the see-through slot: the one closest to another.
            let cols: Vec<&[u8]> = rgb.chunks_exact(3).collect();
            let mut worst = (u32::MAX, 0);
            for (i, a) in cols.iter().enumerate() {
                for b in cols.iter().skip(i + 1) {
                    let d = dist((a[0] as u32) << 16 | (a[1] as u32) << 8 | a[2] as u32, b);
                    if d < worst.0 {
                        worst = (d, i);
                    }
                }
            }
            rgb.drain(worst.1 * 3..worst.1 * 3 + 3);
            rgb.truncate(255 * 3);
        }
        Palette::new(rgb)
    }

    /// How well a few of the changed pixels fit the palette.
    fn fit_sample(&self, pal: &Palette, p: &[u32], before: Option<&[u32]>, rect: Rect) -> Fit {
        let (l, t, rw, rh) = rect;
        let n = rw * rh;
        let mut step = (n / 4096).max(1);
        while step > 1 && rw % step == 0 {
            step += 1;
        }
        let mut fit = Fit::default();
        let mut i = 0;
        while i < n {
            let at = (t + i / rw) * self.w + l + i % rw;
            if before.is_none_or(|b| b[at] != p[at]) {
                let (e, d) = pal.index(p[at]);
                fit.add(pal, p[at], e, d);
            }
            i += step;
        }
        fit
    }

    /// Every pixel of the rectangle matched to the palette (see-through where it did not
    /// change), on several threads; and how well they fit.
    fn map(&self, pal: &Palette, p: &[u32], before: Option<&[u32]>, rect: Rect) -> (Vec<u8>, Fit) {
        let (l, t, rw, rh) = rect;
        let mut idx = vec![0u8; rw * rh];
        // (a small rectangle is quicker on this thread than handed out)
        let threads = if rw * rh < 64 * 1024 { 1 } else { self.threads };
        let rows = rh.div_ceil(threads);
        let w = self.w;
        let clear = pal.clear();
        let part = |y0: usize, out: &mut [u8]| -> Fit {
            let mut fit = Fit::default();
            // (screens are runs of one colour: a pixel like the one before costs little)
            let mut last = (u32::MAX, 0u8, 0u32);
            for (r, o) in out.chunks_exact_mut(rw).enumerate() {
                let y = t + y0 + r;
                let src = &p[y * w + l..y * w + l + rw];
                let old = before.map(|b| &b[y * w + l..y * w + l + rw]);
                for (x, (o, &c)) in o.iter_mut().zip(src).enumerate() {
                    if old.is_some_and(|b| b[x] == c) {
                        *o = clear;
                        continue;
                    }
                    if c != last.0 {
                        let (e, d) = pal.index(c);
                        last = (c, e, d);
                    }
                    *o = last.1;
                    fit.add(pal, c, last.1, last.2);
                }
            }
            fit
        };
        let parts: Vec<Fit> = if threads == 1 {
            vec![part(0, &mut idx)]
        } else {
            std::thread::scope(|sc| {
                let jobs: Vec<_> = idx.chunks_mut(rows * rw).enumerate().map(|(k, out)| sc.spawn(move || part(k * rows, out))).collect();
                jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
            })
        };
        let mut fit = Fit::default();
        for f in parts {
            fit.join(f);
        }
        (idx, fit)
    }
}

/// How well pixels fit a palette: their distances to their colours against those of the pixels
/// the palette was made from, per entry.
struct Fit {
    count: u64,
    /// Their squared distances, and what their entries' own pixels had.
    sum: f64,
    base: f64,
    /// Pixels much further from their colour than their entry's own were.
    bad: u64,
    /// Per entry: the distances' sum, how many pixels, and the largest distance (what a new
    /// palette's `base` and `reach` are).
    entries: Vec<(f64, u64, f32)>,
    /// Per entry: the sums of its pixels' R, G and B (where its colour is best put).
    sums: Vec<[u64; 3]>,
}

impl Default for Fit {
    fn default() -> Fit {
        Fit { count: 0, sum: 0.0, base: 0.0, bad: 0, entries: vec![(0.0, 0, 0.0); 256], sums: vec![[0; 3]; 256] }
    }
}

impl Fit {
    #[inline]
    fn add(&mut self, pal: &Palette, c: u32, e: u8, d: u32) {
        let (d, b) = (d as f32, pal.base[e as usize]);
        self.count += 1;
        self.sum += d as f64;
        self.base += b as f64;
        self.bad += (d > pal.reach[e as usize] + FAR) as u64;
        let s = &mut self.entries[e as usize];
        s.0 += d as f64;
        s.1 += 1;
        s.2 = s.2.max(d);
        let m = &mut self.sums[e as usize];
        m[0] += (c >> 16 & 0xff) as u64;
        m[1] += (c >> 8 & 0xff) as u64;
        m[2] += (c & 0xff) as u64;
    }

    fn join(&mut self, o: Fit) {
        self.count += o.count;
        self.sum += o.sum;
        self.base += o.base;
        self.bad += o.bad;
        for (a, b) in self.entries.iter_mut().zip(o.entries) {
            a.0 += b.0;
            a.1 += b.1;
            a.2 = a.2.max(b.2);
        }
        for (a, b) in self.sums.iter_mut().zip(o.sums) {
            for j in 0..3 {
                a[j] += b[j];
            }
        }
    }

    /// Whether the palette serves these pixels about as well as those it was made from: a
    /// little further from their colours on the whole (by up to a third, and a few levels;
    /// more for a few pixels, whose average says less), and next to none of them a colour it
    /// lacks.
    fn fits(&self) -> bool {
        let n = self.count.max(1) as f64;
        (self.sum + 12.0 * n) <= (self.base + 12.0 * n) * (1.33 + 2.0 / n.sqrt()) && self.bad as f64 <= n * 0.0005
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of `w` x `h`: a soft gradient with a few lines of dark "text".
    pub fn desktop(w: usize, h: usize) -> Picture {
        let mut p = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                // (some 60 colours: a palette holds them all)
                p[y * w + x] = if (y / 9) % 3 == 1 && (x * 7 + y * 13) % 5 < 2 { 0x19_19_20 } else { ((200 + y * 8 / h * 5) as u32) << 16 | ((210 + x * 7 / w * 4) as u32) << 8 | 245 };
            }
        }
        p
    }

    /// The pictures a GIF shows, frame by frame, each laid over the ones before.
    fn shown(gif: &[u8]) -> Vec<Vec<[u8; 3]>> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        let mut d = o.read_info(gif).unwrap();
        let (w, h) = (d.width() as usize, d.height() as usize);
        let mut canvas = vec![[0u8; 3]; w * h];
        let mut out = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            for y in 0..f.height as usize {
                for x in 0..f.width as usize {
                    let s = &f.buffer[(y * f.width as usize + x) * 4..][..4];
                    if s[3] != 0 {
                        canvas[(f.top as usize + y) * w + f.left as usize + x] = [s[0], s[1], s[2]];
                    }
                }
            }
            out.push(canvas.clone());
        }
        out
    }

    fn rgb(c: u32) -> [u8; 3] {
        [(c >> 16) as u8, (c >> 8) as u8, c as u8]
    }

    #[test]
    fn the_changed_rectangle_is_found_and_nothing_when_nothing_changed() {
        let a = desktop(64, 48);
        let mut b = a.clone();
        assert_eq!(changed(&a, &b, 64), None);
        b[10 * 64 + 5] ^= 1;
        b[20 * 64 + 40] ^= 1;
        b[12 * 64 + 63] ^= 1;
        assert_eq!(changed(&a, &b, 64), Some((5, 10, 59, 11)));
        let mut c = a.clone();
        c[47 * 64] ^= 1;
        assert_eq!(changed(&a, &c, 64), Some((0, 47, 1, 1)));
    }

    /// A failed screen read on Windows or an unavailable pixel buffer on a Mac
    /// leaves the picture unused. The next read still needs somewhere to go.
    #[test]
    fn missed_reads_cannot_exhaust_the_gif_pictures() {
        let mut rec = Recorder::new(Vec::new(), 16, 16).unwrap();
        for attempt in 0..=PICTURES {
            assert!(rec.picture(false).is_some(), "no room after {attempt} missed reads");
        }
    }

    /// A picture that stands for longer than one frame can say (655.35 s) stands that long all
    /// the same, in the middle of a GIF and at its end; nothing changes on the way.
    #[test]
    fn a_picture_that_stands_for_long_stands_all_of_it() {
        let (w, h) = (32usize, 24usize);
        let d = std::env::temp_dir().join(format!("skyshot-gif-long-{}.gif", std::process::id()));
        for (second, end) in [(700_000, 2_100_000), (655_360, 1_310_730), (655_350, 1_000_000)] {
            let mut rec = Recorder::new(std::fs::File::create(&d).unwrap(), w as u16, h as u16).unwrap();
            for (c, at) in [(0x20_40_80u32, 0), (0xc0_30_10, second)] {
                let p = rec.picture(true).unwrap();
                p.fill(c);
                assert!(rec.push(Duration::from_millis(at)));
            }
            rec.finish(Duration::from_millis(end)).unwrap();
            let clip = crate::trim::gif_clip(&d).unwrap();
            assert_eq!(clip.len_ms, end);
            assert!(clip.keys.contains(&second), "the second at {second}: {:?}", clip.keys);
            let shown = shown(&std::fs::read(&d).unwrap());
            for (at, s) in clip.keys.iter().zip(&shown) {
                assert!(s.iter().all(|c| *c == rgb(if *at < second { 0x20_40_80 } else { 0xc0_30_10 })), "at {at} ms");
            }
        }
        let _ = std::fs::remove_file(&d);
    }

    /// Pictures with few colours (as most of a screen is) are written exactly, each frame only
    /// its changed rectangle, and decoding the GIF gives back every picture as it was; a
    /// picture that did not change writes no frame, and the one before shows that much longer.
    #[test]
    fn decoding_gives_back_the_same_pictures() {
        let (w, h) = (160usize, 120usize);
        let mut pics = Vec::new();
        let mut p = desktop(w, h);
        pics.push(p.clone());
        for k in 0..6usize {
            // (a box moving, and once nothing moving at all)
            if k != 3 {
                for y in 30 + k * 5..60 + k * 5 {
                    for x in 20 + k * 9..70 + k * 9 {
                        p[y * w + x] = [0xd0_30_30, 0x30_30_d0, 0x20_a0_20][k % 3];
                    }
                }
            }
            pics.push(p.clone());
        }
        let mut rec = Recorder::new(Vec::new(), w as u16, h as u16).unwrap();
        for (i, p) in pics.iter().enumerate() {
            let q = rec.picture(true).unwrap();
            q.copy_from_slice(p);
            assert!(rec.push(Duration::from_millis(i as u64 * 80)));
        }
        let gif = rec.finish(Duration::from_millis(pics.len() as u64 * 80)).unwrap();

        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::Indexed);
        let mut d = o.read_info(&gif[..]).unwrap();
        let mut frames = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            frames.push((f.left, f.top, f.width, f.height, f.delay, f.transparent));
        }
        // (picture 4 was the same as 3: no frame of its own, 3's shows twice as long)
        assert_eq!(frames.len(), 6, "{frames:?}");
        assert_eq!(frames[0], (0, 0, w as u16, h as u16, 8, None));
        assert!(frames[1..].iter().all(|f| f.2 < w as u16 && f.3 < h as u16 && f.5.is_some()), "{frames:?}");
        assert_eq!(frames.iter().map(|f| f.4).collect::<Vec<_>>(), [8, 8, 8, 16, 8, 8]);

        let got = shown(&gif);
        let want: Vec<_> = pics.iter().enumerate().filter(|&(i, _)| i != 4).map(|(_, p)| p.iter().map(|&c| rgb(c)).collect::<Vec<_>>()).collect();
        assert_eq!(got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
            assert!(g == w, "frame {i} differs");
        }
    }

    /// A palette is kept while the new colours fit it, and made again when colours come that
    /// it does not have; what stood still keeps the colours it was shown in.
    #[test]
    fn the_palette_is_kept_while_the_colours_fit() {
        let (w, h) = (320usize, 240usize);
        let mut m = Maker::new(w, h);
        let mut p = desktop(w, h);
        // (a photo-like corner: more colours than a palette holds)
        for y in 120..240 {
            for x in 160..320 {
                let grain = ((x * 7919 + y * 104_729) % 13) as u32;
                p[y * w + x] = ((x - 160) as u32 + grain) << 16 | ((y - 120) as u32 * 2 + grain) << 8 | ((x + y) as u32 / 3 + grain);
            }
        }
        let first = p.clone();
        let (f, _) = m.frame(p.clone());
        assert!(f.is_some());
        assert_eq!((m.palettes, m.kept), (1, 0));
        // A window of the same colours moving: the palette stays.
        for k in 0..5 {
            for y in 10..60 {
                for x in 10 + k * 4..80 + k * 4 {
                    p[y * w + x] = first[(y + 140) * w + x + 170];
                }
            }
            let (f, _) = m.frame(p.clone());
            assert!(f.is_some());
        }
        assert_eq!((m.palettes, m.kept), (1, 5));
        // A bright green it has nowhere near: a new palette, and the green written as green.
        for y in 70..110 {
            for x in 10..60 {
                p[y * w + x] = 0x00_ff_00;
            }
        }
        let (f, _) = m.frame(p.clone());
        let f = f.unwrap();
        assert_eq!(m.palettes, 2);
        let pal = f.palette.as_ref().unwrap();
        let i = f.buffer[(70 - f.top as usize) * f.width as usize + 10 - f.left as usize] as usize;
        assert_eq!(&pal[i * 3..i * 3 + 3], &[0, 255, 0]);
        // (and only the green rectangle was written: the rest stands as it was shown)
        assert_eq!((f.left, f.top, f.width, f.height), (10, 70, 50, 40));
    }
}
