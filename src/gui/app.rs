//! Chromabi window: target editor, run controls, favorites, history, settings.

use super::demo::{self, Demo};
use super::runner::{self, Run};
use super::theme::{self, pal, ACCENT};
use chromabi::color::Rgb;
use chromabi::hotkey::Hotkey;
use chromabi::session::Outcome;
use chromabi::store::{self, AppData, HistoryEntry};
use chromabi::target::{Target, Tolerance};
use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Default, Clone)]
pub struct Options {
    /// Run the demo end to end, write a JSON report here, then quit.
    pub e2e_report: Option<PathBuf>,
    /// Save screenshots of each tab here, then quit.
    pub capture_dir: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dye,
    Favorites,
    History,
    Settings,
}
const TABS: [(Tab, &str); 4] = [
    (Tab::Dye, "Dye"),
    (Tab::Favorites, "Favorites"),
    (Tab::History, "History"),
    (Tab::Settings, "Settings"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info,
    Good,
    Bad,
}

struct LastRun {
    results: Option<[Rgb; 5]>,
    matched: [bool; 5],
    message: String,
    tone: Tone,
}

#[cfg_attr(not(windows), allow(dead_code))]
struct Eyedropper {
    /// Ignore the click that started it until the button is released.
    armed: bool,
    color: Rgb,
    #[cfg(windows)]
    magnifier: Option<chromabi::win::Magnifier>,
}

pub struct App {
    data: AppData,
    path: PathBuf,
    save_due: Option<Instant>,
    tab: Tab,
    hex_input: String,
    picker: [u8; 3],
    run: Option<Run>,
    last: Option<LastRun>,
    notice: Option<(String, Tone, Option<Instant>)>,
    demo: Demo,
    eyedropper: Option<Eyedropper>,
    /// Hotkey presses, each with the window that was in front.
    hotkey: Option<Receiver<isize>>,
    choosing_hotkey: bool,
    elevated: bool,
    options: Options,
    started: Instant,
    e2e: E2e,
}

#[derive(Default)]
struct E2e {
    started_run: bool,
    finished: Option<(Instant, serde_json::Value)>,
    captured: Vec<String>,
}

pub fn install_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/Inter.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".into());
    // madye names are often Korean; Inter has no Hangul. Fall back to the
    // system's Korean font when present (Windows ships Malgun Gothic).
    for path in [
        "C:\\Windows\\Fonts\\malgun.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "Korean".into(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("Korean".into());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            style.text_styles = [
                (egui::TextStyle::Heading, egui::FontId::proportional(24.)),
                (egui::TextStyle::Body, egui::FontId::proportional(14.)),
                (egui::TextStyle::Button, egui::FontId::proportional(14.)),
                (egui::TextStyle::Small, egui::FontId::proportional(12.)),
                (egui::TextStyle::Monospace, egui::FontId::monospace(13.)),
            ]
            .into();
            style.spacing.item_spacing = egui::vec2(8., 8.);
            style.spacing.button_padding = egui::vec2(12., 6.);
            style.spacing.interact_size = egui::vec2(32., 30.);
            style.spacing.slider_width = 200.;
            // Scroll bars take their own space instead of floating over buttons.
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            style.spacing.scroll.bar_inner_margin = 6.;
            style.animation_time = 0.12;
            style.visuals.panel_fill = Color32::TRANSPARENT;
            theme::apply_visuals(&mut style.visuals, theme == egui::Theme::Light, ACCENT);
        });
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn ago(unix: u64) -> String {
    let s = now_unix().saturating_sub(unix);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// Payload while dragging a favorite: its index.
struct FavDrag(usize);

/// Six-dot grab handle at the start of a favorite row.
fn drag_handle(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(14., 28.), Sense::drag());
    let resp = resp.on_hover_cursor(egui::CursorIcon::Grab);
    let color = if active || resp.hovered() {
        pal().label
    } else {
        pal().label_3
    };
    for row in -1..=1 {
        for col in [-1., 1.] {
            let c = rect.center() + egui::vec2(col * 2.5, row as f32 * 5.);
            ui.painter().circle_filled(c, 1.5, color);
        }
    }
    resp
}

/// Moves `items[from]` so it ends up just before what was at index `to`
/// (`to == len` moves it to the end). Returns whether anything moved.
fn reorder<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to > items.len() || to == from || to == from + 1 {
        return false;
    }
    let item = items.remove(from);
    let to = if to > from { to - 1 } else { to };
    items.insert(to, item);
    true
}

/// "5 min ago" for recent finds, a date (UTC) for older ones.
fn when(unix: u64) -> String {
    if now_unix().saturating_sub(unix) < 7 * 86_400 {
        return ago(unix);
    }
    // Civil date from days since 1970-01-01.
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y}-{m:02}-{d:02}")
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

fn swatch(ui: &mut egui::Ui, c: Rgb, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    ui.painter().rect(
        rect,
        size * 0.22,
        c32(c),
        Stroke::new(1., theme::tint(40)),
        StrokeKind::Inside,
    );
    resp.on_hover_text(format!("{}  (R {} G {} B {})", c.hex(), c.r, c.g, c.b))
}

fn tolerance_text(t: &Tolerance) -> String {
    match t {
        Tolerance::MaxChannel(0) => "exact".into(),
        Tolerance::MaxChannel(e) => format!("error {e}"),
        Tolerance::DeltaE(e) => format!("ΔE {e:.1}"),
    }
}

/// A favorite's title and its color codes, hex and RGB, one line per color.
/// An unnamed single color has its hex as the title, so its line is RGB only.
fn favorite_text(t: &Target) -> (String, Vec<String>) {
    let rgb = |c: &Rgb| format!("RGB {}, {}, {}", c.r, c.g, c.b);
    let both = |c: &Rgb| format!("{} · {}", c.hex(), rgb(c));
    let named = !t.name.trim().is_empty();
    match t.colors.as_slice() {
        [c] if !named => (c.hex(), vec![rgb(c)]),
        many if !named => (
            format!("{} colors", many.len()),
            many.iter().map(both).collect(),
        ),
        all => (t.name.clone(), all.iter().map(both).collect()),
    }
}

