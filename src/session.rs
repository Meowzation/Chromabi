//! The auto-find loop, independent of Windows so it can be tested.
//!
//! The Dyeing Form has three states:
//! - **Ready**: no preview codes; the left button reads "Pick Color".
//! - **Picking**: five eyedroppers follow the mouse; preview codes update live.
//! - **Locked**: a click on the palette froze the five codes; the left button
//!   now reads **Start**, which dyes the item.
//!
//! The loop only ever clicks the left button in Ready, so it can never press
//! Start. One attempt: (Locked → Cancel →) Ready → read the palette → Pick
//! Color → read the eyedropper layout → plan a mouse position → hover there →
//! confirm the printed preview codes → click (press, hold, release) to lock.
//! If no position works, lock anywhere and Cancel for a new palette, like
//! madye does. On success it stops at Locked; the user presses Start.

use crate::color::Rgb;
use crate::cursor::{find_cursors, Cursor};
use crate::detect::{self, PaletteRect, PALETTE_SIZE};
use crate::frame::Frame;
use crate::ocr;
use crate::plan::{self, CaptureSlack, Shape};
use crate::target::{Evaluation, Target};

/// Button centres relative to the palette's inner top-left corner.
pub mod buttons {
    /// "Pick Color" in Ready; the same button reads "Start" in Locked.
    pub const PICK_COLOR: (i32, i32) = (124, 478);
    pub const CANCEL: (i32, i32) = (206, 478);
}

/// What the loop needs from the game. Coordinates are frame pixels.
pub trait Game {
    fn capture(&mut self) -> Result<Frame, String>;
    fn move_mouse(&mut self, x: i32, y: i32);
    /// Press, hold, release. Mabinogi ignores instant clicks.
    fn click(&mut self, x: i32, y: i32);
    fn sleep_ms(&mut self, ms: u64);
    /// `Some(reason)` stops the run (hotkey, user moved the mouse, game lost focus).
    fn check_abort(&mut self) -> Option<String> {
        None
    }
    /// Progress for the UI.
    fn report(&mut self, _event: &Event) {}
    /// Diagnostic detail for the run log.
    fn note(&mut self, _msg: &str) {}
    /// Called once with the run's result.
    fn finished(&mut self, _out: &Outcome) {}
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub max_attempts: u32,
    /// Extra capture tolerance for planning (HDR); results are always
    /// confirmed from the printed codes.
    pub slack: CaptureSlack,
    /// Candidate positions to hover before giving up on a palette.
    pub tries_per_palette: usize,
    /// Poll interval while waiting for the game to react.
    pub poll_ms: u64,
    /// Give up waiting for a reaction after this long.
    pub react_timeout_ms: u64,
    pub pick_timeout_ms: u64,
    /// The dye window can vanish for a moment while the game redraws it
    /// (after Pick Color or Cancel); only give up after this long.
    pub lost_timeout_ms: u64,
    /// Consecutive identical frames needed before trusting the preview codes
    /// (the game's text lags the eyedroppers a little).
    pub stable_polls: u32,
    /// Pick Color presses per attempt; the game can drop one while lagging.
    pub pick_presses: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_attempts: 500,
            slack: CaptureSlack(0),
            tries_per_palette: 3,
            poll_ms: 16,
            react_timeout_ms: 1500,
            pick_timeout_ms: 600,
            lost_timeout_ms: 3000,
            stable_polls: 4,
            pick_presses: 6,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Colors locked; the five printed results. The user presses Start.
    Found {
        results: [Rgb; 5],
        evaluation: Evaluation,
        attempts: u32,
    },
    Stopped {
        attempts: u32,
        reason: String,
    },
    GaveUp {
        attempts: u32,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Attempt(u32),
    NoPosition,
    Hover {
        center: (i32, i32),
        preview: Option<[Rgb; 5]>,
    },
    Locked([Rgb; 5]),
    /// Locked colors differed from the hover preview; will cancel.
    LockMismatch([Rgb; 5]),
}

/// Form state as seen in one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormState {
    Ready,
    Picking,
    Locked,
    /// Partly readable text or a transition frame.
    Unclear,
}

