//! Finding the five eyedropper cursors on the palette during Pick Color.
//!
//! Each cursor is an eyedropper whose tip is a small black crosshair: a 5x5
//! ring with a hollow 3x3 centre and four 4-pixel arms. The sampled pixel is
//! the centre of the ring. A 22x22 magnifier box is drawn up and to the right.

use crate::color::Rgb;
use crate::detect::{PaletteRect, PALETTE_SIZE};
use crate::frame::Frame;

/// Crosshair pixels must be at least this dark (sum of channels).
const INK_MAX_SUM: u16 = 150;
/// Fraction of the crosshair template that must match.
const MIN_SCORE: f32 = 0.92;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// Crosshair centre relative to the palette's inner top-left corner.
    /// May lie slightly outside 0..254 when the eyedropper is at an edge.
    pub x: i32,
    pub y: i32,
}

#[inline]
fn ink(c: Rgb) -> bool {
    c.r as u16 + c.g as u16 + c.b as u16 <= INK_MAX_SUM
}

/// (dx, dy, should_be_ink)
fn template() -> &'static [(i32, i32, bool)] {
    use std::sync::OnceLock;
    static T: OnceLock<Vec<(i32, i32, bool)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Vec::new();
        for dy in -2..=2i32 {
            for dx in -2..=2i32 {
                let ring = dx.abs() == 2 || dy.abs() == 2;
                t.push((dx, dy, ring));
            }
        }
        for d in 3..=6 {
            for (ax, ay) in [(0, -d), (0, d), (-d, 0), (d, 0)] {
                t.push((ax, ay, true));
            }
        }
        // Arms are one pixel thin.
        for d in [4, 5] {
            for (ax, ay) in [(-1, -d), (1, -d), (-d, -1), (-d, 1), (d, -1), (d, 1)] {
                t.push((ax, ay, false));
            }
        }
        t
    })
}

fn score(frame: &Frame, cx: i64, cy: i64) -> f32 {
    let t = template();
    let mut hit = 0;
    for &(dx, dy, want) in t {
        match frame.get_i(cx + dx as i64, cy + dy as i64) {
            Some(c) if ink(c) == want => hit += 1,
            _ => {}
        }
    }
    hit as f32 / t.len() as f32
}

/// Finds crosshair centres on and just around the palette.
pub fn find_cursors(frame: &Frame, palette: PaletteRect) -> Vec<Cursor> {
    let margin = 8i64;
    let (px, py) = (palette.x as i64, palette.y as i64);
    let mut hits: Vec<(i64, i64, f32)> = Vec::new();
    for y in py - margin..py + PALETTE_SIZE as i64 + margin {
        for x in px - margin..px + PALETTE_SIZE as i64 + margin {
            // Cheap prefilter: the ring's left and right columns at the centre row.
            let (Some(l), Some(r)) = (frame.get_i(x - 2, y), frame.get_i(x + 2, y)) else {
                continue;
            };
            if !ink(l) || !ink(r) {
                continue;
            }
            let s = score(frame, x, y);
            if s >= MIN_SCORE {
                hits.push((x, y, s));
            }
        }
    }
    // Keep local maxima only.
    hits.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
    let mut kept: Vec<(i64, i64)> = Vec::new();
    for (x, y, _) in hits {
        if kept
            .iter()
            .all(|&(kx, ky)| (kx - x).abs() > 4 || (ky - y).abs() > 4)
        {
            kept.push((x, y));
        }
    }
    kept.sort_by_key(|&(x, y)| (y, x));
    kept.into_iter()
        .map(|(x, y)| Cursor {
            x: (x - px) as i32,
            y: (y - py) as i32,
        })
        .collect()
}