fn target_summary(t: &Target) -> String {
    let req: Vec<String> = (0..5)
        .filter(|&i| t.required[i])
        .map(|i| (i + 1).to_string())
        .collect();
    let mut s = format!("{} of 5 · {}", t.matches, tolerance_text(&t.tolerance));
    if !req.is_empty() {
        s += &format!(" · slots {}", req.join(","));
    }
    s
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        install_theme(&cc.egui_ctx);
        let path = if options.e2e_report.is_some() || options.capture_dir.is_some() {
            std::env::temp_dir().join(format!("chromabi-smoke-{}.json", std::process::id()))
        } else {
            store::default_path()
        };
        let (data, warning) = store::load(&path);
        #[cfg(windows)]
        let hotkey = {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            chromabi::win::set_hotkey(Some(data.settings.hotkey));
            chromabi::win::spawn_hotkey(move |foreground| {
                let _ = tx.send(foreground);
                ctx.request_repaint();
            });
            Some(rx)
        };
        #[cfg(not(windows))]
        let hotkey = None;
        #[cfg(windows)]
        let elevated = chromabi::win::is_elevated();
        #[cfg(not(windows))]
        let elevated = true;
        let first = data.current.colors.first().copied().unwrap_or_default();
        let mut app = Self {
            data,
            path,
            save_due: None,
            tab: Tab::Dye,
            hex_input: String::new(),
            picker: [first.r, first.g, first.b],
            run: None,
            last: None,
            notice: warning.map(|w| (w, Tone::Bad, None)),
            demo: Demo::new(),
            eyedropper: None,
            hotkey,
            choosing_hotkey: false,
            elevated,
            options,
            started: Instant::now(),
            e2e: E2e::default(),
        };
        if let Some(r) = &app.options.e2e_report {
            app.demo.open = true;
            let _ = r;
            // CHROMABI_E2E_MATCHES=3 needs several palettes (exercises Cancel).
            let matches = std::env::var("CHROMABI_E2E_MATCHES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(2u8)
                .clamp(1, 5);
            app.data.current =
                Target::single(Rgb::new(255, 255, 255), matches, Tolerance::MaxChannel(0));
            // CHROMABI_E2E_NO_LOCK=1 runs without the mouse lock (control run).
            if std::env::var_os("CHROMABI_E2E_NO_LOCK").is_some() {
                app.data.settings.lock_mouse = false;
            }
            app.data.current.name = "End-to-end demo".into();
        }
        if app.options.capture_dir.is_some() {
            app.seed_capture_data();
            // CHROMABI_CAPTURE_LIGHT=1 captures light mode.
            app.data.settings.light_mode = std::env::var_os("CHROMABI_CAPTURE_LIGHT").is_some();
        }
        theme::set_light(&cc.egui_ctx, app.data.settings.light_mode);
        app
    }

    fn seed_capture_data(&mut self) {
        let mut pink = Target::single(Rgb::new(0xFB, 0xB1, 0xAD), 1, Tolerance::MaxChannel(0));
        pink.name = "Pink".into();
        let mut hair = Target::single(Rgb::new(0xFF, 0xC1, 0xB5), 1, Tolerance::MaxChannel(2));
        hair.name = "Hair Color".into();
        hair.colors.push(Rgb::new(0xFF, 0xC7, 0xBA));
        let mut white = Target::single(Rgb::new(255, 255, 255), 3, Tolerance::MaxChannel(0));
        white.required = [true, false, false, false, false];
        let mut skin = Target::single(Rgb::new(0xEC, 0xBD, 0xA4), 2, Tolerance::DeltaE(1.5));
        skin.name = "Skin Color".into();
        self.data.favorites = vec![white.clone(), pink, hair, skin];
        // Enough rows to need the scroll bar (it must not cover the buttons).
        for (i, hex) in [
            0x000000, 0xE6AAA7, 0x720000, 0x312E2D, 0x950013, 0xEBBB94, 0x88CCFF, 0x22AA55,
        ]
        .into_iter()
        .enumerate()
        {
            let c = Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
            let mut t = Target::single(c, 1, Tolerance::MaxChannel(0));
            if i == 6 {
                t.name = "하늘색".into();
            }
            self.data.favorites.push(t);
        }
        self.data.current = white;
        self.data.current.colors.push(Rgb::new(0xFA, 0xFA, 0xFA));
        let w = Rgb::new(255, 255, 255);
        self.data.history = vec![HistoryEntry {
            unix_time: now_unix() - 420,
            target: "#FFFFFF, #FAFAFA".into(),
            results: [
                Some(w),
                Some(w),
                Some(Rgb::new(0xE5, 0xD9, 0xAF)),
                Some(Rgb::new(0x7E, 0x75, 0x4A)),
                Some(w),
            ],
            matched: [true, true, false, false, true],
            attempts: 2,
            source: String::new(),
        }];
        self.last = Some(LastRun {
            results: Some([
                w,
                w,
                Rgb::new(0xE5, 0xD9, 0xAF),
                Rgb::new(0x7E, 0x75, 0x4A),
                w,
            ]),
            matched: [true, true, false, false, true],
            message: "Found on try 2. Colors are locked: press Start in the game to dye.".into(),
            tone: Tone::Good,
        });
    }

    fn changed(&mut self) {
        self.save_due = Some(Instant::now() + Duration::from_millis(600));
    }

    fn save_now(&mut self) {
        self.save_due = None;
        if let Err(e) = store::save(&self.path, &self.data) {
            self.notice = Some((format!("Couldn't save: {e}"), Tone::Bad, None));
        }
    }

    fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        self.notice = Some((
            text.into(),
            tone,
            Some(Instant::now() + Duration::from_secs(3)),
        ));
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn window_title(&self) -> String {
        if self.demo.open {
            demo::TITLE.into()
        } else {
            self.data.settings.window_title.clone()
        }
    }

    fn start(&mut self, ctx: &egui::Context, from_hotkey: bool) {
        if self.run.is_some() {
            return;
        }
        if let Err(e) = self.data.current.validate() {
            self.set_last(None, [false; 5], e, Tone::Bad);
            return;
        }
        let target = self.data.current.clone();
        // Always bring the game to the front, so the hotkey works from
        // Chromabi's own window too. Presses in other apps never get here.
        #[cfg(windows)]
        let started = {
            let _ = from_hotkey;
            runner::start_window(&self.window_title(), true, target, &self.data.settings, ctx)
        };
        #[cfg(not(windows))]
        let started = {
            let _ = from_hotkey;
            if self.demo.open {
                Ok(runner::start_sim(
                    self.demo.sim.clone(),
                    target,
                    &self.data.settings,
                    ctx,
                ))
            } else {
                Err(
                    "Auto-find needs Windows. Open the demo form in Settings to try it here."
                        .to_string(),
                )
            }
        };
        match started {
            Ok(run) => {
                self.run = Some(run);
                self.last = None;
            }
            Err(e) => self.set_last(None, [false; 5], e, Tone::Bad),
        }
    }

    fn stop(&mut self) {
        if let Some(run) = &self.run {
            run.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn set_last(
        &mut self,
        results: Option<[Rgb; 5]>,
        matched: [bool; 5],
        message: String,
        tone: Tone,
    ) {
        self.last = Some(LastRun {
            results,
            matched,
            message,
            tone,
        });
    }

    fn finish(&mut self, out: Outcome) {
        let Some(run) = self.run.take() else { return };
        let admin_hint = if self.elevated || self.demo.open {
            ""
        } else {
            " Chromabi isn't running as administrator, so its clicks may not reach the game."
        };
        match out {
            Outcome::Found {
                results,
                evaluation,
                attempts,
            } => {
                let message = format!(
                    "Found on try {attempts}. Colors are locked: press Start in the game to dye."
                );
                self.data.history.insert(
                    0,
                    HistoryEntry {
                        unix_time: now_unix(),
                        target: run.target.label(),
                        results: results.map(Some),
                        matched: evaluation.matched,
                        attempts,
                        source: String::new(),
                    },
                );
                self.data.history.truncate(store::HISTORY_LIMIT);
                self.changed();
                self.set_last(Some(results), evaluation.matched, message, Tone::Good);
            }
            Outcome::Stopped { attempts, reason } => self.set_last(
                run.preview,
                [false; 5],
                format!("{reason} ({attempts} tries)"),
                Tone::Info,
            ),
            Outcome::GaveUp { attempts } => self.set_last(
                run.preview,
                [false; 5],
                format!(
                    "Not found after {attempts} tries. Try a looser tolerance or fewer matches."
                ),
                Tone::Bad,
            ),
            Outcome::Error(e) => self.set_last(
                run.preview,
                [false; 5],
                format!("{e}{admin_hint}"),
                Tone::Bad,
            ),
        }
    }

    fn check_palette(&mut self, ctx: &egui::Context) {
        let slack = runner::slack(&self.data.settings);
        let frame = self.capture_once(ctx);
        let msg = match frame {
            Err(e) => (e, Tone::Bad),
            Ok(f) => match chromabi::detect::find_palette(&f) {
                None => (
                    "Dye window not found. Open the Dyeing Form first.".into(),
                    Tone::Bad,
                ),
                Some(p) => {
                    let pal = chromabi::detect::extract_palette(&f, p);
                    let n = chromabi::plan::palette_matches(&pal, &self.data.current, slack);
                    let hedge = if self.data.settings.hdr {
                        " (HDR: approximate)"
                    } else {
                        ""
                    };
                    if n == 0 {
                        (
                            format!("Not in this palette{hedge}. Cancel for a new one."),
                            Tone::Info,
                        )
                    } else {
                        (
                            format!("In this palette: {n} matching pixels{hedge}."),
                            Tone::Good,
                        )
                    }
                }
            },
        };
        self.set_last(None, [false; 5], msg.0, msg.1);
    }

    fn capture_once(&mut self, _ctx: &egui::Context) -> Result<chromabi::Frame, String> {
        if self.demo.open {
            use chromabi::session::Game;
            return self.demo.sim.lock().unwrap().capture();
        }
        #[cfg(windows)]
        {
            use chromabi::session::Game;
            let title = self.window_title();
            let hwnd = chromabi::win::find_window(&title).ok_or_else(|| {
                format!("Couldn't find the \"{title}\" window. Is the game running?")
            })?;
            if !chromabi::win::focus_window(hwnd) {
                return Err("Couldn't bring the game to the front to look at it.".into());
            }
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut g = chromabi::win::WinGame::new(hwnd, 30, stop, Box::new(|_| {}));
            g.capture()
        }
        #[cfg(not(windows))]
        Err("Palette check needs Windows (or the demo form).".into())
    }

    // ---------- UI ----------

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Chromabi")
                    .size(24.)
                    .strong()
                    .color(pal().label),
            );
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(12.)
                    .color(pal().label_3),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, color) = match (&self.run, &self.last) {
                    (Some(r), _) => (
                        format!("Searching · try {}", r.attempts.max(1)),
                        pal().accent_text,
                    ),
                    (None, Some(l)) if l.tone == Tone::Good => ("Found".into(), pal().good),
                    (None, Some(l)) if l.tone == Tone::Bad => {
                        ("Needs attention".into(), pal().warn)
                    }
                    _ if self.demo.open => ("Demo form open".into(), pal().label_2),
                    _ => ("Ready".into(), pal().label_2),
                };
                pill(ui, &text, color);
            });
        });
    }

    fn admin_banner(&mut self, ui: &mut egui::Ui) {
        if self.elevated || self.demo.open {
            return;
        }
        theme::card(ui, "Run as administrator", |ui| {
            ui.label(
                RichText::new(
                    "Mabinogi runs as administrator, so Windows blocks clicks from programs that don't. \
                     Restart Chromabi as administrator before searching.",
                )
                .color(pal().label_2),
            );
            #[cfg(windows)]
            if theme::primary_button(ui, ACCENT, "Restart as administrator").clicked() {
                self.save_now();
                if chromabi::win::relaunch_as_admin() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
    }

    fn dye_tab(&mut self, ui: &mut egui::Ui) {
        let running = self.run.is_some();
        let mut changed = false;
        theme::card(ui, "Target", |ui| {
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").color(pal().label_2));
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.data.current.name)
                                .hint_text("optional")
                                .desired_width(220.),
                        )
                        .changed();
                });
                ui.add_space(2.);
                ui.label(RichText::new("Accepted colors").color(pal().label_2))
                    .on_hover_text("Any of these colors counts as a match.");
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    let only = self.data.current.colors.len() == 1;
                    for (i, c) in self.data.current.colors.iter().enumerate() {
                        chip(ui, *c, !only, || remove = Some(i));
                    }
                });
                if let Some(i) = remove {
                    self.data.current.colors.remove(i);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.hex_input)
                            .hint_text("#FFFFFF or 255,255,255")
                            .desired_width(170.),
                    );
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.color_edit_button_srgb(&mut self.picker).changed() {
                        self.hex_input = Rgb::new(self.picker[0], self.picker[1], self.picker[2]).hex();
                    }
                    if ui.button("Add").clicked() || enter {
                        match parse_color(&self.hex_input) {
                            Some(c) if self.data.current.colors.contains(&c) => {
                                self.toast(format!("{} is already in the list.", c.hex()), Tone::Info)
                            }
                            Some(c) => {
                                self.data.current.colors.push(c);
                                self.hex_input.clear();
                                changed = true;
                            }
                            None => self.toast("Type a color like #FBB1AD or 251,177,173.", Tone::Bad),
                        }
                    }
                    #[cfg(windows)]
                    if ui
                        .button("Eyedropper")
                        .on_hover_text("Click anywhere on screen to take that color. Esc cancels.")
                        .clicked()
                    {
                        chromabi::win::esc_pressed(); // forget earlier presses
                        self.eyedropper = Some(Eyedropper {
                            armed: false,
                            color: Rgb::default(),
                            magnifier: chromabi::win::Magnifier::start(
                                ui.ctx().pixels_per_point(),
                            ),
                        });
                    }
                });
                if let Some(e) = &self.eyedropper {
                    ui.horizontal(|ui| {
                        swatch(ui, e.color, 22.);
                        ui.label(
                            RichText::new(format!("{}  ·  click to take it, Esc to cancel", e.color.hex()))
                                .color(pal().accent_text),
                        );
                    });
                    if self.data.settings.hdr {
                        ui.label(
                            RichText::new("HDR is on: screen colors are shifted. Typing the code is more accurate.")
                                .size(12.)
                                .color(pal().warn),
                        );
                    }
                }
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Matches needed").color(pal().label_2))
                        .on_hover_text("How many of the 5 preview slots must be an accepted color.");
                    if let Some(i) = theme::segmented(
                        ui,
                        "matches",
                        self.data.current.matches.clamp(1, 5) as usize - 1,
                        &["1", "2", "3", "4", "5"],
                    ) {
                        self.data.current.matches = i as u8 + 1;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Must match").color(pal().label_2)).on_hover_text(
                        "Slots that must be an accepted color. Slot 1 is the middle eyedropper, \
                         2 and 3 the upper ones, 4 and 5 the lower ones (the preview order).",
                    );
                    for i in 0..5 {
                        let on = self.data.current.required[i];
                        if ui
                            .add(egui::Button::selectable(on, format!("Slot {}", i + 1)))
                            .clicked()
                        {
                            self.data.current.required[i] = !on;
                            changed = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tolerance").color(pal().label_2));
                    let mode = matches!(self.data.current.tolerance, Tolerance::DeltaE(_)) as usize;
                    if let Some(m) = theme::segmented(ui, "tol", mode, &["RGB error", "ΔE (perceptual)"]) {
                        if m != mode {
                            self.data.current.tolerance = if m == 0 {
                                Tolerance::MaxChannel(0)
                            } else {
                                Tolerance::DeltaE(1.0)
                            };
                            changed = true;
                        }
                    }
                });
                match &mut self.data.current.tolerance {
                    Tolerance::MaxChannel(e) => {
                        changed |= ui
                            .add(egui::Slider::new(e, 0..=40).text("max difference per R/G/B"))
                            .changed();
                        ui.label(
                            RichText::new("0 = exact. Same as madye's error setting.")
                                .size(12.)
                                .color(pal().label_3),
                        );
                    }
                    Tolerance::DeltaE(e) => {
                        changed |= ui
                            .add(egui::Slider::new(e, 0.0..=10.0).step_by(0.1).text("ΔE"))
                            .changed();
                        ui.label(
                            RichText::new("How different it looks: ~1 barely visible · 2–3 close · 5+ clearly different.")
                                .size(12.)
                                .color(pal().label_3),
                        );
                    }
                }
            });
        });
        if changed {
            self.changed();
        }
        self.run_card(ui);
    }

    fn run_card(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let hotkey = self.data.settings.hotkey;
        theme::card(ui, "Search", |ui| {
            ui.horizontal(|ui| {
                if self.run.is_some() {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("Stop   {hotkey} / Esc")).color(pal().label),
                            )
                            .fill(theme::with_alpha(theme::RED, 0.55)),
                        )
                        .clicked()
                    {
                        self.stop();
                    }
                } else {
                    if theme::primary_button(ui, ACCENT, &format!("Start   {hotkey}")).clicked() {
                        self.start(&ctx, false);
                    }
                    if ui
                        .button("Check palette")
                        .on_hover_text("Is the color in the palette shown right now?")
                        .clicked()
                    {
                        self.check_palette(&ctx);
                    }
                    if ui.button("Save to favorites").clicked() {
                        let t = self.data.current.clone();
                        if self.data.favorites.contains(&t) {
                            self.toast("Already in favorites.", Tone::Info);
                        } else {
                            self.data.favorites.push(t);
                            self.changed();
                            self.toast("Saved to favorites.", Tone::Good);
                        }
                    }
                }
            });
            let (results, matched) = match (&self.run, &self.last) {
                (Some(r), _) => (r.preview, [false; 5]),
                (None, Some(l)) => (l.results, l.matched),
                _ => (None, [false; 5]),
            };
            if let Some(results) = results {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    for i in 0..5 {
                        ui.vertical(|ui| {
                            ui.set_width(84.);
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(76., 34.), Sense::hover());
                            let stroke = if matched[i] {
                                Stroke::new(2., pal().good)
                            } else {
                                Stroke::new(1., theme::tint(36))
                            };
                            ui.painter().rect(
                                rect,
                                8.,
                                c32(results[i]),
                                stroke,
                                StrokeKind::Inside,
                            );
                            let mark = if matched[i] { "✔ " } else { "" };
                            ui.label(
                                RichText::new(format!("{mark}{}", results[i].hex()))
                                    .size(12.)
                                    .color(if matched[i] {
                                        pal().good
                                    } else {
                                        pal().label_2
                                    }),
                            );
                        });
                    }
                });
            }
            if let Some(l) = &self.last {
                let color = match l.tone {
                    Tone::Good => pal().good,
                    Tone::Bad => pal().warn,
                    Tone::Info => pal().label_2,
                };
                ui.label(RichText::new(&l.message).color(color));
            } else if self.run.is_none() {
                ui.label(
                    RichText::new(format!(
                        "Open the Dyeing Form and select a part, then press {hotkey} in the game. \
                         Chromabi stops with the colors locked; you press Start. \
                         Press it again, or Esc, to stop.",
                    ))
                    .color(pal().label_3),
                );
            }
        });
    }

    fn favorites_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, "Favorites", |ui| {
            #[cfg(windows)]
            if ui.button("Import from madye…").clicked() {
                if let Some(p) = chromabi::win::pick_ini_file() {
                    self.import_madye(&p);
                }
            }
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Brings in favorites and history. You can also drop a file from madye's \
                         personal folder here.",
                    )
                    .size(12.)
                    .color(pal().label_3),
                )
                .wrap(),
            );
            if self.data.favorites.is_empty() {
                ui.label(
                    RichText::new("No favorites yet. Use “Save to favorites” on the Dye tab.")
                        .color(pal().label_3),
                );
                return;
            }
            ui.label(
                RichText::new("Drag the dots on the left to reorder.")
                    .size(12.)
                    .color(pal().label_3),
            );
            let mut use_i = None;
            let mut add_i = None;
            let mut del_i = None;
            // (from, to): move favorite `from` so it lands before index `to`.
            let mut moved: Option<(usize, usize)> = None;
            let dragging = egui::DragAndDrop::payload::<FavDrag>(ui.ctx()).map(|p| p.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                // Fill what the window has left; short lists shrink.
                .max_height((ui.available_height() - 2.).max(80.))
                .show(ui, |ui| {
                    let mut gap_y = None;
                    for (i, t) in self.data.favorites.iter().enumerate() {
                        let row = ui.horizontal(|ui| {
                            let handle = drag_handle(ui, dragging == Some(i));
                            if handle.drag_started() {
                                handle.dnd_set_drag_payload(FavDrag(i));
                            }
                            for c in t.colors.iter().take(4) {
                                swatch(ui, *c, 22.);
                            }
                            if t.colors.len() > 4 {
                                ui.label(
                                    RichText::new(format!("+{}", t.colors.len() - 4))
                                        .color(pal().label_3),
                                );
                            }
                            ui.vertical(|ui| {
                                let (title, codes) = favorite_text(t);
                                ui.label(RichText::new(title).color(pal().label));
                                for line in codes.iter().take(4) {
                                    ui.label(RichText::new(line).size(12.).color(pal().label_2));
                                }
                                if codes.len() > 4 {
                                    ui.label(
                                        RichText::new(format!(
                                            "+{} more (hover to see)",
                                            codes.len() - 4
                                        ))
                                        .size(12.)
                                        .color(pal().label_3),
                                    )
                                    .on_hover_text(codes[4..].join("\n"));
                                }
                                ui.label(
                                    RichText::new(target_summary(t))
                                        .size(12.)
                                        .color(pal().label_3),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Delete").clicked() {
                                        del_i = Some(i);
                                    }
                                    if ui
                                        .small_button("Use")
                                        .on_hover_text(
                                            "Search for this instead of the current target.",
                                        )
                                        .clicked()
                                    {
                                        use_i = Some(i);
                                    }
                                    if ui
                                        .small_button("Add")
                                        .on_hover_text(
                                            "Also accept this color in the current search.",
                                        )
                                        .clicked()
                                    {
                                        add_i = Some(i);
                                    }
                                },
                            );
                        });
                        let rect = row.response.rect;
                        if dragging == Some(i) {
                            ui.painter()
                                .rect_filled(rect.expand(3.), 6., theme::tint(8));
                        }
                        // Drop target: the upper half of a row drops before
                        // it, the lower half after it.
                        if let (Some(_), Some(p)) = (dragging, ui.ctx().pointer_hover_pos()) {
                            let band = rect.expand2(egui::vec2(0., 6.));
                            if band.y_range().contains(p.y) {
                                let before = p.y < rect.center().y;
                                let to = if before { i } else { i + 1 };
                                gap_y = Some((
                                    to,
                                    if before {
                                        rect.top() - 5.
                                    } else {
                                        rect.bottom() + 5.
                                    },
                                ));
                                if ui.input(|inp| inp.pointer.any_released()) {
                                    if let Some(from) = dragging {
                                        moved = Some((from, to));
                                    }
                                }
                            }
                        }
                        ui.separator();
                    }
                    if let Some((_, y)) = gap_y {
                        let r = ui.min_rect();
                        ui.painter().line_segment(
                            [egui::pos2(r.left(), y), egui::pos2(r.right(), y)],
                            Stroke::new(2., theme::ACCENT),
                        );
                    }
                    // Scroll while dragging near the top or bottom edge.
                    if let (Some(_), Some(p)) = (dragging, ui.ctx().pointer_hover_pos()) {
                        let clip = ui.clip_rect();
                        if p.y < clip.top() + 24. {
                            ui.scroll_with_delta(egui::vec2(0., 8.));
                            ui.ctx().request_repaint();
                        } else if p.y > clip.bottom() - 24. {
                            ui.scroll_with_delta(egui::vec2(0., -8.));
                            ui.ctx().request_repaint();
                        }
                    }
                });
            if dragging.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if ui.input(|inp| inp.pointer.any_released()) {
                    egui::DragAndDrop::clear_payload(ui.ctx());
                }
            }
            if let Some((from, to)) = moved {
                if reorder(&mut self.data.favorites, from, to) {
                    self.changed();
                }
            }
            if let Some(i) = use_i {
                self.data.current = self.data.favorites[i].clone();
                self.tab = Tab::Dye;
                self.changed();
            }
            if let Some(i) = add_i {
                let added = self.data.current.add_colors(&self.data.favorites[i].colors);
                let n = self.data.current.colors.len();
                if added == 0 {
                    self.toast("Already in your target.", Tone::Info);
                } else {
                    self.changed();
                    self.toast(format!("Added. Now looking for {n} colors."), Tone::Good);
                }
            }
            if let Some(i) = del_i {
                self.data.favorites.remove(i);
                self.changed();
            }
        });
    }

    /// Imports madye's favorites and history from the chosen file's folder
    /// (`favorites.ini` and/or `history.db`). Never writes to madye's files.
    fn import_madye(&mut self, path: &std::path::Path) {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
        };
        let mut parts = Vec::new();
        let mut errors = Vec::new();
        let ini = dir.join("favorites.ini");
        if ini.exists() {
            match std::fs::read(&ini) {
                Ok(bytes) => {
                    let r = chromabi::madye::parse_favorites(&String::from_utf8_lossy(&bytes));
                    let n = r.targets.len();
                    let added = store::merge_favorites(&mut self.data.favorites, r.targets);
                    parts.push(format!("{added} of {n} favorites"));
                }
                Err(e) => errors.push(format!("favorites.ini: {e}")),
            }
        }
        let db = dir.join("history.db");
        if db.exists() {
            match chromabi::madye::read_history_db(&db) {
                Ok(rows) => {
                    let entries = chromabi::madye::history_entries(&rows, &self.data.favorites);
                    let n = entries.len();
                    let added = store::merge_history(&mut self.data.history, entries);
                    parts.push(format!("{added} of {n} history finds"));
                }
                Err(e) => errors.push(format!("history.db: {e}")),
            }
        }
        if parts.is_empty() && errors.is_empty() {
            self.toast(
                "No madye data there. Pick a file in madye's personal folder.",
                Tone::Bad,
            );
            return;
        }
        self.changed();
        let mut msg = if parts.is_empty() {
            String::new()
        } else {
            format!("Imported {} from madye.", parts.join(" and "))
        };
        if !errors.is_empty() {
            msg = format!("{msg} Couldn't read {}.", errors.join("; "))
                .trim()
                .to_string();
        }
        self.toast(
            msg,
            if errors.is_empty() {
                Tone::Good
            } else {
                Tone::Bad
            },
        );
    }

    fn history_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, "History", |ui| {
            if self.data.history.is_empty() {
                ui.label(RichText::new("Finds show up here.").color(pal().label_3));
                return;
            }
            let mut clear = false;
            ui.horizontal(|ui| {
                let n = self.data.history.len();
                ui.label(
                    RichText::new(format!("{n} find{}", if n == 1 { "" } else { "s" }))
                        .color(pal().label_2),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    clear = ui.small_button("Clear").clicked();
                });
            });
            let row_h = 44.;
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                // Fill what the window has left; short lists shrink.
                .max_height((ui.available_height() - 2.).max(80.))
                .show_rows(ui, row_h, self.data.history.len(), |ui, range| {
                    for h in &self.data.history[range] {
                        ui.allocate_ui(egui::vec2(ui.available_width(), row_h), |ui| {
                            ui.horizontal(|ui| {
                                for i in 0..5 {
                                    match h.results[i] {
                                        Some(c) => {
                                            let r = swatch(ui, c, 20.);
                                            if h.matched[i] {
                                                ui.painter().circle_filled(
                                                    r.rect.right_bottom() - egui::vec2(3., 3.),
                                                    3.5,
                                                    pal().good,
                                                );
                                            }
                                        }
                                        None => {
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(20., 20.),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_stroke(
                                                rect,
                                                4.,
                                                Stroke::new(1., theme::tint(30)),
                                                StrokeKind::Inside,
                                            );
                                        }
                                    }
                                }
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&h.target).color(pal().label));
                                    let how = if h.source == "madye" {
                                        "from madye".to_string()
                                    } else {
                                        format!("{} tries", h.attempts)
                                    };
                                    ui.label(
                                        RichText::new(format!("{} · {how}", when(h.unix_time)))
                                            .size(12.)
                                            .color(pal().label_3),
                                    );
                                });
                            });
                        });
                    }
                });
            if clear {
                self.data.history.clear();
                self.changed();
            }
        });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        theme::card(ui, "Appearance", |ui| {
            if theme::switch(ui, &mut self.data.settings.light_mode, "Light mode").changed() {
                theme::set_light(ui.ctx(), self.data.settings.light_mode);
                changed = true;
            }
        });
        theme::card(ui, "Capture", |ui| {
            changed |= theme::switch(
                ui,
                &mut self.data.settings.hdr,
                "My monitor uses Windows HDR",
            )
            .changed();
            ui.label(
                RichText::new(
                    "With HDR on, screenshots of the palette are a few shades off. Chromabi then aims with \
                     some slack and checks the game's printed codes before locking.",
                )
                .size(12.)
                .color(pal().label_3),
            );
        });
        theme::card(ui, "Game", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Window title").color(pal().label_2));
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.data.settings.window_title)
                            .desired_width(180.),
                    )
                    .changed();
            });
            #[cfg(windows)]
            {
                let hotkey = self.data.settings.hotkey;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Start/stop key").color(pal().label_2));
                    let text = if self.choosing_hotkey {
                        "Press a key… (Esc cancels)".to_string()
                    } else {
                        hotkey.to_string()
                    };
                    ui.add_enabled_ui(self.run.is_none(), |ui| {
                        if ui
                            .button(text)
                            .on_hover_text("Click, then press the key you want.")
                            .clicked()
                        {
                            self.choosing_hotkey = !self.choosing_hotkey;
                        }
                        if hotkey != Hotkey::default() && ui.button("Reset").clicked() {
                            self.data.settings.hotkey = Hotkey::default();
                            self.choosing_hotkey = false;
                            changed = true;
                        }
                    });
                });
            }
            changed |= ui
                .add(
                    egui::Slider::new(&mut self.data.settings.click_hold_ms, 10..=200)
                        .text("ms click hold"),
                )
                .on_hover_text("Mabinogi ignores instant clicks; the button is held this long.")
                .changed();
            changed |= theme::switch(
                ui,
                &mut self.data.settings.lock_mouse,
                "Lock the mouse while searching",
            )
            .changed();
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Your mouse is ignored until the search ends, so it can't knock the aim \
                         off. Press Esc or {} to stop.",
                        self.data.settings.hotkey
                    ))
                    .size(12.)
                    .color(pal().label_3),
                )
                .wrap(),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("Give up after").color(pal().label_2));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut self.data.settings.max_attempts)
                            .range(1..=100_000),
                    )
                    .changed();
                ui.label(RichText::new("tries").color(pal().label_2));
            });
        });
        theme::card(ui, "Try it without the game", |ui| {
            ui.label(
                RichText::new(
                    "Opens a practice Dyeing Form. While it's open, Start searches there instead of in Mabinogi.",
                )
                .color(pal().label_2),
            );
            ui.horizontal(|ui| {
                if self.demo.open {
                    if ui.button("Close demo form").clicked() {
                        self.demo.open = false;
                    }
                    if ui.button("New palette").clicked() {
                        self.demo.reset();
                    }
                } else if ui.button("Open demo form").clicked() {
                    self.demo.open = true;
                }
            });
            if let Some(d) = self.demo.dyed() {
                ui.label(
                    RichText::new(format!(
                        "Demo dyed with {}",
                        d.iter().map(|c| c.hex()).collect::<Vec<_>>().join(" ")
                    ))
                    .size(12.)
                    .color(pal().label_3),
                );
            }
        });
        theme::card(ui, "Saved data", |ui| {
            let dir = self.path.parent().unwrap_or(&self.path).to_path_buf();
            let small = |text: String| RichText::new(text).size(12.).color(pal().label_3);
            ui.add(
                egui::Label::new(small(format!(
                    "Settings, favorites and history are saved in {}",
                    dir.display()
                )))
                .wrap(),
            );
            #[cfg(windows)]
            if ui.button("Open data folder").clicked() {
                let _ = std::fs::create_dir_all(&dir);
                if !chromabi::win::open_folder(&dir) {
                    self.toast("Couldn't open the folder.", Tone::Bad);
                }
            }
            ui.add(
                egui::Label::new(small(
                    "To delete everything: open the folder, close Chromabi, then delete the \
                     Chromabi folder. Deleting only the exe leaves this data behind."
                        .into(),
                ))
                .wrap(),
            );
        });
        theme::card(ui, "About", |ui| {
            ui.label(
                RichText::new(
                    "Chromabi moves your mouse and clicks inside the game, like madye. Use at your own risk.",
                )
                .size(12.)
                .color(pal().label_3),
            );
        });
        if changed {
            self.changed();
        }
    }

    fn notice(&mut self, ui: &mut egui::Ui) {
        if let Some((_, _, Some(until))) = &self.notice {
            if Instant::now() >= *until {
                self.notice = None;
            }
        }
        let Some((text, tone, until)) = self.notice.clone() else {
            return;
        };
        let color = match tone {
            Tone::Good => pal().good,
            Tone::Bad => pal().warn,
            Tone::Info => pal().label_2,
        };
        egui::Area::new(egui::Id::new("notice"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0., -14.])
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(pal().window)
                    .stroke(Stroke::new(1., theme::tint(30)))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(text).color(color));
                            if until.is_none() && ui.small_button("×").clicked() {
                                self.notice = None;
                            }
                        });
                    });
            });
    }

    #[cfg(windows)]
    fn hotkey_tick(&mut self, ctx: &egui::Context) {
        if self.choosing_hotkey {
            if self.tab != Tab::Settings || self.run.is_some() || !ctx.input(|i| i.focused) {
                self.choosing_hotkey = false;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.choosing_hotkey = false;
            } else if let Some(h) = chromabi::win::held_hotkey() {
                self.data.settings.hotkey = h;
                self.choosing_hotkey = false;
                self.changed();
            }
            ctx.request_repaint_after(Duration::from_millis(15));
        }
        let active = (!self.choosing_hotkey).then_some(self.data.settings.hotkey);
        chromabi::win::set_hotkey(active);
    }

    fn eyedropper_tick(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        if let Some(e) = &mut self.eyedropper {
            let (color, down) = chromabi::win::screen_pixel_at_cursor();
            // Chromabi usually has the keyboard; the other check covers when
            // it doesn't.
            let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                | chromabi::win::esc_pressed();
            e.color = color;
            if let Some(m) = &e.magnifier {
                m.update();
            }
            if esc {
                self.eyedropper = None;
            } else if !e.armed {
                e.armed = !down;
            } else if down {
                let c = e.color;
                self.eyedropper = None;
                self.picker = [c.r, c.g, c.b];
                self.hex_input = c.hex();
            }
            ctx.request_repaint_after(Duration::from_millis(15));
        }
        #[cfg(not(windows))]
        let _ = ctx;
    }

    fn e2e_tick(&mut self, ctx: &egui::Context) {
        let Some(report) = self.options.e2e_report.clone() else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(30));
        let t = self.started.elapsed().as_secs_f32();
        if !self.e2e.started_run && t > 2.0 {
            self.e2e.started_run = true;
            self.start(ctx, false);
            if self.run.is_none() {
                let msg = self
                    .last
                    .as_ref()
                    .map(|l| l.message.clone())
                    .unwrap_or_default();
                self.e2e.finished = Some((
                    Instant::now(),
                    serde_json::json!({"outcome":"start-failed","message":msg}),
                ));
            }
        }
        if self.e2e.finished.is_none() && self.e2e.started_run && self.run.is_none() {
            let sim = self.demo.sim.lock().unwrap();
            let l = self.last.as_ref();
            self.e2e.finished = Some((
                Instant::now(),
                serde_json::json!({
                    "outcome": match l.map(|l| l.tone) { Some(Tone::Good) => "found", _ => "not-found" },
                    "message": l.map(|l| l.message.clone()),
                    "results": l.and_then(|l| l.results).map(|r| r.iter().map(|c| c.hex()).collect::<Vec<_>>()),
                    "matched": l.map(|l| l.matched),
                    "dyed": sim.dyed.is_some(),
                    "cancelWhilePicking": sim.cancel_while_picking,
                    "palettesRolled": sim.palettes_rolled,
                    "clicks": sim.clicks.len(),
                    "clickLog": sim.clicks.iter().map(|c| [c.0, c.1]).collect::<Vec<_>>(),
                    "pickColorAt": sim.button_center(chromabi::session::buttons::PICK_COLOR),
                    "simMouse": sim.mouse,
                    "screen": screen_debug(),
                    "elevated": self.elevated,
                    "pixelsPerPoint": ctx.pixels_per_point(),
                    "seconds": t,
                }),
            ));
            drop(sim);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            if let Some(dir) = report.parent() {
                self.e2e.captured.extend(save_demo_images(&self.demo, dir));
            }
        }
        if self.e2e.finished.is_none() && t > 120.0 {
            self.stop();
            self.e2e.finished = Some((Instant::now(), serde_json::json!({"outcome":"timeout"})));
        }
        if let Some((at, json)) = &self.e2e.finished {
            if at.elapsed() > Duration::from_millis(1500) {
                let mut json = json.clone();
                json["screenshots"] = serde_json::json!(self.e2e.captured);
                let _ = std::fs::write(&report, serde_json::to_vec_pretty(&json).unwrap());
                std::process::exit(0);
            }
        }
    }

    fn capture_tick(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.options.capture_dir.clone() else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(30));
        let t = self.started.elapsed().as_secs_f32();
        let step = (t / 1.2) as usize;
        let plan = [Tab::Dye, Tab::Favorites, Tab::History, Tab::Settings];
        if step < plan.len() {
            self.tab = plan[step];
            let label = TABS
                .iter()
                .find(|(x, _)| *x == plan[step])
                .unwrap()
                .1
                .to_lowercase();
            let frac = t / 1.2 - step as f32;
            if frac > 0.6 && !self.e2e.captured.contains(&label) {
                self.e2e.captured.push(label.clone());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    label,
                )));
            }
        } else if t > 1.2 * plan.len() as f32 + 1.0 {
            std::process::exit(0);
        }
        save_screenshots(ctx, &dir, "tab");
    }
}

