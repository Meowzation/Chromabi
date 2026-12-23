//! A practice Dyeing Form in its own window, so Chromabi can be tried (and
//! tested end to end on Windows) without the game. It behaves like the real
//! form: Pick Color, eyedroppers that follow the mouse, live preview codes,
//! click to lock, Cancel for a new palette, and Start (which "dyes").

use chromabi::color::Rgb;
use chromabi::session::{buttons, Game};
use chromabi::sim::SimGame;
use eframe::egui;
use std::sync::{Arc, Mutex};

pub const TITLE: &str = "Chromabi Demo Form";

pub fn swatches() -> Vec<Rgb> {
    let mut v: Vec<Rgb> = (0..46u32)
        .map(|i| {
            Rgb::new(
                (i * 53 % 190) as u8 + 30,
                (i * 97 % 170) as u8 + 40,
                (i * 29 % 200) as u8 + 25,
            )
        })
        .collect();
    v.push(Rgb::new(255, 255, 255));
    v.push(Rgb::new(0xFB, 0xB1, 0xAD));
    v
}

pub struct Demo {
    pub sim: Arc<Mutex<SimGame>>,
    pub open: bool,

    texture: Option<egui::TextureHandle>,
    seed: u64,
}

impl Demo {
    pub fn new() -> Self {
        Self {
            sim: Arc::new(Mutex::new(SimGame::new(1, swatches()))),
            open: false,
            texture: None,
            seed: 1,
        }
    }

    pub fn reset(&mut self) {
        self.seed += 1;
        *self.sim.lock().unwrap() = SimGame::new(self.seed * 7919, swatches());
    }

    pub fn dyed(&self) -> Option<[Rgb; 5]> {
        self.sim.lock().unwrap().dyed
    }

    /// Draws the form. With `real_input`, the window's own mouse events drive
    /// it (that is how Windows input is tested); otherwise a run drives it.
    pub fn show(&mut self, ctx: &egui::Context, real_input: bool) {
        if !self.open {
            return;
        }
        let ppp = ctx.pixels_per_point();
        let sim = self.sim.clone();
        let (w, h) = {
            let f = sim.lock().unwrap().capture().unwrap();
            (f.width, f.height)
        };
        let texture = &mut self.texture;

        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("demo-form"),
            egui::ViewportBuilder::default()
                .with_title(TITLE)
                .with_inner_size([w as f32 / ppp, h as f32 / ppp])
                .with_resizable(false),
            |ui, _class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
                let ppp = ui.ctx().pixels_per_point();
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    let mut s = sim.lock().unwrap();
                    if real_input {
                        // Replay this frame's pointer events in order, using
                        // each event's own position.
                        let events = ui.input(|i| i.events.clone());
                        for e in events {
                            let px = |p: egui::Pos2| {
                                ((p.x * ppp).round() as i32, (p.y * ppp).round() as i32)
                            };
                            match e {
                                egui::Event::PointerMoved(p) => {
                                    let (x, y) = px(p);
                                    s.move_mouse(x, y);
                                }
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed: true,
                                    ..
                                } => {
                                    let (x, y) = px(pos);
                                    s.move_mouse(x, y);
                                    s.click(x, y);
                                }
                                _ => {}
                            }
                        }
                    }
                    let frame = s.capture().unwrap();
                    let labels = [
                        (
                            s.button_center(buttons::PICK_COLOR),
                            if s.is_locked() { "Start" } else { "Pick Color" },
                        ),
                        (s.button_center(buttons::CANCEL), "Cancel"),
                    ];
                    drop(s);
                    let image = egui::ColorImage::from_rgb(
                        [frame.width as usize, frame.height as usize],
                        &frame.to_rgb_bytes(),
                    );
                    let tex = texture.get_or_insert_with(|| {
                        ui.ctx().load_texture(
                            "demo-form",
                            image.clone(),
                            egui::TextureOptions::NEAREST,
                        )
                    });
                    tex.set(image, egui::TextureOptions::NEAREST);
                    let rect = egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(frame.width as f32 / ppp, frame.height as f32 / ppp),
                    );
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                    for ((x, y), text) in labels {
                        ui.painter().text(
                            egui::pos2(x as f32 / ppp, y as f32 / ppp),
                            egui::Align2::CENTER_CENTER,
                            text,
                            egui::FontId::proportional(12.),
                            egui::Color32::from_rgb(95, 53, 51),
                        );
                    }
                    ui.painter().text(
                        egui::pos2(12. / ppp, 12. / ppp),
                        egui::Align2::LEFT_TOP,
                        "Dyeing (demo)",
                        egui::FontId::proportional(14.),
                        egui::Color32::from_rgb(95, 53, 51),
                    );
                });
                ui.ctx().request_repaint();
            },
        );
        if close {
            self.open = false;
        }
    }
}
