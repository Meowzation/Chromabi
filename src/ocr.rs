//! Reads the result codes the game prints under the five preview slots.
//!
//! The game's own text is the ground truth for what a dye attempt produced:
//! it is unaffected by HDR or capture color shifts. Each slot shows
//! `#RRGGBB` and `R: n`, `G: n`, `B: n`; we read the decimal lines and use the
//! hex line as a cross-check when every glyph in it is known.

use crate::color::Rgb;
use crate::detect::{layout, PaletteRect};
use crate::frame::Frame;
use std::sync::OnceLock;

const GLYPH_H: usize = layout::GLYPH_H as usize;
/// Column ink sum above which a column belongs to a glyph.
const COLUMN_ON: f32 = 0.35;
/// Worst acceptable per-glyph mismatch (mean absolute ink difference).
const MAX_GLYPH_SCORE: f32 = 0.16;

struct Glyph {
    ch: char,
    w: usize,
    ink: Vec<f32>, // row-major, GLYPH_H rows
}

fn glyphs() -> &'static [Glyph] {
    static G: OnceLock<Vec<Glyph>> = OnceLock::new();
    G.get_or_init(|| parse_glyphs(include_str!("glyphs.txt")))
}

fn parse_glyphs(src: &str) -> Vec<Glyph> {
    let mut out = Vec::new();
    let mut cur: Option<(char, Vec<&str>)> = None;
    let flush = |cur: &mut Option<(char, Vec<&str>)>, out: &mut Vec<Glyph>| {
        if let Some((ch, rows)) = cur.take() {
            assert_eq!(rows.len(), GLYPH_H, "glyph {ch:?} rows");
            let w = rows[0].len();
            let ink = rows
                .iter()
                .flat_map(|r| {
                    assert_eq!(r.len(), w, "glyph {ch:?} width");
                    r.bytes().map(|b| (b - b'0') as f32 / 9.0)
                })
                .collect();
            out.push(Glyph { ch, w, ink });
        }
    };
    for line in src.lines() {
        if line.starts_with('#') && !line.starts_with("glyph") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("glyph ") {
            flush(&mut cur, &mut out);
            cur = Some((rest.chars().next().expect("glyph char"), Vec::new()));
        } else if !line.is_empty() {
            cur.as_mut().expect("rows before glyph header").1.push(line);
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn max_glyph_width() -> usize {
    glyphs().iter().map(|g| g.w).max().unwrap_or(8)
}

/// First template for a character as (width, row-major ink 0..1), for
/// rendering test frames.
pub fn glyph_template(ch: char) -> Option<(usize, &'static [f32])> {
    glyphs()
        .iter()
        .find(|g| g.ch == ch)
        .map(|g| (g.w, g.ink.as_slice()))
}

/// Ink columns of one text line: `cols[x][row]` in 0..=1.
struct Line {
    cols: Vec<[f32; GLYPH_H]>,
}

fn lum(c: Rgb) -> f32 {
    0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32
}

fn sample_line(frame: &Frame, x0: i64, y0: i64) -> Option<Line> {
    let w = layout::RESULT_W as usize;
    let mut lums = Vec::with_capacity(w * GLYPH_H);
    for dy in 0..GLYPH_H as i64 {
        for dx in 0..w as i64 {
            lums.push(lum(frame.get_i(x0 + dx, y0 + dy)?));
        }
    }
    // The form background can be any UI color (and see-through), and the text
    // dark-on-light or light-on-dark. Estimate both per line: the background
    // is the bulk of the pixels, the ink the minority on one side of it. Ink
    // is scaled by this line's own contrast, so HDR, a dimmed (inactive) form
    // or theme shifts don't move the threshold.
    let mut sorted = lums.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = sorted.len();
    let (lo, mid, hi) = (sorted[0], sorted[n / 2], sorted[n - 1]);
    let dark_ink = mid - lo >= hi - mid;
    let (bg, contrast) = if dark_ink {
        let bg = sorted[n * 9 / 10] + 2.0;
        (bg, bg - lo)
    } else {
        let bg = sorted[n / 10] - 2.0;
        (bg, hi - bg)
    };
    if contrast < 25.0 {
        return None; // no text
    }
    let mut cols = vec![[0f32; GLYPH_H]; w];
    for dy in 0..GLYPH_H {
        for dx in 0..w {
            let ink = if dark_ink {
                bg - lums[dy * w + dx]
            } else {
                lums[dy * w + dx] - bg
            };
            cols[dx][dy] = (ink / contrast).clamp(0.0, 1.0);
        }
    }
    Some(Line { cols })
}

fn col_sum(c: &[f32; GLYPH_H]) -> f32 {
    c.iter().sum()
}

/// Splits a line into glyph column ranges (inclusive). If `expected` is given,
/// wide runs are split until that many glyphs exist; otherwise runs wider than
/// the widest known glyph are split.
fn segment(line: &Line, expected: Option<usize>) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in line.cols.iter().enumerate() {
        let on = col_sum(c) > COLUMN_ON;
        match (on, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((s, i - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, line.cols.len() - 1));
    }
    let max_w = max_glyph_width();
    loop {
        let need_split = match expected {
            Some(n) => runs.len() < n,
            None => runs.iter().any(|&(a, b)| b - a + 1 > max_w),
        };
        if !need_split {
            break;
        }
        let k = (0..runs.len())
            .max_by_key(|&i| runs[i].1 - runs[i].0)
            .unwrap();
        let (a, b) = runs[k];
        if b - a < 4 {
            break;
        }
        let cut = (a + 2..b - 1)
            .min_by(|&x, &y| {
                col_sum(&line.cols[x])
                    .partial_cmp(&col_sum(&line.cols[y]))
                    .unwrap()
            })
            .unwrap();
        let parts = if col_sum(&line.cols[cut]) < COLUMN_ON {
            [(a, cut - 1), (cut + 1, b)]
        } else {
            [(a, cut - 1), (cut, b)]
        };
        runs.splice(k..=k, parts);
    }
    runs
}

/// Best matching character for a segment and its mismatch score.
fn classify(line: &Line, (a, b): (usize, usize), allowed: &str) -> Option<(char, f32)> {
    let mut best: Option<(char, f32)> = None;
    for g in glyphs().iter().filter(|g| allowed.contains(g.ch)) {
        // Anti-aliasing can shift where a glyph's first inked column falls,
        // so try the template one column either side.
        for shift in -1i64..=1 {
            let t0 = a as i64 + shift;
            let lo = (a as i64).min(t0);
            let hi = (b as i64).max(t0 + g.w as i64 - 1);
            let mut err = 0f32;
            for x in lo..=hi {
                let seg_col = (x >= a as i64 && x <= b as i64).then(|| &line.cols[x as usize]);
                let tx = x - t0;
                for row in 0..GLYPH_H {
                    let s = seg_col.map_or(0.0, |c| c[row]);
                    let t = if tx >= 0 && (tx as usize) < g.w {
                        g.ink[row * g.w + tx as usize]
                    } else {
                        0.0
                    };
                    err += (s - t).abs();
                }
            }
            let score = err / ((hi - lo + 1) as usize * GLYPH_H) as f32;
            if best.is_none_or(|(_, s)| score < s) {
                best = Some((g.ch, score));
            }
        }
    }
    best
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRead {
    pub text: String,
    /// Worst glyph score in the line (lower is better).
    pub worst: f32,
}

fn read(line: &Line, expected: Option<usize>, allowed: &str) -> Option<LineRead> {
    // Faint smudges (compression ringing, dimmed UI edges) are not glyphs: a
    // real glyph always has a near-solid core pixel.
    let segs: Vec<_> = segment(line, expected)
        .into_iter()
        .filter(|&(a, b)| {
            line.cols[a..=b]
                .iter()
                .flatten()
                .fold(0f32, |m, &v| m.max(v))
                >= 0.5
        })
        .collect();
    if segs.is_empty() || expected.is_some_and(|n| segs.len() != n) {
        return None;
    }
    let mut text = String::new();
    let mut worst = 0f32;
    for s in segs {
        let (ch, score) = classify(line, s, allowed)?;
        text.push(ch);
        worst = worst.max(score);
    }
    Some(LineRead { text, worst })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HexCheck {
    /// Hex line read and agrees with the decimal lines.
    Agrees,
    /// Hex line contains a glyph we have no template for yet.
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultRead {
    pub rgb: Rgb,
    pub hex: HexCheck,
}

fn read_channel(line: &Line, prefix: char) -> Option<(u8, f32)> {
    let r = read(line, None, "RGB:0123456789")?;
    if r.worst > MAX_GLYPH_SCORE {
        return None;
    }
    let mut chars = r.text.chars();
    if chars.next()? != prefix || chars.next()? != ':' {
        return None;
    }
    let digits: String = chars.collect();
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    digits
        .parse::<u16>()
        .ok()
        .filter(|&v| v <= 255)
        .map(|v| (v as u8, r.worst))
}

/// Without a hex cross-check, decimal lines must match more tightly.
const STRICT_GLYPH_SCORE: f32 = 0.10;

/// Reads one result slot (0..5). `None` when no confident reading exists.
pub fn read_result(frame: &Frame, palette: PaletteRect, slot: usize) -> Option<ResultRead> {
    let x = palette.x as i64 + layout::RESULT_X[slot];
    let y = |i: usize| palette.y as i64 + layout::RESULT_LINE_Y[i];
    let (r, sr) = read_channel(&sample_line(frame, x, y(1))?, 'R')?;
    let (g, sg) = read_channel(&sample_line(frame, x, y(2))?, 'G')?;
    let (b, sb) = read_channel(&sample_line(frame, x, y(3))?, 'B')?;
    let rgb = Rgb::new(r, g, b);
    let hex = match sample_line(frame, x, y(0)).and_then(|l| read(&l, Some(7), "#0123456789ABCDEF"))
    {
        Some(h) if h.worst <= MAX_GLYPH_SCORE && h.text.starts_with('#') => {
            match Rgb::from_hex(&h.text[1..]) {
                Some(v) if v == rgb => HexCheck::Agrees,
                // A confident hex reading that disagrees means something is off:
                // refuse the whole slot rather than guess.
                _ if h.worst <= STRICT_GLYPH_SCORE => return None,
                _ => HexCheck::Unreadable,
            }
        }
        _ => HexCheck::Unreadable,
    };
    if hex == HexCheck::Unreadable && sr.max(sg).max(sb) > STRICT_GLYPH_SCORE {
        return None;
    }
    Some(ResultRead { rgb, hex })
}

/// Reads all five result slots.
pub fn read_results(frame: &Frame, palette: PaletteRect) -> [Option<ResultRead>; 5] {
    std::array::from_fn(|i| read_result(frame, palette, i))
}

/// Is any result text shown under the preview slots? (False in Ready.)
pub fn has_result_text(frame: &Frame, palette: PaletteRect) -> bool {
    (0..5).any(|i| debug_slot(frame, palette, i).iter().any(Option::is_some))
}

/// Raw line readings for one slot (hex, R, G, B) for diagnostics.
pub fn debug_slot(frame: &Frame, palette: PaletteRect, slot: usize) -> [Option<LineRead>; 4] {
    let x = palette.x as i64 + layout::RESULT_X[slot];
    std::array::from_fn(|i| {
        let line = sample_line(frame, x, palette.y as i64 + layout::RESULT_LINE_Y[i])?;
        if i == 0 {
            read(&line, Some(7), "#0123456789ABCDEF")
        } else {
            read(&line, None, "RGB:0123456789")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_table_parses() {
        let g = glyphs();
        assert!(g.len() >= 19);
        for ch in "0123456789RGB:#".chars() {
            assert!(g.iter().any(|x| x.ch == ch), "missing glyph {ch:?}");
        }
    }
}