fn save_screenshots(ctx: &egui::Context, dir: &std::path::Path, fallback: &str) -> Vec<String> {
    let mut saved = Vec::new();
    ctx.input(|input| {
        for event in &input.events {
            if let egui::Event::Screenshot {
                viewport_id,
                image,
                user_data,
            } = event
            {
                let name = user_data
                    .data
                    .as_ref()
                    .and_then(|d| d.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| {
                        if *viewport_id == egui::ViewportId::ROOT {
                            fallback.to_string()
                        } else {
                            "demo".to_string()
                        }
                    });
                let path = dir.join(format!("{name}.png"));
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                if image::save_buffer(
                    &path,
                    &pixels,
                    image.size[0] as u32,
                    image.size[1] as u32,
                    image::ColorType::Rgba8,
                )
                .is_ok()
                {
                    saved.push(path.display().to_string());
                }
            }
        }
    });
    saved
}

fn screen_debug() -> serde_json::Value {
    #[cfg(windows)]
    {
        let origin = chromabi::win::find_window(demo::TITLE).map(chromabi::win::client_origin);
        serde_json::json!({
            "cursor": chromabi::win::cursor_pos(),
            "demoClientOrigin": origin,
        })
    }
    #[cfg(not(windows))]
    serde_json::Value::Null
}