pub fn form_state(f: &Frame, p: PaletteRect) -> FormState {
    if !find_cursors(f, p).is_empty() {
        return FormState::Picking;
    }
    if read_all(f, p).is_some() {
        FormState::Locked
    } else if !ocr::has_result_text(f, p) {
        FormState::Ready
    } else {
        FormState::Unclear
    }
}

enum Abort {
    Stopped(String),
    Fail(String),
}

impl From<String> for Abort {
    fn from(s: String) -> Self {
        Abort::Fail(s)
    }
}
impl From<&str> for Abort {
    fn from(s: &str) -> Self {
        Abort::Fail(s.to_string())
    }
}

type Step<T> = Result<T, Abort>;

pub struct Session<'a, G: Game> {
    pub game: &'a mut G,
    pub settings: Settings,
    /// Middle eyedropper position minus mouse position, learned on first use.
    mouse_offset: Option<(i32, i32)>,
    pub log: Vec<Event>,
}

impl<'a, G: Game> Session<'a, G> {
    pub fn new(game: &'a mut G, settings: Settings) -> Self {
        Self {
            game,
            settings,
            mouse_offset: None,
            log: Vec::new(),
        }
    }

    fn push(&mut self, e: Event) {
        self.game.report(&e);
        self.log.push(e);
    }

    pub fn run(&mut self, target: &Target) -> Outcome {
        if let Err(e) = target.validate() {
            return Outcome::Error(e);
        }
        for attempt in 1..=self.settings.max_attempts {
            self.push(Event::Attempt(attempt));
            match self.attempt(target) {
                Ok(Some((results, evaluation))) => {
                    return Outcome::Found {
                        results,
                        evaluation,
                        attempts: attempt,
                    }
                }
                Ok(None) => {}
                Err(Abort::Stopped(reason)) => {
                    return Outcome::Stopped {
                        attempts: attempt,
                        reason,
                    }
                }
                Err(Abort::Fail(e)) => return Outcome::Error(e),
            }
        }
        Outcome::GaveUp {
            attempts: self.settings.max_attempts,
        }
    }

    fn check(&mut self) -> Step<()> {
        match self.game.check_abort() {
            Some(reason) => Err(Abort::Stopped(reason)),
            None => Ok(()),
        }
    }

    fn capture_palette(&mut self) -> Step<(Frame, PaletteRect)> {
        let mut waited = 0;
        loop {
            self.check()?;
            let f = self.game.capture()?;
            if let Some(p) = detect::find_palette(&f) {
                if waited > 0 {
                    self.game
                        .note(&format!("dye window back after {waited} ms"));
                }
                return Ok((f, p));
            }
            if waited == 0 {
                self.game.note("dye window not visible; waiting");
            }
            if waited >= self.settings.lost_timeout_ms {
                return Err("Dye window not found. Open the Dyeing Form and select a part.".into());
            }
            self.game.sleep_ms(self.settings.poll_ms);
            waited += self.settings.poll_ms;
        }
    }

    /// Polls until `cond` returns Some, or times out.
    fn wait_for<T>(
        &mut self,
        cond: impl FnMut(&Frame, PaletteRect) -> Option<T>,
    ) -> Step<Option<T>> {
        self.wait_for_within(self.settings.react_timeout_ms, cond)
    }

    fn wait_for_within<T>(
        &mut self,
        timeout_ms: u64,
        mut cond: impl FnMut(&Frame, PaletteRect) -> Option<T>,
    ) -> Step<Option<T>> {
        let mut waited = 0;
        loop {
            let (f, p) = self.capture_palette()?;
            if let Some(v) = cond(&f, p) {
                return Ok(Some(v));
            }
            if waited >= timeout_ms {
                return Ok(None);
            }
            self.game.sleep_ms(self.settings.poll_ms);
            waited += self.settings.poll_ms;
        }
    }

