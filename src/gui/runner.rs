//! Background runs of the auto-find loop, for the UI.

use chromabi::color::Rgb;
use chromabi::plan::CaptureSlack;
use chromabi::session::{Event, Game, Outcome, Session, Settings};
use chromabi::store::AppSettings;
use chromabi::target::Target;
use eframe::egui;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub enum Msg {
    Event(Event),
    Done(Outcome),
}

pub struct Run {
    pub stop: Arc<AtomicBool>,
    rx: Receiver<Msg>,
    pub attempts: u32,
    pub preview: Option<[Rgb; 5]>,
    pub target: Target,
}

impl Run {
    /// Drains progress; returns the outcome once finished.
    pub fn poll(&mut self) -> Option<Outcome> {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Event(Event::Attempt(n)) => self.attempts = n,
                Msg::Event(Event::Hover {
                    preview: Some(p), ..
                }) => self.preview = Some(p),
                Msg::Event(Event::Locked(p) | Event::LockMismatch(p)) => self.preview = Some(p),
                Msg::Event(_) => {}
                Msg::Done(out) => return Some(out),
            }
        }
        None
    }
}

pub fn session_settings(s: &AppSettings) -> Settings {
    Settings {
        max_attempts: s.max_attempts.clamp(1, 100_000),
        slack: slack(s),
        ..Settings::default()
    }
}

pub fn slack(s: &AppSettings) -> CaptureSlack {
    chromabi::plan::default_slack(s.hdr)
}

fn reporter(tx: Sender<Msg>, ctx: egui::Context) -> Box<dyn FnMut(&Event) + Send> {
    Box::new(move |e| {
        let _ = tx.send(Msg::Event(e.clone()));
        ctx.request_repaint();
    })
}

fn spawn<G: Game + Send + 'static>(
    mut game: G,
    target: Target,
    settings: Settings,
    stop: Arc<AtomicBool>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
) -> Run {
    let t = target.clone();
    std::thread::spawn(move || {
        let out = Session::new(&mut game, settings).run(&t);
        game.finished(&out);
        let _ = tx.send(Msg::Done(out));
        ctx.request_repaint();
    });
    Run {
        stop,
        rx,
        attempts: 0,
        preview: None,
        target,
    }
}

/// Starts a run against the game window (or the demo form's window).
#[cfg(windows)]
pub fn start_window(
    title: &str,
    focus: bool,
    target: Target,
    settings: &AppSettings,
    ctx: &egui::Context,
) -> Result<Run, String> {
    use chromabi::win;
    // Let go of the hotkey first, so the game doesn't see it with our clicks.
    win::wait_keys_released(settings.hotkey, 800);
    let hwnd = win::find_window(title)
        .ok_or_else(|| format!("Couldn't find the \"{title}\" window. Is the game running?"))?;
    if focus && !win::focus_window(hwnd) {
        return Err(format!(
            "Couldn't bring the game to the front. Click the game, then press {}.",
            settings.hotkey
        ));
    }
    win::esc_pressed(); // forget earlier presses
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let game = win::WinGame::new(
        hwnd,
        settings.click_hold_ms,
        stop.clone(),
        reporter(tx.clone(), ctx.clone()),
    )
    .with_run_log()
    .with_stop_overlay(settings.hotkey);
    let game = if settings.lock_mouse {
        game.with_mouse_lock()
    } else {
        game
    };
    Ok(spawn(
        game,
        target,
        session_settings(settings),
        stop,
        tx,
        rx,
        ctx.clone(),
    ))
}

#[cfg(not(windows))]
pub use sim_run::start_sim;

/// Without Windows input, runs drive the demo form's simulator directly.
#[cfg(not(windows))]
mod sim_run {
    use super::*;
    use chromabi::frame::Frame;
    use chromabi::sim::SimGame;
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;
    use std::time::Duration;

    /// The simulated form driven directly (no real mouse), with small delays so
    /// the demo window shows what happens. Used where there is no Windows input.
    pub struct SharedSim {
        pub sim: Arc<Mutex<SimGame>>,
        stop: Arc<AtomicBool>,
        on_event: Box<dyn FnMut(&Event) + Send>,
    }

    impl Game for SharedSim {
        fn capture(&mut self) -> Result<Frame, String> {
            self.sim.lock().unwrap().capture()
        }
        fn move_mouse(&mut self, x: i32, y: i32) {
            self.sim.lock().unwrap().move_mouse(x, y);
            std::thread::sleep(Duration::from_millis(25));
        }
        fn click(&mut self, x: i32, y: i32) {
            self.sim.lock().unwrap().click(x, y);
            std::thread::sleep(Duration::from_millis(60));
        }
        fn sleep_ms(&mut self, ms: u64) {
            std::thread::sleep(Duration::from_millis(ms));
        }
        fn check_abort(&mut self) -> Option<String> {
            self.stop
                .load(Ordering::Relaxed)
                .then(|| "Stopped.".to_string())
        }
        fn report(&mut self, event: &Event) {
            (self.on_event)(event);
        }
    }

    pub fn start_sim(
        sim: Arc<Mutex<SimGame>>,
        target: Target,
        settings: &AppSettings,
        ctx: &egui::Context,
    ) -> Run {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let game = SharedSim {
            sim,
            stop: stop.clone(),
            on_event: reporter(tx.clone(), ctx.clone()),
        };
        spawn(
            game,
            target,
            session_settings(settings),
            stop,
            tx,
            rx,
            ctx.clone(),
        )
    }
}