/// The demo form as the simulator drew it, and (on Windows) as captured from
/// the screen, which is what the search actually saw.
fn save_demo_images(demo: &Demo, dir: &std::path::Path) -> Vec<String> {
    use chromabi::session::Game;
    let mut saved = Vec::new();
    let mut save = |name: &str, f: &chromabi::Frame| {
        let path = dir.join(name);
        if image::save_buffer(
            &path,
            &f.to_rgb_bytes(),
            f.width,
            f.height,
            image::ColorType::Rgb8,
        )
        .is_ok()
        {
            saved.push(path.display().to_string());
        }
    };
    if let Ok(f) = demo.sim.lock().unwrap().capture() {
        save("e2e-demo-sim.png", &f);
    }
    #[cfg(windows)]
    if let Some(h) = chromabi::win::find_window(demo::TITLE) {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut g = chromabi::win::WinGame::new(h, 30, stop, Box::new(|_| {}));
        if let Ok(f) = g.capture() {
            save("e2e-demo-screen.png", &f);
        }
    }
    saved
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(theme::with_alpha(color, 0.16))
        .stroke(Stroke::new(1., theme::with_alpha(color, 0.5)))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.).color(color));
        });
}

fn chip(ui: &mut egui::Ui, c: Rgb, removable: bool, mut on_remove: impl FnMut()) {
    egui::Frame::new()
        .fill(pal().fill)
        .stroke(Stroke::new(1., theme::tint(18)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                swatch(ui, c, 18.);
                ui.label(
                    RichText::new(c.hex())
                        .monospace()
                        .size(12.)
                        .color(pal().label),
                );
                if removable && ui.small_button("×").on_hover_text("Remove").clicked() {
                    on_remove();
                }
            });
        });
}

