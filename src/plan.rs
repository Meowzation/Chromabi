//! Planning where to put the mouse during Pick Color.
//!
//! Facts from Kiv's recordings:
//! - Pick Color shows five eyedroppers in a random "X" layout that is fixed for
//!   that attempt: slot 1 in the middle, slots 2/3 above-left/above-right,
//!   slots 4/5 below-left/below-right (each roughly 30-50 px away).
//! - The whole layout follows the mouse 1:1 and wraps around the palette with
//!   period 256 (positions -1 and 254 are on the border).
//! - The five preview slots update live while hovering; clicking locks them.
//!
//! So: read the palette, read the layout, then search every mouse position for
//! one where enough eyedroppers land on accepted colors. The game's printed
//! preview codes confirm the choice before clicking.

use crate::color::Rgb;
use crate::cursor::Cursor;
use crate::detect::PALETTE_SIZE;
use crate::target::Target;

pub const WRAP: i32 = 256;

/// Wraps a palette coordinate into -1..=254.
pub fn wrap(v: i32) -> i32 {
    (v + 1).rem_euclid(WRAP) - 1
}

/// Shortest wrapped displacement, in -128..128.
fn wrapped_delta(d: i32) -> i32 {
    (d + 128).rem_euclid(WRAP) - 128
}

/// Eyedropper offsets from slot 1 (the middle one), in slot order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub offsets: [(i32, i32); 5],
}

/// Identifies the layout and the middle eyedropper's position from the five
/// detected cursors. `None` unless exactly one cursor has the other four in
/// four different diagonal directions.
pub fn shape_from_cursors(cursors: &[Cursor]) -> Option<(Shape, (i32, i32))> {
    if cursors.len() != 5 {
        return None;
    }
    let mut found = None;
    for c in cursors {
        let mut slots: [Option<(i32, i32)>; 5] = [Some((0, 0)), None, None, None, None];
        let mut ok = true;
        for o in cursors.iter().filter(|o| *o != c) {
            let d = (wrapped_delta(o.x - c.x), wrapped_delta(o.y - c.y));
            let slot = match (d.0.signum(), d.1.signum()) {
                (-1, -1) => 1,
                (1, -1) => 2,
                (-1, 1) => 3,
                (1, 1) => 4,
                _ => {
                    ok = false;
                    break;
                }
            };
            if slots[slot].replace(d).is_some() {
                ok = false;
                break;
            }
        }
        if ok {
            if found.is_some() {
                return None; // ambiguous
            }
            found = Some((
                Shape {
                    offsets: slots.map(|s| s.unwrap()),
                },
                (c.x, c.y),
            ));
        }
    }
    found
}

impl Shape {
    /// Palette positions of the five eyedroppers when the middle one is at `center`.
    pub fn positions(&self, center: (i32, i32)) -> [(i32, i32); 5] {
        self.offsets
            .map(|(dx, dy)| (wrap(center.0 + dx), wrap(center.1 + dy)))
    }
}

/// How far a captured palette pixel may be from the game's true color. 0 for
/// normal captures; a few units when Windows HDR shifts the capture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureSlack(pub u8);

/// Could a palette pixel captured as `seen` really be an accepted color?
fn maybe_accepted(target: &Target, seen: Rgb, slack: u8) -> Option<u32> {
    let s = slack as i32;
    let mut best: Option<u32> = None;
    for &want in &target.colors {
        // Nearest color to `want` inside the capture's uncertainty box.
        let clamp = |w: u8, c: u8| (w as i32).clamp(c as i32 - s, c as i32 + s).clamp(0, 255) as u8;
        let near = Rgb::new(
            clamp(want.r, seen.r),
            clamp(want.g, seen.g),
            clamp(want.b, seen.b),
        );
        if target.tolerance.accepts(want, near) {
            let d = want.max_channel_diff(seen) as u32;
            best = Some(best.map_or(d, |b| b.min(d)));
        }
    }
    best
}

/// Palette search (madye's 팔레트 검색): how many palette pixels could be an
/// accepted color, allowing `slack` for HDR-shifted captures.
pub fn palette_matches(palette: &[Rgb], target: &Target, slack: CaptureSlack) -> usize {
    palette
        .iter()
        .filter(|&&c| maybe_accepted(target, c, slack.0).is_some())
        .count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Where the middle eyedropper should go (palette coordinates).
    pub center: (i32, i32),
    /// Slots expected to land on an accepted color.
    pub expected: [bool; 5],
    /// Neighbouring centers (of 8) that also satisfy the target: tolerance to
    /// being off by a pixel.
    pub robustness: u8,
    /// Sum of max-channel distances of the counted slots (lower is closer).
    pub distance: u32,
}