    /// True once the form has shown Ready (no eyedroppers, no codes) for
    /// several frames in a row, so a lagging game has settled.
    fn stable_ready(&mut self) -> Step<bool> {
        let mut streak = 0;
        let got = self.wait_for(|f, p| {
            streak = if form_state(f, p) == FormState::Ready {
                streak + 1
            } else {
                0
            };
            (streak >= 3).then_some(())
        })?;
        Ok(got.is_some())
    }

    /// Waits for a state that holds for two consecutive frames.
    fn wait_state(&mut self, want: FormState) -> Step<bool> {
        let mut streak = 0;
        let got = self.wait_for(|f, p| {
            streak = if form_state(f, p) == want {
                streak + 1
            } else {
                0
            };
            (streak >= 2).then_some(())
        })?;
        Ok(got.is_some())
    }

    fn at(p: PaletteRect, (x, y): (i32, i32)) -> (i32, i32) {
        (p.x as i32 + x, p.y as i32 + y)
    }

    fn click_button(&mut self, button: (i32, i32)) -> Step<()> {
        let (_, pal) = self.capture_palette()?;
        let name = if button == buttons::CANCEL {
            "Cancel"
        } else {
            "Pick Color"
        };
        self.game.note(&format!("press {name}"));
        let (x, y) = Self::at(pal, button);
        self.game.click(x, y);
        Ok(())
    }

    /// Brings the form to Ready (Cancel from Locked), never pressing Start.
    fn reach_ready(&mut self) -> Step<()> {
        for _ in 0..3 {
            let mut state = FormState::Unclear;
            self.wait_for(|f, p| {
                state = form_state(f, p);
                (state != FormState::Unclear).then_some(())
            })?;
            self.game.note(&format!("form state: {state:?}"));
            match state {
                FormState::Ready | FormState::Picking => return Ok(()),
                FormState::Locked => {
                    self.click_button(buttons::CANCEL)?;
                    if self.wait_state(FormState::Ready)? {
                        return Ok(());
                    }
                    self.game.note("Cancel: form didn't show Pick Color yet");
                }
                FormState::Unclear => {}
            }
        }
        Err("Couldn't get the dye window back to Pick Color. Stopped so you can check.".into())
    }

