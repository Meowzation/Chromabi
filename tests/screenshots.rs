//! End-to-end checks against real Dyeing Form screenshots from Kiv's client.
//!
//! sdr_*: HDR off, so palette pixels are the game's true colors.
//! hdr_*: HDR on; palette pixels are shifted but the printed text must still read.

use chromabi::detect::{self, PaletteRect, PALETTE_SIZE};
use chromabi::ocr::{self, HexCheck};
use chromabi::target::{palette_search, Target, Tolerance};
use chromabi::{Frame, Rgb};
use std::path::PathBuf;

fn fixture(name: &str) -> Frame {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    Frame::load_png(&p).unwrap()
}

fn codes(list: [&str; 5]) -> [Rgb; 5] {
    list.map(|h| Rgb::from_hex(h).unwrap())
}

#[test]
fn finds_palette_in_each_screenshot() {
    assert_eq!(
        detect::find_palette(&fixture("sdr_before_pick_01.png")),
        Some(PaletteRect { x: 171, y: 106 })
    );
    assert_eq!(
        detect::find_palette(&fixture("sdr_after_pick_01.png")),
        Some(PaletteRect { x: 158, y: 73 })
    );
    assert_eq!(
        detect::find_palette(&fixture("hdr_after_pick_01.png")),
        Some(PaletteRect { x: 150, y: 84 })
    );
}

#[test]
fn reads_sdr_results_with_hex_cross_check() {
    let f = fixture("sdr_after_pick_01.png");
    let pal = detect::find_palette(&f).unwrap();
    let want = codes(["DBC3D7", "FCD0D7", "D392C1", "D4D0E8", "7285B7"]);
    for (i, r) in ocr::read_results(&f, pal).iter().enumerate() {
        let r = r.expect("slot readable");
        assert_eq!(r.rgb, want[i], "slot {i}");
        assert_eq!(r.hex, HexCheck::Agrees, "slot {i}");
    }
}

#[test]
fn reads_hdr_results() {
    let f = fixture("hdr_after_pick_01.png");
    let pal = detect::find_palette(&f).unwrap();
    let want = codes(["08926A", "4962B5", "AC6100", "CD9875", "FBB1AD"]);
    let got: Vec<Rgb> = ocr::read_results(&f, pal)
        .iter()
        .map(|r| r.expect("slot readable").rgb)
        .collect();
    assert_eq!(got, want.to_vec());
}

#[test]
fn no_results_before_pick_color() {
    let f = fixture("sdr_before_pick_01.png");
    let pal = detect::find_palette(&f).unwrap();
    assert!(ocr::read_results(&f, pal).iter().all(Option::is_none));
    assert!(!ocr::has_result_text(&f, pal));
}

#[test]
fn form_states_from_screenshots() {
    use chromabi::session::{form_state, FormState};
    let state = |name: &str| {
        let f = fixture(name);
        form_state(&f, detect::find_palette(&f).unwrap())
    };
    assert_eq!(state("sdr_before_pick_01.png"), FormState::Ready);
    assert_eq!(state("sdr_after_pick_01.png"), FormState::Locked);
    assert_eq!(state("hdr_after_pick_01.png"), FormState::Locked);
    assert_eq!(
        state("hdr_video_pick_frame1800_crop.png"),
        FormState::Picking
    );
    assert_eq!(
        state("hdr_video_pick_frame1480_crop.png"),
        FormState::Picking
    );
}

#[test]
fn palette_is_fixed_from_before_pick_to_result() {
    // The palette shown before Pick Color is exactly the one the result is drawn from.
    let before = fixture("sdr_before_pick_01.png");
    let after = fixture("sdr_after_pick_01.png");
    let a = detect::extract_palette(&before, detect::find_palette(&before).unwrap());
    let b = detect::extract_palette(&after, detect::find_palette(&after).unwrap());
    assert_eq!(a, b);
}

#[test]
fn every_sdr_result_exists_in_its_palette() {
    let f = fixture("sdr_after_pick_01.png");
    let pal = detect::find_palette(&f).unwrap();
    let pixels = detect::extract_palette(&f, pal);
    for r in ocr::read_results(&f, pal).iter().flatten() {
        let t = Target::single(r.rgb, 1, Tolerance::MaxChannel(0));
        assert!(
            !palette_search(&pixels, PALETTE_SIZE, &t).is_empty(),
            "{} not in palette",
            r.rgb
        );
    }
}