/// Every mouse position that satisfies the target, best first, at most `limit`,
/// spaced at least 3 px apart.
/// `known[i] == false` marks palette pixels that couldn't be seen (covered by
/// an eyedropper drawing); they never count as matches.
pub fn plan(
    palette: &[Rgb],
    known: Option<&[bool]>,
    target: &Target,
    shape: &Shape,
    slack: CaptureSlack,
    limit: usize,
) -> Vec<Candidate> {
    let n = PALETTE_SIZE as i32;
    assert_eq!(palette.len(), (n * n) as usize);
    // Per-pixel acceptance and distance; border positions never match.
    let dist: Vec<Option<u32>> = palette
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if known.is_none_or(|k| k[i]) {
                maybe_accepted(target, c, slack.0)
            } else {
                None
            }
        })
        .collect();
    let at = |(x, y): (i32, i32)| -> Option<u32> {
        if (0..n).contains(&x) && (0..n).contains(&y) {
            dist[(y * n + x) as usize]
        } else {
            None
        }
    };
    let need = target.matches.max(1) as usize;
    let check = |center: (i32, i32)| -> Option<([bool; 5], u32)> {
        let pos = shape.positions(center);
        let mut hit = [false; 5];
        let mut per_slot = [u32::MAX; 5];
        for i in 0..5 {
            if let Some(d) = at(pos[i]) {
                hit[i] = true;
                per_slot[i] = d;
            }
        }
        if (0..5).any(|i| target.required[i] && !hit[i])
            || hit.iter().filter(|&&h| h).count() < need
        {
            return None;
        }
        // Distance over the slots we'd count: required ones plus the closest others.
        let mut others: Vec<u32> = (0..5)
            .filter(|&i| hit[i] && !target.required[i])
            .map(|i| per_slot[i])
            .collect();
        others.sort_unstable();
        let required = (0..5).filter(|&i| target.required[i]).count();
        let distance = (0..5)
            .filter(|&i| target.required[i])
            .map(|i| per_slot[i])
            .sum::<u32>()
            + others
                .iter()
                .take(need.saturating_sub(required))
                .sum::<u32>();
        Some((hit, distance))
    };
    let mut cands = Vec::new();
    // The mouse must stay on the palette, so the middle slot stays inside.
    for y in 0..n {
        for x in 0..n {
            if let Some((expected, distance)) = check((x, y)) {
                let robustness = [
                    (-1, -1),
                    (0, -1),
                    (1, -1),
                    (-1, 0),
                    (1, 0),
                    (-1, 1),
                    (0, 1),
                    (1, 1),
                ]
                .iter()
                .filter(|(dx, dy)| {
                    let c = (x + dx, y + dy);
                    (0..n).contains(&c.0) && (0..n).contains(&c.1) && check(c).is_some()
                })
                .count() as u8;
                cands.push(Candidate {
                    center: (x, y),
                    expected,
                    robustness,
                    distance,
                });
            }
        }
    }
    cands.sort_by_key(|c| {
        (
            c.distance,
            std::cmp::Reverse(c.robustness),
            c.center.1,
            c.center.0,
        )
    });
    let mut out: Vec<Candidate> = Vec::new();
    for c in cands {
        if out.len() >= limit {
            break;
        }
        if out
            .iter()
            .all(|o| (o.center.0 - c.center.0).abs() > 2 || (o.center.1 - c.center.1).abs() > 2)
        {
            out.push(c);
        }
    }
    out
}