    fn attempt(&mut self, target: &Target) -> Step<Option<([Rgb; 5], Evaluation)>> {
        self.reach_ready()?;
        let (frame, pal) = self.capture_palette()?;
        let picking = form_state(&frame, pal) == FormState::Picking;
        // The palette is fixed for the attempt, so read it clean before Pick
        // Color draws eyedroppers over it.
        let clean = (!picking).then(|| detect::extract_palette(&frame, pal));
        // Press Pick Color, then park the mouse so the middle eyedropper is
        // near the palette centre and read the layout. An eyedropper over a
        // black area can't be seen, so try a few spots. When the game lags it
        // can drop the press: if the form is still plainly in Ready (no
        // eyedroppers, no codes), press again. Pressing in Ready is always
        // safe: the button only reads Start once colors are locked.
        let off = self.mouse_offset.unwrap_or((0, 0));
        let mut seen = None;
        let mut park = (0, 0);
        for press in 0..self.settings.pick_presses {
            if !picking {
                if !self.stable_ready()? {
                    break;
                }
                if press > 0 {
                    self.game
                        .note("Pick Color didn't register (game lag?); pressing it again");
                }
                self.click_button(buttons::PICK_COLOR)?;
            }
            for (i, spot) in [(127, 127), (90, 165), (165, 90), (100, 100), (155, 155)]
                .into_iter()
                .enumerate()
            {
                park = (spot.0 - off.0, spot.1 - off.1);
                let (mx, my) = Self::at(pal, park);
                self.game.move_mouse(mx, my);
                // The first spot also waits for Pick Color to take effect.
                let timeout = if i == 0 {
                    self.settings.pick_timeout_ms
                } else {
                    200
                };
                let need = self.settings.stable_polls;
                let mut partial: Option<(Vec<Cursor>, u32)> = None;
                seen = self
                    .wait_for_within(timeout, |f, p| {
                        let c = find_cursors(f, p);
                        if let Some((s, center)) = plan::shape_from_cursors(&c) {
                            return Some(Some((s, center, c, detect::extract_palette(f, p))));
                        }
                        let n = match &partial {
                            Some((last, n)) if *last == c => n + 1,
                            _ => 1,
                        };
                        let hidden = !c.is_empty() && n >= need;
                        partial = Some((c, n));
                        hidden.then_some(None)
                    })?
                    .flatten();
                if seen.is_some() {
                    break;
                }
                if i == 0 && !picking {
                    let (f, p) = self.capture_palette()?;
                    if form_state(&f, p) == FormState::Ready {
                        break;
                    }
                }
            }
            if seen.is_some() || picking {
                break;
            }
        }
        if let Some((_, center, ref cursors, _)) = seen {
            self.game.note(&format!(
                "eyedroppers: middle at {center:?}, {} seen, mouse parked at {park:?}",
                cursors.len()
            ));
        }

        let Some((shape, center, cursors, during)) = seen else {
            return Err(
                "Pick Color didn't start. Select a part to dye first, then try again.".into(),
            );
        };
        // The mouse offset isn't learned here: this frame may still show the
        // eyedroppers where the mouse was before (game lag). try_candidate
        // learns it from frames that have settled.
        let _ = center;
        let visible = visible_mask(&cursors);
        let (palette, known) = match clean {
            Some(c) if same_palette(&c, &during, &visible, self.settings.slack.0) => (c, None),
            _ => (during, Some(visible)),
        };
        let cands = plan::plan(
            &palette,
            known.as_deref(),
            target,
            &shape,
            self.settings.slack,
            self.settings.tries_per_palette,
        );
        self.game.note(&format!(
            "{} candidate positions on this palette",
            cands.len()
        ));
        if cands.is_empty() {
            self.push(Event::NoPosition);
        }
        for cand in cands {
            if let Some(hit) = self.try_candidate(target, &shape, cand.center)? {
                return Ok(Some(hit));
            }
        }
        // No luck with this palette. If still picking, lock wherever the mouse
        // is; the next attempt cancels from Locked.
        let (f, p) = self.capture_palette()?;
        if form_state(&f, p) == FormState::Picking {
            self.game
                .note("not on this palette: lock anywhere, then Cancel");
            let (mx, my) = Self::at(p, (127, 127));
            self.game.move_mouse(mx, my);
            self.game.click(mx, my);
            self.wait_for(|f, p| (form_state(f, p) != FormState::Picking).then_some(()))?;
        }
        Ok(None)
    }

