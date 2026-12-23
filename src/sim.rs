//! A simulated Dyeing Form for testing the auto-find loop end to end.
//!
//! It renders frames the real detectors and OCR read: palette with border,
//! eyedropper crosshairs and magnifier boxes during Pick Color, and the
//! preview codes drawn with the game's glyphs. Behaviour follows Kiv's
//! recordings (see `plan.rs`).

use crate::color::Rgb;
use crate::detect::{layout, PALETTE_SIZE};
use crate::frame::Frame;
use crate::ocr::glyph_template;
use crate::plan::{wrap, Shape};
use crate::session::{buttons, Game};

const W: u32 = 480;
const H: u32 = 640;
const BG: Rgb = Rgb::new(239, 216, 216);
const TEXT: Rgb = Rgb::new(95, 53, 51);

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

pub struct SimGame {
    rng: Rng,
    /// Palette inner top-left in the frame.
    pub origin: (i32, i32),
    /// Colors the palette is built from (8x8 blocks).
    pub swatches: Vec<Rgb>,
    palette: Vec<Rgb>,
    pub mouse: (i32, i32),
    /// Middle eyedropper = mouse (palette coords) + this.
    pub mouse_offset: (i32, i32),
    picking: Option<Shape>,
    locked: Option<[Rgb; 5]>,
    /// Added to palette pixels in captures (HDR-like shift); text is unaffected.
    pub capture_shift: (i16, i16, i16),
    pub clicks: Vec<(i32, i32)>,
    pub palettes_rolled: u32,
    pub window_open: bool,
    /// Colors the item was dyed with, if Start was ever pressed.
    pub dyed: Option<[Rgb; 5]>,
    /// Cancel pressed while picking. Its real effect is unknown, so the
    /// simulator closes the window, and the loop must never do it.
    pub cancel_while_picking: u32,
    /// Simulated time: each capture takes `capture_ms`, plus `sleep_ms`.
    pub clock_ms: u64,
    pub capture_ms: u64,
    /// How long the drawn eyedroppers take to follow a mouse move.
    pub input_lag_ms: u64,
    /// How far the preview text lags behind the drawn eyedroppers.
    pub text_lag_ms: u64,
    /// How long the palette is missing after Pick Color or Cancel (redraw).
    pub blank_ms: u64,
    /// Every Nth Pick Color press is lost (game lag); 0 = never.
    pub drop_pick_every: u32,
    /// Pick Color presses received in Ready (including lost ones).
    pub pick_presses: u32,
    drawn_mouse: (i32, i32),
    moved_at: u64,
    texts: std::collections::VecDeque<(u64, Option<[Rgb; 5]>)>,
    blank_until: u64,
}

impl SimGame {
    pub fn new(seed: u64, swatches: Vec<Rgb>) -> Self {
        let mut g = Self {
            rng: Rng(seed | 1),
            origin: (150, 90),
            swatches,
            palette: Vec::new(),
            mouse: (0, 0),
            mouse_offset: (2, -1),
            picking: None,
            locked: None,
            capture_shift: (0, 0, 0),
            clicks: Vec::new(),
            palettes_rolled: 0,
            window_open: true,
            dyed: None,
            cancel_while_picking: 0,
            clock_ms: 0,
            capture_ms: 10,
            input_lag_ms: 0,
            text_lag_ms: 0,
            blank_ms: 0,
            drop_pick_every: 0,
            pick_presses: 0,
            drawn_mouse: (0, 0),
            moved_at: 0,
            texts: Default::default(),
            blank_until: 0,
        };
        g.roll_palette();
        g
    }

    fn roll_palette(&mut self) {
        let n = PALETTE_SIZE as usize;
        let blocks: Vec<Rgb> = (0..32 * 32)
            .map(|_| self.swatches[self.rng.next() as usize % self.swatches.len()])
            .collect();
        self.palette = (0..n * n)
            .map(|i| blocks[(i / n / 8) * 32 + (i % n) / 8])
            .collect();
        self.palettes_rolled += 1;
    }

    fn center(&self) -> (i32, i32) {
        self.center_at(self.mouse)
    }

    fn center_at(&self, mouse: (i32, i32)) -> (i32, i32) {
        (
            wrap(mouse.0 - self.origin.0 + self.mouse_offset.0),
            wrap(mouse.1 - self.origin.1 + self.mouse_offset.1),
        )
    }

