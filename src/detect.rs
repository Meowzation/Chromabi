//! Locating the Dyeing Form and its parts in a frame.
//!
//! Everything is anchored on the palette: a 254x254 image inside a 1px black
//! border (256x256 outer). Other parts of the form sit at fixed offsets from
//! the palette's inner top-left corner (measured at 100% game UI scale).

use crate::color::Rgb;
use crate::frame::Frame;

pub const PALETTE_SIZE: u32 = 254;
const BORDER_OUTER: u32 = PALETTE_SIZE + 2;
/// Border pixels are near-black; HDR capture lifts black slightly.
const BORDER_MAX: u8 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteRect {
    /// Inner top-left corner (first palette pixel), in frame coordinates.
    pub x: u32,
    pub y: u32,
}

impl PaletteRect {
    pub fn contains(&self, x: i64, y: i64) -> bool {
        x >= self.x as i64
            && y >= self.y as i64
            && x < (self.x + PALETTE_SIZE) as i64
            && y < (self.y + PALETTE_SIZE) as i64
    }
}

#[inline]
fn dark(c: Rgb) -> bool {
    c.r <= BORDER_MAX && c.g <= BORDER_MAX && c.b <= BORDER_MAX
}

/// Minimum fraction of border pixels that must be dark. Eyedropper cursors
/// and their magnifier boxes can sit on top of the border during Pick Color.
const BORDER_MIN_FRACTION: f32 = 0.80;
/// An edge run at least this long is a candidate border edge.
const MIN_EDGE_RUN: u32 = 64;
/// Gaps bridged inside an edge run (dark palette pixels, cursor arms).
const MAX_EDGE_GAP: u32 = 12;
/// Run ends can be off by a few pixels; try positions this close.
const EDGE_SLOP: u32 = 3;

/// Finds every palette border in the frame (normally zero or one).
///
/// The form around the palette can be any UI color, dark or see-through, so
/// only the palette side of the border is trusted: a top (or bottom) border
/// edge is a dark pixel with a non-dark palette pixel just below (above) it.
/// On a dark UI the border merges with the background, but these edge pixels
/// still line up along the palette's width.
pub fn find_palettes(frame: &Frame) -> Vec<PaletteRect> {
    let mut scored: Vec<(PaletteRect, f32)> = Vec::new();
    if frame.width < BORDER_OUTER || frame.height < BORDER_OUTER {
        return Vec::new();
    }
    let last = BORDER_OUTER - 1;
    for y in 1..frame.height - 1 {
        // (inside row offset, candidate top-left y if this row is that edge)
        for (inside, y0) in [(y + 1, Some(y)), (y - 1, y.checked_sub(last))] {
            let Some(y0) = y0 else { continue };
            let edge = |x: u32| dark(frame.get(x, y)) && !dark(frame.get(x, inside));
            let mut x = 0;
            while x < frame.width {
                if !edge(x) {
                    x += 1;
                    continue;
                }
                // A run of edge pixels, bridging short gaps where the palette
                // itself is dark or a cursor sits on the border.
                let s = x;
                let mut e = x;
                let mut gap = 0;
                while x < frame.width {
                    if edge(x) {
                        e = x;
                        gap = 0;
                    } else {
                        gap += 1;
                        if gap > MAX_EDGE_GAP {
                            break;
                        }
                    }
                    x += 1;
                }
                if e - s + 1 < MIN_EDGE_RUN {
                    continue;
                }
                // The run covers palette columns; either end may be cut short.
                for base in [s.checked_sub(1), e.checked_sub(PALETTE_SIZE)]
                    .into_iter()
                    .flatten()
                {
                    for x0 in base.saturating_sub(EDGE_SLOP)..=base + EDGE_SLOP {
                        let Some(score) = border_score(frame, x0, y0) else {
                            continue;
                        };
                        let rect = PaletteRect {
                            x: x0 + 1,
                            y: y0 + 1,
                        };
                        match scored
                            .iter_mut()
                            .find(|(r, _)| r.x.abs_diff(rect.x) <= 3 && r.y.abs_diff(rect.y) <= 3)
                        {
                            Some(slot) if slot.1 >= score => {}
                            Some(slot) => *slot = (rect, score),
                            None => scored.push((rect, score)),
                        }
                    }
                }
            }
        }
    }
    scored.into_iter().map(|(r, _)| r).collect()
}

