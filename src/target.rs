//! What the user is looking for, and whether a dye attempt delivered it.

use crate::color::Rgb;

/// How close a cursor's color must be to count as a match.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tolerance {
    /// madye's 오차: largest single R/G/B channel difference (0 = exact).
    MaxChannel(u8),
    /// Perceptual CIEDE2000 difference (0 = exact, ~1 barely noticeable).
    DeltaE(f32),
}

impl Tolerance {
    pub fn accepts(self, want: Rgb, got: Rgb) -> bool {
        match self {
            Tolerance::MaxChannel(e) => want.max_channel_diff(got) <= e,
            Tolerance::DeltaE(e) => want.delta_e(got) <= e as f64 + 1e-9,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Target {
    pub name: String,
    /// Any of these colors is acceptable (at least one).
    pub colors: Vec<Rgb>,
    pub tolerance: Tolerance,
    /// How many of the five cursors must land on an accepted color (madye 일치수).
    pub matches: u8,
    /// Cursors (0-based) that must each match (madye 일치 번호).
    pub required: [bool; 5],
}

impl Default for Target {
    fn default() -> Self {
        Target::single(Rgb::new(255, 255, 255), 1, Tolerance::MaxChannel(0))
    }
}

impl Target {
    pub fn single(color: Rgb, matches: u8, tolerance: Tolerance) -> Self {
        Self {
            name: String::new(),
            colors: vec![color],
            tolerance,
            matches,
            required: [false; 5],
        }
    }

    /// Accepts these colors too, skipping ones already there. Returns how many
    /// were added.
    pub fn add_colors(&mut self, colors: &[Rgb]) -> usize {
        let before = self.colors.len();
        for c in colors {
            if !self.colors.contains(c) {
                self.colors.push(*c);
            }
        }
        self.colors.len() - before
    }

    /// Display label: the name, or the color codes.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        self.colors
            .iter()
            .map(|c| c.hex())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Does this single color satisfy the target?
    pub fn accepts(&self, got: Rgb) -> bool {
        self.colors.iter().any(|&w| self.tolerance.accepts(w, got))
    }

    /// Checks the five result colors of an attempt.
    pub fn evaluate(&self, results: &[Rgb; 5]) -> Evaluation {
        let matched: [bool; 5] = std::array::from_fn(|i| self.accepts(results[i]));
        let count = matched.iter().filter(|&&m| m).count() as u8;
        let required_ok = (0..5).all(|i| !self.required[i] || matched[i]);
        Evaluation {
            matched,
            count,
            success: count >= self.matches.max(1) && required_ok,
        }
    }

    /// Basic sanity for saving/starting.
    pub fn validate(&self) -> Result<(), String> {
        if self.colors.is_empty() {
            return Err("Add at least one color.".into());
        }
        if !(1..=5).contains(&self.matches) {
            return Err("Matches must be between 1 and 5.".into());
        }
        let required = self.required.iter().filter(|&&r| r).count() as u8;
        if required > self.matches {
            return Err(format!(
                "{required} cursors are required but only {} matches are asked for.",
                self.matches
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evaluation {
    pub matched: [bool; 5],
    pub count: u8,
    pub success: bool,
}

/// Palette search (madye 팔레트 검색): positions in a 254x254 palette whose
/// color satisfies the target, as (x, y).
pub fn palette_search(palette: &[Rgb], width: u32, target: &Target) -> Vec<(u32, u32)> {
    palette
        .iter()
        .enumerate()
        .filter(|(_, &c)| target.accepts(c))
        .map(|(i, _)| (i as u32 % width, i as u32 / width))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb::new(255, 255, 255);

    #[test]
    fn adding_a_favorite_keeps_the_target_and_skips_duplicates() {
        let (pink, black) = (Rgb::new(251, 177, 173), Rgb::new(0, 0, 0));
        let mut t = Target::single(WHITE, 3, Tolerance::MaxChannel(2));
        assert_eq!(t.add_colors(&[pink, WHITE, black, pink]), 2);
        assert_eq!(t.colors, [WHITE, pink, black]);
        assert_eq!((t.matches, t.tolerance), (3, Tolerance::MaxChannel(2)));
        assert_eq!(t.add_colors(&[pink]), 0);
    }

    #[test]
    fn three_whites_like_kivs_clip() {
        let t = Target::single(WHITE, 3, Tolerance::MaxChannel(0));
        let results = [
            WHITE,
            WHITE,
            Rgb::new(0xE5, 0xD9, 0xAF),
            Rgb::new(0x7B, 0x75, 0x4A),
            WHITE,
        ];
        let e = t.evaluate(&results);
        assert_eq!(e.count, 3);
        assert!(e.success);
        assert_eq!(e.matched, [true, true, false, false, true]);
        let mut need_third = t.clone();
        need_third.required[2] = true;
        assert!(!need_third.evaluate(&results).success);
    }

    #[test]
    fn accepted_color_list_counts_any_member() {
        let mut t = Target::single(Rgb::new(0, 0, 0), 2, Tolerance::MaxChannel(0));
        t.colors.push(Rgb::new(10, 10, 10));
        let r = [Rgb::new(0, 0, 0), Rgb::new(10, 10, 10), WHITE, WHITE, WHITE];
        assert_eq!(t.evaluate(&r).count, 2);
    }

    #[test]
    fn delta_e_is_perceptual_not_per_channel() {
        // Every pair below is 6 apart in one channel (madye error 6), but how
        // visible that is varies a lot: dE 0.40, 1.19 and 3.27.
        let tol = Tolerance::DeltaE(1.5);
        assert!(tol.accepts(Rgb::new(200, 200, 40), Rgb::new(200, 200, 46)));
        assert!(tol.accepts(Rgb::new(251, 177, 173), Rgb::new(245, 177, 173)));
        assert!(!tol.accepts(Rgb::new(128, 128, 128), Rgb::new(134, 128, 128)));
    }

    #[test]
    fn validation() {
        let mut t = Target::single(WHITE, 1, Tolerance::MaxChannel(0));
        assert!(t.validate().is_ok());
        t.required = [true, true, false, false, false];
        assert!(t.validate().is_err());
        t.matches = 2;
        assert!(t.validate().is_ok());
        t.colors.clear();
        assert!(t.validate().is_err());
    }
}