#[test]
fn blurry_video_frames_never_misread() {
    // Frames from Kiv's HDR screen recording: dimmed form, video compression.
    // A slot may be refused, but anything read must be right.
    let cases = [
        (
            "hdr_video_frame150_crop.png",
            ["00618C", "EED623", "0BA7C6", "6AABA8", "B7BACC"],
        ),
        (
            "hdr_video_frame300_crop.png",
            ["FFFFFF", "FFFFFF", "E5D9AF", "7E754A", "FFFFFF"],
        ),
    ];
    for (name, truth) in cases {
        let f = fixture(name);
        let pal = detect::find_palette(&f).expect("palette");
        let want = codes(truth);
        let reads = ocr::read_results(&f, pal);
        for (i, r) in reads.iter().enumerate() {
            if let Some(r) = r {
                assert_eq!(r.rgb, want[i], "{name} slot {i}");
            }
        }
        assert!(
            reads.iter().flatten().count() >= 3,
            "{name}: too many refusals"
        );
    }
}

#[test]
fn finds_eyedroppers_and_layout_during_pick_color() {
    use chromabi::cursor::find_cursors;
    use chromabi::plan::shape_from_cursors;
    // Frame 1480 has eyedroppers sitting on the palette border, which must
    // not stop the palette from being found.
    let cases = [
        (
            "hdr_video_pick_frame1800_crop.png",
            (53, 119),
            vec![(12, 69), (85, 81), (53, 119), (11, 139), (82, 154)],
        ),
        (
            "hdr_video_pick_frame1480_crop.png",
            (249, 0),
            vec![(249, 0), (207, 20), (22, 35), (208, 206), (25, 218)],
        ),
    ];
    for (name, center, want) in cases {
        let f = fixture(name);
        let pal = detect::find_palette(&f).expect("palette");
        assert_eq!(pal, PaletteRect { x: 143, y: 94 }, "{name}");
        let cur = find_cursors(&f, pal);
        let got: Vec<_> = cur.iter().map(|c| (c.x, c.y)).collect();
        assert_eq!(got, want, "{name}");
        let (shape, c) = shape_from_cursors(&cur).expect("layout");
        assert_eq!(c, center, "{name}");
        assert_eq!(
            shape.offsets,
            [(0, 0), (-41, -50), (32, -38), (-42, 20), (29, 35)],
            "{name}"
        );
    }
    // No eyedroppers outside Pick Color.
    let f = fixture("sdr_after_pick_01.png");
    assert!(find_cursors(&f, detect::find_palette(&f).unwrap()).is_empty());
    let f = fixture("sdr_before_pick_01.png");
    assert!(find_cursors(&f, detect::find_palette(&f).unwrap()).is_empty());
}

#[test]
fn hdr_capture_shifts_palette_colors() {
    // Why live aiming can't rely on exact palette pixels with HDR on, and why
    // the printed codes are the source of truth.
    let f = fixture("hdr_after_pick_01.png");
    let pal = detect::find_palette(&f).unwrap();
    let pixels = detect::extract_palette(&f, pal);
    let exact = Target::single(
        Rgb::from_hex("FBB1AD").unwrap(),
        1,
        Tolerance::MaxChannel(0),
    );
    assert!(palette_search(&pixels, PALETTE_SIZE, &exact).is_empty());
    let loose = Target::single(
        Rgb::from_hex("FBB1AD").unwrap(),
        1,
        Tolerance::MaxChannel(8),
    );
    assert!(!palette_search(&pixels, PALETTE_SIZE, &loose).is_empty());
}

/// Kiv's 5120x1440 client, HDR off: the form before Pick Color and after a
/// lock. The loop must see Ready and Locked, read every code, and every code
/// must exist exactly in the palette.
#[test]
fn ingame_5120_ready_and_locked() {
    use chromabi::session::{form_state, FormState};
    let ready = fixture("sdr_ingame_5120_ready_crop.png");
    let p = detect::find_palette(&ready).unwrap();
    assert_eq!(p, PaletteRect { x: 161, y: 107 });
    assert_eq!(form_state(&ready, p), FormState::Ready);

    let locked = fixture("sdr_ingame_5120_locked_crop.png");
    let p = detect::find_palette(&locked).unwrap();
    assert_eq!(form_state(&locked, p), FormState::Locked);
    let want = codes(["F49048", "CC7454", "E98CA0", "BCB6B5", "AC9479"]);
    let read = ocr::read_results(&locked, p).map(|r| r.unwrap().rgb);
    assert_eq!(read, want);
    let pal = detect::extract_palette(&locked, p);
    for c in want {
        assert!(pal.contains(&c), "{} not in palette", c.hex());
    }
}

