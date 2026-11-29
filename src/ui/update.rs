//! The window that offers a newer version, as a picture: the offer, downloading, failed. The
//! same on every system, in the look of the installer's window; the window that shows it and
//! the work behind it are each system's own (src/mac/update.rs).
// (Windows does not look for updates yet)
#![cfg_attr(windows, allow(dead_code))]

use crate::draw::*;
use crate::glass;
use crate::text::{self, Font};
use tiny_skia::{FillRule, PathBuilder, Pixmap, PixmapMut, Transform};

// Design units (multiplied by the display scaling): the same size as the installer's window.
pub const W: f32 = 420.0;
pub const H: f32 = 308.0;
/// Room around the window for its shadow.
pub const M: f32 = 24.0;
const P: f32 = 20.0;
const CARD_Y: f32 = 100.0;
const CARD_H: f32 = 136.0;
const FOOT_H: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    /// A newer version is there: Update or Later.
    Offer,
    /// It is being downloaded and put in place.
    Working,
    Failed,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    /// The coloured button: Update, Try again.
    Primary,
    /// Later or Close.
    Secondary,
}

/// What the window shows at this moment.
#[derive(Clone, Copy)]
pub struct View {
    pub page: Page,
    pub hover: Option<Item>,
    /// Where the moving part of the progress bar is, 0..1.
    pub phase: f32,
}

/// Every clickable part as (item, [x, y, w, h]) in design units.
pub fn items(v: &View) -> Vec<(Item, [f32; 4])> {
    let fy = H - FOOT_H + 12.0;
    match v.page {
        Page::Working => vec![],
        _ => vec![(Item::Primary, [W - P - 92.0, fy, 92.0, 32.0]), (Item::Secondary, [W - P - 92.0 - 8.0 - 76.0, fy, 76.0, 32.0])],
    }
}