    fn try_candidate(
        &mut self,
        target: &Target,
        shape: &Shape,
        center: (i32, i32),
    ) -> Step<Option<([Rgb; 5], Evaluation)>> {
        let n = PALETTE_SIZE as i32;
        let want_positions = shape.positions(center);
        let mut preview = None;
        let mut mouse_px = (0, 0);
        // Up to two corrections if the eyedroppers land off by a few pixels.
        for _ in 0..3 {
            let off = self.mouse_offset.unwrap_or((0, 0));
            // The layout wraps, so the mouse can always stay on the palette.
            let mouse = (plan::wrap(center.0 - off.0), plan::wrap(center.1 - off.1));
            if !(0..n).contains(&mouse.0) || !(0..n).contains(&mouse.1) {
                return Ok(None); // would put the mouse on the border
            }
            let (before_frame, pal) = self.capture_palette()?;
            let before = read_all(&before_frame, pal);
            mouse_px = Self::at(pal, mouse);
            self.game.move_mouse(mouse_px.0, mouse_px.1);
            // Accept the preview only once the eyedroppers are drawn where we
            // aimed and the codes have stayed the same for several frames: the
            // game draws the eyedroppers a little after the mouse moves, and
            // its text a little after that. If they settle somewhere else, the
            // offset guess is off: learn from where they really are.
            let need = self.settings.stable_polls;
            let mut streak = 0;
            let mut last_read: Option<[Rgb; 5]> = None;
            let mut elsewhere: Option<((i32, i32), u32)> = None;
            let mut hidden_streak = 0;
            let mut polls = 0;
            let seen = self.wait_for(|f, p| {
                polls += 1;
                let read = read_all(f, p);
                match plan::shape_from_cursors(&find_cursors(f, p)) {
                    Some((s, c)) if s == *shape && s.positions(c) == want_positions => {
                        elsewhere = None;
                        hidden_streak = 0;
                        streak = if read.is_some() && read == last_read {
                            streak + 1
                        } else {
                            1
                        };
                        last_read = read;
                        (streak >= need).then(|| (None, read.unwrap()))
                    }
                    Some((s, c)) if s == *shape => {
                        streak = 0;
                        hidden_streak = 0;
                        let n = match elsewhere {
                            Some((e, n)) if e == c => n + 1,
                            _ => 1,
                        };
                        elsewhere = Some((c, n));
                        // Settled somewhere else for a good while: not lag.
                        (n >= need * 3).then_some((Some(c), [Rgb::new(0, 0, 0); 5]))
                    }
                    _ => {
                        // An eyedropper over black can't be seen; fall back to
                        // codes that changed from before and then held still.
                        streak = 0;
                        hidden_streak = if read.is_some() && read == last_read && read != before {
                            hidden_streak + 1
                        } else {
                            1
                        };
                        last_read = read;
                        (polls > need && hidden_streak >= need).then(|| (None, read.unwrap()))
                    }
                }
            })?;
            match seen {
                None => break,
                Some((Some(actual), _)) => {
                    // Learn the real mouse-to-eyedropper offset and retry.
                    let o = self.mouse_offset.unwrap_or((0, 0));
                    let d = (
                        plan::wrap(actual.0 - center.0 + 128) - 128,
                        plan::wrap(actual.1 - center.1 + 128) - 128,
                    );
                    self.game.note(&format!(
                        "eyedroppers settled at {actual:?}, aimed {center:?}: offset {o:?} -> {:?}",
                        (o.0 + d.0, o.1 + d.1)
                    ));
                    self.mouse_offset = Some((o.0 + d.0, o.1 + d.1));
                }
                Some((None, read)) => {
                    if self.mouse_offset.is_none() {
                        self.mouse_offset = Some(off);
                    }
                    preview = Some(read);
                    break;
                }
            }
        }
        self.push(Event::Hover { center, preview });
        let Some(preview) = preview else {
            return Ok(None);
        };
        if !target.evaluate(&preview).success {
            return Ok(None);
        }
        for _ in 0..2 {
            self.game.click(mouse_px.0, mouse_px.1);
            let mut state = FormState::Unclear;
            let mut streak = 0;
            let mut last: Option<[Rgb; 5]> = None;
            let locked = self.wait_for(|f, p| {
                state = form_state(f, p);
                let read = read_all(f, p);
                streak = if state == FormState::Locked && read.is_some() && read == last {
                    streak + 1
                } else if state == FormState::Locked && read.is_some() {
                    1
                } else {
                    0
                };
                last = read;
                (streak >= 2).then_some(read).flatten()
            })?;
            match locked {
                Some(results) if target.evaluate(&results).success => {
                    self.push(Event::Locked(results));
                    return Ok(Some((results, target.evaluate(&results))));
                }
                Some(results) => {
                    // Locked, but not what the preview showed: the next attempt cancels.
                    self.push(Event::LockMismatch(results));
                    return Ok(None);
                }
                None if state == FormState::Picking => {} // click not registered; once more
                None => break,
            }
        }
        Err("Clicked, but the colors didn't lock. Stopped so you can check.".into())
    }
}