    /// A realistic game: input lag, preview text lagging the eyedroppers,
    /// and the palette briefly missing after button presses.
    pub fn laggy(mut self) -> Self {
        self.input_lag_ms = 40;
        self.text_lag_ms = 60;
        self.blank_ms = 150;
        self.drop_pick_every = 3;
        self
    }

    fn sample(&self, (x, y): (i32, i32)) -> Rgb {
        let n = PALETTE_SIZE as i32;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            self.palette[(y * n + x) as usize]
        } else {
            Rgb::new(0, 0, 0) // border
        }
    }

    fn preview(&self) -> Option<[Rgb; 5]> {
        match (&self.picking, self.locked) {
            (Some(shape), _) => Some(shape.positions(self.center()).map(|p| self.sample(p))),
            (None, locked) => locked,
        }
    }

    fn random_shape(&mut self) -> Shape {
        let mut r = |sx: i32, sy: i32| (sx * self.rng.range(30, 50), sy * self.rng.range(30, 50));
        Shape {
            offsets: [(0, 0), r(-1, -1), r(1, -1), r(-1, 1), r(1, 1)],
        }
    }

    fn render(&self) -> Frame {
        let mut px = vec![BG; (W * H) as usize];
        let mut put = |x: i32, y: i32, c: Rgb| {
            if x >= 0 && y >= 0 && (x as u32) < W && (y as u32) < H {
                px[(y as u32 * W + x as u32) as usize] = c;
            }
        };
        let (ox, oy) = self.origin;
        let n = PALETTE_SIZE as i32;
        let shift = |v: u8, d: i16| (v as i16 + d).clamp(0, 255) as u8;
        for y in -1..=n {
            for x in -1..=n {
                let c = if x < 0 || y < 0 || x >= n || y >= n {
                    Rgb::new(0, 0, 0)
                } else {
                    let c = self.palette[(y * n + x) as usize];
                    let s = self.capture_shift;
                    Rgb::new(shift(c.r, s.0), shift(c.g, s.1), shift(c.b, s.2))
                };
                put(ox + x, oy + y, c);
            }
        }
        if let Some(shape) = &self.picking {
            let ink = Rgb::new(10, 5, 5);
            for (cx, cy) in shape.positions(self.center_at(self.drawn_mouse)) {
                let (cx, cy) = (ox + cx, oy + cy);
                for d in -2..=2 {
                    for (x, y) in [
                        (cx + d, cy - 2),
                        (cx + d, cy + 2),
                        (cx - 2, cy + d),
                        (cx + 2, cy + d),
                    ] {
                        put(x, y, ink);
                    }
                }
                for d in 3..=6 {
                    for (x, y) in [(cx, cy - d), (cx, cy + d), (cx - d, cy), (cx + d, cy)] {
                        put(x, y, ink);
                    }
                }
                // Magnifier box outline.
                for d in 0..22 {
                    for (x, y) in [
                        (cx + 7 + d, cy - 28),
                        (cx + 7 + d, cy - 7),
                        (cx + 7, cy - 28 + d),
                        (cx + 28, cy - 28 + d),
                    ] {
                        put(x, y, ink);
                    }
                }
            }
        }
        // Buttons (the demo window writes their labels on top).
        for (bx, by) in [buttons::PICK_COLOR, buttons::CANCEL] {
            let (bx, by) = (ox + bx, oy + by);
            for y in by - 13..=by + 13 {
                for x in bx - 36..=bx + 36 {
                    let edge = y == by - 13 || y == by + 13 || x == bx - 36 || x == bx + 36;
                    put(
                        x,
                        y,
                        if edge {
                            Rgb::new(200, 150, 150)
                        } else {
                            Rgb::new(246, 226, 226)
                        },
                    );
                }
            }
        }
        let mut frame = Frame::new(W, H, px);
        let text = self
            .texts
            .front()
            .map(|t| t.1)
            .unwrap_or_else(|| self.preview());
        if let Some(colors) = text {
            for (slot, c) in colors.iter().enumerate() {
                let x = ox as i64 + layout::RESULT_X[slot];
                let y = |i: usize| oy as i64 + layout::RESULT_LINE_Y[i];
                draw_text(&mut frame, x, y(0), &c.hex());
                draw_text(&mut frame, x, y(1), &format!("R: {}", c.r));
                draw_text(&mut frame, x, y(2), &format!("G: {}", c.g));
                draw_text(&mut frame, x, y(3), &format!("B: {}", c.b));
            }
        }
        frame
    }

    /// True when the left button reads "Start".
    pub fn is_locked(&self) -> bool {
        self.locked.is_some()
    }

    /// Screen position of a button in frame pixels.
    pub fn button_center(&self, b: (i32, i32)) -> (i32, i32) {
        (self.origin.0 + b.0, self.origin.1 + b.1)
    }

    /// Puts the form in Locked with the current palette, as if the user had
    /// already picked once.
    pub fn lock_now(&mut self) {
        self.picking = Some(self.random_shape());
        self.locked = self.preview();
        self.picking = None;
    }

    fn near(&self, (x, y): (i32, i32), button: (i32, i32)) -> bool {
        let (bx, by) = (self.origin.0 + button.0, self.origin.1 + button.1);
        (x - bx).abs() <= 30 && (y - by).abs() <= 12
    }
}