/// Recolors everything outside the palette and its border, like another UI
/// color or a see-through form over the game.
fn retheme(f: &Frame, p: PaletteRect, map: impl Fn(u32, u32, Rgb) -> Rgb) -> Frame {
    let mut out = f.clone();
    let (x0, y0) = (p.x as i64 - 1, p.y as i64 - 1);
    let outer = PALETTE_SIZE as i64 + 2;
    for y in 0..f.height {
        for x in 0..f.width {
            let (xi, yi) = (x as i64, y as i64);
            if xi >= x0 && yi >= y0 && xi < x0 + outer && yi < y0 + outer {
                continue;
            }
            out.set(x, y, map(x, y, f.get(x, y)));
        }
    }
    out
}

/// A colorful "game scene" for see-through tests: smooth color bands, like
/// grass and sky behind the form.
fn scene(x: u32, y: u32) -> Rgb {
    let v = |k: f32, p: f32| {
        (127.0 + 120.0 * ((x as f32 * k + y as f32 * 0.7 * k) / 40.0 + p).sin()) as u8
    };
    Rgb::new(v(1.0, 0.0), v(0.7, 2.0), v(0.4, 4.0))
}

/// madye works with any UI color, dark or see-through. So must Chromabi:
/// recolor real in-game screenshots and check detection and the codes.
#[test]
fn works_with_any_ui_color() {
    use chromabi::session::{form_state, FormState};
    let want = codes(["F49048", "CC7454", "E98CA0", "BCB6B5", "AC9479"]);
    let locked = fixture("sdr_ingame_5120_locked_crop.png");
    let ready = fixture("sdr_ingame_5120_ready_crop.png");
    let p = detect::find_palette(&locked).unwrap();
    type Theme = fn(u32, u32, Rgb) -> Rgb;
    let themes: [(&str, Theme); 6] = [
        // Dark UI with light text.
        ("dark", |_, _, c| Rgb::new(255 - c.r, 255 - c.g, 255 - c.b)),
        // Black UI with light text (border merges with the background).
        ("black", |_, _, c| {
            let l = 255 - c.r.min(c.g).min(c.b);
            let v = l.saturating_sub(30);
            Rgb::new(v, v, v)
        }),
        // Blue and green tints of the default.
        ("blue", |_, _, c| Rgb::new(c.b, c.g, c.r)),
        ("green", |_, _, c| Rgb::new(c.g, c.r, c.b)),
        // See-through: 60% form, 40% busy scene.
        ("see-through", |x, y, c| {
            let s = scene(x, y);
            let mix = |a: u8, b: u8| ((a as u16 * 6 + b as u16 * 4) / 10) as u8;
            Rgb::new(mix(c.r, s.r), mix(c.g, s.g), mix(c.b, s.b))
        }),
        // Dark and see-through.
        ("dark see-through", |x, y, c| {
            let s = scene(x, y);
            let mix = |a: u8, b: u8| (((255 - a) as u16 * 7 + b as u16 * 3) / 10) as u8;
            Rgb::new(mix(c.r, s.r), mix(c.g, s.g), mix(c.b, s.b))
        }),
    ];
    for (name, map) in themes {
        let l = retheme(&locked, p, map);
        let r = retheme(&ready, p, map);
        assert_eq!(detect::find_palette(&l), Some(p), "{name}: locked");
        assert_eq!(detect::find_palette(&r), Some(p), "{name}: ready");
        let read = ocr::read_results(&l, p);
        for (i, got) in read.iter().enumerate() {
            // Never a wrong code; and a clean theme must read every slot.
            if let Some(g) = got {
                assert_eq!(g.rgb, want[i], "{name}: slot {}", i + 1);
            }
        }
        eprintln!("{name}: {}/5 read", read.iter().flatten().count());
        if !name.contains("see-through") {
            assert!(read.iter().all(Option::is_some), "{name}: {read:?}");
            assert_eq!(form_state(&l, p), FormState::Locked, "{name}");
            assert_eq!(form_state(&r, p), FormState::Ready, "{name}");
        }
    }
}

#[test]
fn shaky_hex_letter_does_not_hide_clear_decimals() {
    use chromabi::session::{form_state, FormState};
    let f = fixture("sdr_dark_locked_shaky_e.png");
    let pal = detect::find_palette(&f).unwrap();
    let want = codes(["9EB7B5", "675147", "F77A89", "507856", "EBBB94"]);
    let got: Vec<Rgb> = ocr::read_results(&f, pal)
        .iter()
        .map(|r| r.expect("slot readable").rgb)
        .collect();
    assert_eq!(got, want.to_vec());
    assert_eq!(form_state(&f, pal), FormState::Locked);
}
