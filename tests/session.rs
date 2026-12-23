//! The auto-find loop against the simulated Dyeing Form.

use chromabi::plan::CaptureSlack;
use chromabi::session::{Event, Outcome, Session, Settings};
use chromabi::sim::SimGame;
use chromabi::{Rgb, Target, Tolerance};

const WHITE: Rgb = Rgb::new(255, 255, 255);

fn swatches() -> Vec<Rgb> {
    // 48 colors, white among them, so three whites need a few palettes.
    let mut v: Vec<Rgb> = (0..47u32)
        .map(|i| {
            Rgb::new(
                (i * 37 % 200) as u8 + 20,
                (i * 71 % 180) as u8 + 30,
                (i * 13 % 220) as u8 + 10,
            )
        })
        .collect();
    v.push(WHITE);
    v
}

fn settings() -> Settings {
    Settings {
        max_attempts: 60,
        ..Settings::default()
    }
}

#[test]
fn finds_three_whites_and_locks_them() {
    let mut game = SimGame::new(7, swatches());
    let target = Target::single(WHITE, 3, Tolerance::MaxChannel(0));
    let mut s = Session::new(&mut game, settings());
    let out = s.run(&target);
    let log = s.log.clone();
    let Outcome::Found {
        results,
        evaluation,
        attempts,
    } = out
    else {
        panic!("{out:?} after {log:?}")
    };
    assert!(evaluation.count >= 3, "{results:?}");
    assert_eq!(
        results.iter().filter(|&&c| c == WHITE).count() as u8,
        evaluation.count
    );
    // Every hover that we clicked was confirmed by reading the preview first.
    assert!(log.iter().any(|e| matches!(
        e,
        Event::Hover {
            preview: Some(_),
            ..
        }
    )));
    assert_eq!(game.palettes_rolled, attempts, "one palette per attempt");
    assert_eq!(game.dyed, None, "never presses Start");
    assert_eq!(game.cancel_while_picking, 0);
}

#[test]
fn starting_from_locked_cancels_instead_of_pressing_start() {
    let mut game = SimGame::new(21, swatches());
    game.lock_now();
    let target = Target::single(WHITE, 2, Tolerance::MaxChannel(0));
    let out = Session::new(&mut game, settings()).run(&target);
    assert!(matches!(out, Outcome::Found { .. }), "{out:?}");
    assert_eq!(game.dyed, None);
    assert_eq!(game.cancel_while_picking, 0);
}

#[test]
fn stop_request_ends_the_run() {
    struct Stopping(SimGame, u32);
    impl chromabi::session::Game for Stopping {
        fn capture(&mut self) -> Result<chromabi::Frame, String> {
            self.0.capture()
        }
        fn move_mouse(&mut self, x: i32, y: i32) {
            self.0.move_mouse(x, y)
        }
        fn click(&mut self, x: i32, y: i32) {
            self.0.click(x, y)
        }
        fn sleep_ms(&mut self, ms: u64) {
            self.0.sleep_ms(ms)
        }
        fn check_abort(&mut self) -> Option<String> {
            self.1 += 1;
            (self.1 > 40).then(|| "You moved the mouse".to_string())
        }
    }
    let mut game = Stopping(SimGame::new(13, swatches()), 0);
    let target = Target::single(Rgb::new(1, 2, 3), 1, Tolerance::MaxChannel(0));
    let out = Session::new(&mut game, settings()).run(&target);
    assert!(
        matches!(out, Outcome::Stopped { ref reason, .. } if reason == "You moved the mouse"),
        "{out:?}"
    );
}

#[test]
fn required_slot_is_honoured() {
    let mut game = SimGame::new(11, swatches());
    let mut target = Target::single(WHITE, 2, Tolerance::MaxChannel(0));
    target.required = [false, false, false, true, false]; // slot 4 must be white
    let out = Session::new(&mut game, settings()).run(&target);
    let Outcome::Found { results, .. } = out else {
        panic!("{out:?}")
    };
    assert_eq!(results[3], WHITE);
    assert!(results.iter().filter(|&&c| c == WHITE).count() >= 2);
}