fn draw_text(frame: &mut Frame, x0: i64, y0: i64, text: &str) {
    let mut x = x0 + 1;
    for ch in text.chars() {
        if ch == ' ' {
            x += 3;
            continue;
        }
        let (w, ink) = glyph_template(ch).expect("glyph");
        for row in 0..layout::GLYPH_H as usize {
            for col in 0..w {
                let a = ink[row * w + col];
                let (px, py) = ((x + col as i64) as u32, (y0 + row as i64) as u32);
                let mix = |b: u8, t: u8| (b as f32 * (1.0 - a) + t as f32 * a).round() as u8;
                let bg = frame.get(px, py);
                frame.set(
                    px,
                    py,
                    Rgb::new(mix(bg.r, TEXT.r), mix(bg.g, TEXT.g), mix(bg.b, TEXT.b)),
                );
            }
        }
        x += w as i64 + 1;
    }
}

impl Game for SimGame {
    fn capture(&mut self) -> Result<Frame, String> {
        // Advance the simulated game by one frame.
        self.clock_ms += self.capture_ms;
        let now = self.clock_ms;
        if now >= self.moved_at + self.input_lag_ms {
            self.drawn_mouse = self.mouse;
        }
        // Preview text: what the drawn eyedroppers showed `text_lag_ms` ago
        // (locked text shows as soon as it locks).
        if self.picking.is_some() {
            let saved = self.mouse;
            self.mouse = self.drawn_mouse;
            let p = self.preview();
            self.mouse = saved;
            self.texts.push_back((now, p));
            while self.texts.len() > 1 && self.texts[1].0 + self.text_lag_ms <= now {
                self.texts.pop_front();
            }
        } else {
            self.texts.clear();
            self.texts.push_back((now, self.preview()));
        }
        if !self.window_open || now < self.blank_until {
            return Ok(Frame::new(W, H, vec![BG; (W * H) as usize]));
        }
        Ok(self.render())
    }

    fn move_mouse(&mut self, x: i32, y: i32) {
        if (x, y) != self.mouse {
            self.moved_at = self.clock_ms;
        }
        self.mouse = (x, y);
    }

    fn click(&mut self, x: i32, y: i32) {
        self.move_mouse(x, y);
        self.clicks.push((x, y));
        let n = PALETTE_SIZE as i32;
        let on_palette =
            (0..n).contains(&(x - self.origin.0)) && (0..n).contains(&(y - self.origin.1));
        let picking = self.picking.is_some();
        let locked = self.locked.is_some();
        if picking && on_palette {
            self.locked = self.preview();
            self.picking = None;
        } else if self.near((x, y), buttons::CANCEL) {
            if picking {
                self.cancel_while_picking += 1;
                self.window_open = false;
            } else if locked {
                self.locked = None;
                self.roll_palette();
                self.blank_until = self.clock_ms + self.blank_ms;
            }
        } else if self.near((x, y), buttons::PICK_COLOR) {
            if locked {
                self.dyed = self.locked; // this button is Start now
            } else if !picking {
                self.pick_presses += 1;
                if self.drop_pick_every > 0
                    && self.pick_presses.is_multiple_of(self.drop_pick_every)
                {
                    return; // lost to lag
                }
                self.picking = Some(self.random_shape());
                self.blank_until = self.clock_ms + self.blank_ms;
            }
        }
    }

    fn sleep_ms(&mut self, ms: u64) {
        self.clock_ms += ms;
    }
}