/// Tells the user taking the mouse apart from the game moving the cursor.
///
/// Mabinogi moves the cursor itself once on some form changes, so a single
/// jump isn't the user. A cursor that keeps moving over several checks is.
#[derive(Clone, Debug, Default)]
pub struct CursorWatch {
    last_seen: Option<(i32, i32)>,
    moving: u32,
}

impl CursorWatch {
    /// Checks in a row with a moving cursor before stopping.
    pub const MOVING_CHECKS: u32 = 3;

    /// Chromabi put the cursor here.
    pub fn moved_to(&mut self, pos: (i32, i32)) {
        self.last_seen = Some(pos);
    }

    /// Feeds the current position; returns how far it moved since the last
    /// look if that wasn't Chromabi, and whether the user is taking the mouse.
    pub fn observe(&mut self, now: (i32, i32)) -> (Option<i32>, bool) {
        let jump = self
            .last_seen
            .map(|p| (now.0 - p.0).abs().max((now.1 - p.1).abs()))
            .filter(|&j| j > 3);
        self.moving = if jump.is_some() { self.moving + 1 } else { 0 };
        self.last_seen = Some(now);
        (jump, self.moving >= Self::MOVING_CHECKS)
    }
}

fn read_all(f: &Frame, p: PaletteRect) -> Option<[Rgb; 5]> {
    let r = ocr::read_results(f, p);
    if r.iter().all(Option::is_some) {
        Some(r.map(|x| x.unwrap().rgb))
    } else {
        None
    }
}

/// Palette pixels not covered by eyedropper drawings. Each drawing (tip,
/// body and magnifier box) spans roughly x-7..+30, y-30..+12 from the tip.
fn visible_mask(cursors: &[Cursor]) -> Vec<bool> {
    let n = PALETTE_SIZE as i32;
    let mut visible = vec![true; (n * n) as usize];
    for c in cursors {
        for dy in -30..=12 {
            for dx in -7..=30 {
                let (x, y) = (c.x + dx, c.y + dy);
                if (0..n).contains(&x) && (0..n).contains(&y) {
                    visible[(y * n + x) as usize] = false;
                }
            }
        }
    }
    visible
}

/// Is the clean pre-Pick palette the one shown during Pick Color?
fn same_palette(a: &[Rgb], b: &[Rgb], visible: &[bool], slack: u8) -> bool {
    let (mut same, mut total) = (0u32, 0u32);
    for i in (0..a.len()).step_by(7) {
        if visible[i] {
            total += 1;
            same += (a[i].max_channel_diff(b[i]) <= slack + 6) as u32;
        }
    }
    total > 0 && same * 100 >= total * 95
}

#[cfg(test)]
mod tests {
    use super::CursorWatch;

    #[test]
    fn game_moving_the_cursor_once_is_not_the_user() {
        let mut w = CursorWatch::default();
        w.moved_to((500, 500));
        assert_eq!(w.observe((500, 500)), (None, false));
        // The game moves the cursor after a click, then it stays put.
        assert_eq!(w.observe((380, 210)), (Some(290), false));
        assert_eq!(w.observe((380, 210)), (None, false));
        assert_eq!(w.observe((381, 211)), (None, false)); // jitter
                                                          // Our next move, clamped by the game: one jump again, still fine.
        w.moved_to((600, 600));
        assert!(!w.observe((590, 600)).1);
        assert!(!w.observe((590, 600)).1);
    }

    #[test]
    fn user_moving_the_mouse_stops_the_run() {
        let mut w = CursorWatch::default();
        w.moved_to((500, 500));
        assert!(!w.observe((510, 500)).1);
        assert!(!w.observe((525, 505)).1);
        assert!(w.observe((540, 512)).1);
    }
}