/// Draws the window into a premultiplied BGRA buffer of lw x lh pixels (the window and the
/// room for its shadow). `bd` is the blurred screen behind it; `version` is the one on offer.
pub fn draw(buf: &mut [u8], lw: i32, lh: i32, s: f32, v: &View, bd: Option<&Pixmap>, version: &str) {
    buf.fill(0);
    let have = concat!("Version ", env!("CARGO_PKG_VERSION"));
    let found = format!("Skyshot {version} is available");
    let yours = concat!("You have ", env!("CARGO_PKG_VERSION"));
    let loading = format!("Downloading Skyshot {version}…");
    // Text is laid on afterwards: (text, x, y, font, colour), in design units.
    let mut labels: Vec<(&str, f32, f32, Font, u32)> = Vec::new();
    let th = |f: Font| text::measure("Ag", f, s).1 as f32 / s;
    let tw = |t: &str, f: Font| text::measure(t, f, s).0 as f32 / s;
    {
        let Some(mut pm) = PixmapMut::from_bytes(buf, lw as u32, lh as u32) else { return };
        let o = M * s;
        let u = |x: f32| o + x * s;
        let bottom = u(H).round();
        glass::panel(&mut pm, bd, o, o, W * s, bottom - o, 14.0 * s, s, 132);

        // The footer: a darker strip that follows the window's bottom corners.
        let y_foot = H - FOOT_H;
        {
            let (x0, y0, x1, y1, r) = (u(0.0) + 1.0, u(y_foot).round(), u(W) - 1.0, bottom - 1.0, 13.0 * s);
            let k = r * 0.5523;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, y0);
            pb.line_to(x1, y0);
            pb.line_to(x1, y1 - r);
            pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
            pb.line_to(x0 + r, y1);
            pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(0x000000, la(34)), FillRule::Winding, Transform::identity(), None);
            }
            fill_rect(&mut pm, u(0.0) + 1.0, u(y_foot).round(), W * s - 2.0, 1.0, layer(), la(20));
        }

        // Header: the feather, what this window does, the version in use.
        draw_logo(&mut pm, u(P + 4.0), u(P + 6.0), 52.0 * s);
        labels.push(("Screenshots and screen recording", P + 70.0, P + 40.0, Font::Small, muted()));
        labels.push((have, W - P - 4.0 - tw(have, Font::Small), P + 40.0, Font::Small, faint()));

        // The card in the middle.
        let top = u(CARD_Y).round();
        let height = u(CARD_Y + CARD_H).round() - top;
        fill_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, layer(), la(13));
        stroke_rrect(&mut pm, u(P).round(), top, ((W - 2.0 * P) * s).round(), height, 10.0 * s, 1.0, layer(), la(20));
        let mid = W / 2.0;
        match v.page {
            Page::Offer => {
                // What is on offer, and what taking it does.
                draw_icon(&mut pm, Icon::Install, u(P + 26.0), u(CARD_Y + 34.0), 18.0 * s, ACCENT);
                labels.push((found.as_str(), P + 52.0, CARD_Y + 17.0, Font::Strong, ink()));
                labels.push((yours, P + 52.0, CARD_Y + 36.0, Font::Small, muted()));
                fill_rect(&mut pm, u(P + 12.0), u(CARD_Y + 68.0).round(), (W - 2.0 * P - 24.0) * s, 1.0, layer(), la(16));
                draw_icon(&mut pm, Icon::Info, u(P + 26.0), u(CARD_Y + 102.0), 18.0 * s, muted());
                labels.push(("Downloaded from GitHub, then Skyshot restarts", P + 52.0, CARD_Y + 85.0, Font::Body, soft()));
                labels.push(("Your settings and files stay as they are", P + 52.0, CARD_Y + 104.0, Font::Small, muted()));
            }
            Page::Working => {
                labels.push((loading.as_str(), mid - tw(&loading, Font::Strong) / 2.0, CARD_Y + 34.0, Font::Strong, ink()));
                let t = "Skyshot restarts when it is ready";
                labels.push((t, mid - tw(t, Font::Small) / 2.0, CARD_Y + 58.0, Font::Small, muted()));
                // A bar with a part that travels: how long the download takes is not known.
                let (bx, bw, by) = (P + 48.0, W - 2.0 * P - 96.0, CARD_Y + 94.0);
                fill_rrect(&mut pm, u(bx), u(by), bw * s, 4.0 * s, 2.0 * s, layer(), la(30));
                let part = bw * 0.3;
                let at = bx + (bw - part) * (0.5 - 0.5 * (v.phase * std::f32::consts::TAU).cos());
                fill_rrect(&mut pm, u(at), u(by), part * s, 4.0 * s, 2.0 * s, ACCENT, 255);
            }
            Page::Failed => {
                fill_circle(&mut pm, u(mid), u(CARD_Y + 38.0), 19.0 * s, RED, 255);
                draw_icon(&mut pm, Icon::Close, u(mid), u(CARD_Y + 38.0), 18.0 * s, 0xffffff);
                let t = "Skyshot could not be updated";
                labels.push((t, mid - tw(t, Font::Strong) / 2.0, CARD_Y + 68.0, Font::Strong, ink()));
                let t = "The download failed, or was not Skyshot's own";
                labels.push((t, mid - tw(t, Font::Small) / 2.0, CARD_Y + 94.0, Font::Small, muted()));
            }
        }

        // The footer: what "Later" means, and the buttons.
        if v.page == Page::Offer {
            draw_icon(&mut pm, Icon::Info, u(P + 12.0), u(y_foot + FOOT_H / 2.0), 15.0 * s, faint());
            labels.push(("Later skips this version", P + 26.0, y_foot + (FOOT_H - th(Font::Small)) / 2.0, Font::Small, faint()));
        }
        for (item, [x, y, w, h]) in items(v) {
            let hot = v.hover == Some(item);
            match item {
                Item::Primary => {
                    let t = if v.page == Page::Failed { "Try again" } else { "Update" };
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, ACCENT, 255);
                    if hot {
                        fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 0xffffff, 36);
                    }
                    labels.push((t, x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, 0xffffff));
                }
                Item::Secondary => {
                    let t = if v.page == Page::Failed { "Close" } else { "Later" };
                    fill_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, layer(), la(if hot { 36 } else { 18 }));
                    stroke_rrect(&mut pm, u(x), u(y), w * s, h * s, 7.0 * s, 1.0, layer(), la(20));
                    labels.push((t, x + (w - tw(t, Font::Small)) / 2.0, y + (h - th(Font::Small)) / 2.0, Font::Small, ink()));
                }
            }
        }
    }
    let o = M * s;
    for (t, x, y, font, rgb) in labels {
        text::draw(buf, lw, lh, (o + x * s).round() as i32, (o + y * s).round() as i32, t, font, rgb, 255, s);
    }
    // (the title is larger than any of the interface's fonts)
    text::draw_px(buf, lw, lh, (o + (P + 70.0) * s).round() as i32, (o + (P + 8.0) * s).round() as i32, "Update Skyshot", 22.0 * s, ink());
}