#[test]
fn hdr_shifted_capture_still_finds_exact_color() {
    let mut game = SimGame::new(3, swatches());
    game.capture_shift = (-5, 4, -6);
    let target = Target::single(WHITE, 2, Tolerance::MaxChannel(0));
    // Without slack nothing in the shifted capture looks white.
    let mut strict = Settings {
        max_attempts: 5,
        ..Settings::default()
    };
    let out = Session::new(&mut game, strict.clone()).run(&target);
    assert!(matches!(out, Outcome::GaveUp { .. }), "{out:?}");
    strict.slack = CaptureSlack(10);
    strict.max_attempts = 60;
    let out = Session::new(&mut game, strict).run(&target);
    let Outcome::Found { results, .. } = out else {
        panic!("{out:?}")
    };
    assert!(results.iter().filter(|&&c| c == WHITE).count() >= 2);
}

#[test]
fn accepted_list_counts_any_member() {
    let sw = swatches();
    let (a, b) = (sw[3], sw[9]);
    let mut game = SimGame::new(5, sw);
    let mut target = Target::single(a, 3, Tolerance::MaxChannel(0));
    target.colors.push(b);
    let out = Session::new(&mut game, settings()).run(&target);
    let Outcome::Found { results, .. } = out else {
        panic!("{out:?}")
    };
    assert!(results.iter().filter(|&&c| c == a || c == b).count() >= 3);
}

#[test]
fn gives_up_and_reports_missing_window() {
    let mut game = SimGame::new(9, swatches());
    let target = Target::single(Rgb::new(1, 2, 3), 1, Tolerance::MaxChannel(0));
    let out = Session::new(
        &mut game,
        Settings {
            max_attempts: 3,
            ..Settings::default()
        },
    )
    .run(&target);
    assert_eq!(out, Outcome::GaveUp { attempts: 3 });
    game.window_open = false;
    let out = Session::new(&mut game, settings()).run(&target);
    assert!(
        matches!(out, Outcome::Error(ref e) if e.contains("Dye window not found")),
        "{out:?}"
    );
}

/// Like the real game: the dye window disappears for a moment after Pick
/// Color and Cancel, the eyedroppers trail the mouse and the codes trail the
/// eyedroppers. One run must still keep going until it finds the colors.
#[test]
fn keeps_going_through_game_lag_and_redraws() {
    let mut rolled = 0;
    for seed in [3u64, 17, 29, 41, 53] {
        let mut game = SimGame::new(seed, swatches()).laggy();
        let target = Target::single(WHITE, 3, Tolerance::MaxChannel(0));
        let out = Session::new(&mut game, settings()).run(&target);
        assert!(matches!(out, Outcome::Found { .. }), "seed {seed}: {out:?}");
        assert!(game.dyed.is_none() && game.cancel_while_picking == 0);
        rolled += game.palettes_rolled - 1;
    }
    assert!(rolled >= 3, "some runs needed Cancel and retry ({rolled})");
}

/// The game sometimes drops a Pick Color press while lagging. The loop must
/// press again (only while the form still shows Ready) instead of stopping.
#[test]
fn presses_pick_color_again_when_the_game_drops_it() {
    let target = Target::single(WHITE, 3, Tolerance::MaxChannel(0));
    let seeds = [3u64, 17, 29, 41, 53];
    let mut presses = 0;
    for seed in seeds {
        let mut game = SimGame::new(seed, swatches()).laggy();
        let out = Session::new(&mut game, settings()).run(&target);
        assert!(matches!(out, Outcome::Found { .. }), "seed {seed}: {out:?}");
        assert!(game.dyed.is_none() && game.cancel_while_picking == 0);
        presses += game.pick_presses;
    }
    assert!(
        presses >= 6,
        "some presses were dropped and retried ({presses})"
    );
    // Without the retry the same games stop with "Pick Color didn't start".
    let mut stopped = 0;
    for seed in seeds {
        let mut game = SimGame::new(seed, swatches()).laggy();
        let one = Settings {
            pick_presses: 1,
            ..settings()
        };
        if let Outcome::Error(e) = Session::new(&mut game, one).run(&target) {
            assert!(e.contains("Pick Color didn't start"), "{e}");
            stopped += 1;
        }
    }
    assert!(stopped > 0);
}