/// Capture slack to plan with for a target. HDR-shifted captures were off by
/// up to ~8 per channel in Kiv's screenshots.
pub fn default_slack(hdr: bool) -> CaptureSlack {
    CaptureSlack(if hdr { 10 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Tolerance;

    fn c(x: i32, y: i32) -> Cursor {
        Cursor { x, y }
    }

    #[test]
    fn wrap_matches_recording() {
        assert_eq!(wrap(-2), 254);
        assert_eq!(wrap(-1), -1);
        assert_eq!(wrap(255), -1);
        assert_eq!(wrap(278), 22);
    }

    #[test]
    fn shape_from_recorded_frames() {
        // Kiv's clip, attempt 1, frame 176 (no wrap) and frame 1479 (wrapped).
        let a = [c(46, 98), c(119, 110), c(87, 148), c(45, 168), c(116, 183)];
        let (shape, center) = shape_from_cursors(&a).unwrap();
        assert_eq!(center, (87, 148));
        assert_eq!(
            shape.offsets,
            [(0, 0), (-41, -50), (32, -38), (-42, 20), (29, 35)]
        );
        let b = [c(249, 0), c(207, 20), c(22, 35), c(208, 206), c(25, 218)];
        let (shape_b, center_b) = shape_from_cursors(&b).unwrap();
        assert_eq!(shape_b, shape);
        assert_eq!(center_b, (249, 0));
        let mut pos = shape.positions(center_b);
        pos.sort();
        let mut want: Vec<_> = b.iter().map(|c| (c.x, c.y)).collect();
        want.sort();
        assert_eq!(pos.to_vec(), want);
        // Attempt 2 has a different layout.
        let d = [c(131, 95), c(68, 96), c(103, 132), c(133, 162), c(53, 163)];
        let (s2, c2) = shape_from_cursors(&d).unwrap();
        assert_eq!(c2, (103, 132));
        assert_eq!(
            s2.offsets,
            [(0, 0), (-35, -36), (28, -37), (-50, 31), (30, 30)]
        );
        assert!(shape_from_cursors(&d[..4]).is_none());
    }

    fn palette_with(spots: &[((i32, i32), Rgb)]) -> Vec<Rgb> {
        let mut p = vec![Rgb::new(40, 40, 40); (PALETTE_SIZE * PALETTE_SIZE) as usize];
        for &((x, y), col) in spots {
            p[(y * PALETTE_SIZE as i32 + x) as usize] = col;
        }
        p
    }

    #[test]
    fn plans_three_whites_and_respects_required_slots() {
        let shape = Shape {
            offsets: [(0, 0), (-41, -50), (32, -38), (-42, 20), (29, 35)],
        };
        let w = Rgb::new(255, 255, 255);
        // Put whites where slots 1, 2 and 5 land for center (100, 100).
        let spots: Vec<_> = [0usize, 1, 4]
            .iter()
            .map(|&i| (shape.positions((100, 100))[i], w))
            .collect();
        let pal = palette_with(&spots);
        let t = Target::single(w, 3, Tolerance::MaxChannel(0));
        let got = plan(&pal, None, &t, &shape, CaptureSlack(0), 5);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].center, (100, 100));
        assert_eq!(got[0].expected, [true, true, false, false, true]);
        let mut need3 = t.clone();
        need3.required[2] = true;
        assert!(plan(&pal, None, &need3, &shape, CaptureSlack(0), 5).is_empty());
    }

    #[test]
    fn hdr_slack_finds_shifted_pixels() {
        let shape = Shape {
            offsets: [(0, 0), (-41, -50), (32, -38), (-42, 20), (29, 35)],
        };
        let pink = Rgb::new(0xFB, 0xB1, 0xAD);
        let seen = Rgb::new(0xF6, 0xB6, 0xA8); // 5 off per channel, like HDR
        let pal = palette_with(&[((120, 130), seen)]);
        let t = Target::single(pink, 1, Tolerance::MaxChannel(0));
        assert!(plan(&pal, None, &t, &shape, CaptureSlack(0), 5).is_empty());
        let got = plan(&pal, None, &t, &shape, CaptureSlack(8), 50);
        assert!(got.iter().any(|c| c.center == (120, 130) && c.expected[0]));
    }

    #[test]
    fn wrapped_positions_are_used() {
        let shape = Shape {
            offsets: [(0, 0), (-41, -50), (32, -38), (-42, 20), (29, 35)],
        };
        let w = Rgb::new(255, 255, 255);
        // Center (10, 10): slot 2 wraps to (-31+256, -40+256) = (225, 216).
        let pal = palette_with(&[((225, 216), w)]);
        let t = Target::single(w, 1, Tolerance::MaxChannel(0));
        let got = plan(&pal, None, &t, &shape, CaptureSlack(0), 5);
        assert_eq!(got[0].center, (10, 10));
        assert_eq!(got[0].expected, [false, true, false, false, false]);
    }
}