/// The palette, if exactly one is visible.
pub fn find_palette(frame: &Frame) -> Option<PaletteRect> {
    let all = find_palettes(frame);
    (all.len() == 1).then(|| all[0])
}

/// Score for an outer border at (x0, y0), if it passes; `None` otherwise.
/// The 1px ring must be mostly dark and the palette's outermost pixels just
/// inside it mostly not dark. The outside isn't checked: it's the UI, which
/// can be any color.
fn border_score(frame: &Frame, x0: u32, y0: u32) -> Option<f32> {
    let last = BORDER_OUTER - 1;
    if x0 + last >= frame.width || y0 + last >= frame.height {
        return None;
    }
    let ring = |i: u32| {
        [
            (x0 + i, y0),
            (x0 + i, y0 + last),
            (x0, y0 + i),
            (x0 + last, y0 + i),
        ]
    };
    let inner = |i: u32| {
        [
            (x0 + i, y0 + 1),
            (x0 + i, y0 + last - 1),
            (x0 + 1, y0 + i),
            (x0 + last - 1, y0 + i),
        ]
    };
    let dark_count: u32 = (0..BORDER_OUTER)
        .flat_map(ring)
        .map(|(x, y)| dark(frame.get(x, y)) as u32)
        .sum();
    let score = dark_count as f32 / (4 * BORDER_OUTER) as f32;
    if score < BORDER_MIN_FRACTION {
        return None;
    }
    let (mut lit, mut total) = (0u32, 0u32);
    for i in 2..last - 1 {
        for (x, y) in inner(i) {
            total += 1;
            lit += !dark(frame.get(x, y)) as u32;
        }
    }
    // Inside must be mostly palette (rules out solid black areas and thick
    // dark frames). Each edge must also be lit on its own, so a dark ring
    // offset by a pixel inside a dark area doesn't pass.
    if lit * 10 < total * 7 {
        return None;
    }
    let side_ok = |f: &dyn Fn(u32) -> (u32, u32)| {
        let lit = (2..last - 1)
            .filter(|&i| {
                let (x, y) = f(i);
                !dark(frame.get(x, y))
            })
            .count() as u32;
        lit * 2 >= last - 3
    };
    let sides: [&dyn Fn(u32) -> (u32, u32); 4] = [
        &|i| (x0 + i, y0 + 1),
        &|i| (x0 + i, y0 + last - 1),
        &|i| (x0 + 1, y0 + i),
        &|i| (x0 + last - 1, y0 + i),
    ];
    sides.iter().all(|f| side_ok(*f)).then_some(score)
}

/// Copies the palette pixels (row-major, 254x254).
pub fn extract_palette(frame: &Frame, p: PaletteRect) -> Vec<Rgb> {
    let mut out = Vec::with_capacity((PALETTE_SIZE * PALETTE_SIZE) as usize);
    for y in 0..PALETTE_SIZE {
        for x in 0..PALETTE_SIZE {
            out.push(frame.get(p.x + x, p.y + y));
        }
    }
    out
}

/// Layout of the result text under the five preview slots, relative to the
/// palette's inner top-left corner.
pub mod layout {
    /// Left edge of each slot's text block.
    pub const RESULT_X: [i64; 5] = [-121, -45, 31, 107, 183];
    /// Top of the hex line, then the R, G and B lines.
    pub const RESULT_LINE_Y: [i64; 4] = [392, 408, 424, 440];
    pub const GLYPH_H: i64 = 9;
    pub const RESULT_W: i64 = 70;
}