/// `#RRGGBB`, `RRGGBB`, `#RGB` or `r,g,b`.
pub fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.trim();
    if let Some(c) = Rgb::from_hex(s) {
        return Some(c);
    }
    let parts: Vec<&str> = s.split([',', ' ']).filter(|p| !p.is_empty()).collect();
    if parts.len() == 3 {
        let v: Vec<u8> = parts.iter().filter_map(|p| p.trim().parse().ok()).collect();
        if v.len() == 3 {
            return Some(Rgb::new(v[0], v[1], v[2]));
        }
    }
    None
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Hotkey toggles start/stop. It stops from anywhere, but only starts
        // from the game or Chromabi.
        let presses: Vec<isize> = self
            .hotkey
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for foreground in presses {
            if self.run.is_some() {
                self.stop();
                continue;
            }
            #[cfg(windows)]
            let ok = chromabi::win::hotkey_window_ok(foreground, &self.window_title())
                && !(self.data.settings.hotkey.is_typed()
                    && chromabi::win::is_own_window(foreground)
                    && ctx.egui_wants_keyboard_input());
            #[cfg(not(windows))]
            let ok = foreground != 0;
            if ok {
                self.start(ctx, true);
            }
        }
        if let Some(out) = self.run.as_mut().and_then(Run::poll) {
            self.finish(out);
        }
        if self.run.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // Dropped madye favorites.ini.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(p) = dropped.first() {
            self.import_madye(p);
        }
        self.eyedropper_tick(ctx);
        #[cfg(windows)]
        self.hotkey_tick(ctx);
        if self.save_due.is_some_and(|t| Instant::now() >= t) {
            self.save_now();
        }
        if let Some(t) = self.save_due {
            ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
        if let Some((_, _, Some(t))) = &self.notice {
            ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
        self.e2e_tick(ctx);
        self.capture_tick(ctx);
        if let Some(report) = self.options.e2e_report.clone() {
            let dir = report.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let saved = save_screenshots(ctx, &dir, "e2e-app");
            self.e2e.captured.extend(saved);
        }
        // Real input drives the demo on Windows; elsewhere a run drives it.
        let real_input = cfg!(windows) || self.run.is_none();
        self.demo.show(ctx, real_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        theme::paint_backdrop(ui.painter(), ui.max_rect(), ACCENT);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    self.header(ui);
                    ui.add_space(2.);
                    let sel = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
                    let labels: Vec<&str> = TABS.iter().map(|(_, l)| *l).collect();
                    if let Some(i) = theme::segmented(ui, "tabs", sel, &labels) {
                        self.tab = TABS[i].0;
                    }
                    ui.add_space(6.);
                    match self.tab {
                        // These cards fit the window and scroll their own
                        // list, so there's no second scroll bar outside.
                        Tab::Favorites | Tab::History => {
                            self.admin_banner(ui);
                            if self.tab == Tab::Favorites {
                                self.favorites_tab(ui);
                            } else {
                                self.history_tab(ui);
                            }
                        }
                        Tab::Dye | Tab::Settings => {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    self.admin_banner(ui);
                                    if self.tab == Tab::Dye {
                                        self.dye_tab(ui);
                                    } else {
                                        self.settings_tab(ui);
                                    }
                                });
                        }
                    }
                });
        });
        self.notice(ui);
    }

    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.stop();
        if self.save_due.is_some() {
            self.save_now();
        }
    }
    #[cfg(not(windows))]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop();
        if self.save_due.is_some() {
            self.save_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_input_forms() {
        assert_eq!(parse_color("#fbb1ad"), Some(Rgb::new(0xFB, 0xB1, 0xAD)));
        assert_eq!(parse_color(" FBB1AD "), Some(Rgb::new(0xFB, 0xB1, 0xAD)));
        assert_eq!(parse_color("251, 177, 173"), Some(Rgb::new(251, 177, 173)));
        assert_eq!(parse_color("251 177 173"), Some(Rgb::new(251, 177, 173)));
        assert_eq!(parse_color("256,0,0"), None);
        assert_eq!(parse_color("pink"), None);
        assert_eq!(when(1_623_667_459), "2021-06-14"); // madye's oldest find
        assert_eq!(when(0), "1970-01-01");
        let pink = Rgb::new(0xFB, 0xB1, 0xAD);
        let mut fav = Target::single(pink, 1, Tolerance::MaxChannel(0));
        let text = |t: &Target| {
            let (title, codes) = favorite_text(t);
            format!("{title}|{}", codes.join("|"))
        };
        assert_eq!(text(&fav), "#FBB1AD|RGB 251, 177, 173");
        fav.name = "Pink".into();
        assert_eq!(text(&fav), "Pink|#FBB1AD · RGB 251, 177, 173");
        fav.colors.push(Rgb::new(0, 0, 0));
        assert_eq!(
            text(&fav),
            "Pink|#FBB1AD · RGB 251, 177, 173|#000000 · RGB 0, 0, 0"
        );
        fav.name.clear();
        assert!(text(&fav).starts_with("2 colors|#FBB1AD"));
        let mut v = vec!['a', 'b', 'c', 'd'];
        assert!(reorder(&mut v, 0, 3));
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        assert!(reorder(&mut v, 3, 0));
        assert_eq!(v, ['d', 'b', 'c', 'a']);
        assert!(reorder(&mut v, 1, 4));
        assert_eq!(v, ['d', 'c', 'a', 'b']);
        assert!(!reorder(&mut v, 2, 2) && !reorder(&mut v, 2, 3));
        assert_eq!(v, ['d', 'c', 'a', 'b']);
    }
}
