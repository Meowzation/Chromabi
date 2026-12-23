//! Developer tool: analyse screenshots of the Dyeing Form.
//!
//!   chromabi-cli analyze <png>...          palette location, result codes, palette search
//!   chromabi-cli favorites <favorites.ini> import preview of madye favorites

use chromabi::detect::{self, PALETTE_SIZE};
use chromabi::ocr::{self, HexCheck};
use chromabi::target::{palette_search, Target, Tolerance};
use chromabi::{madye, Frame};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("analyze") if args.len() > 1 => {
            let mut ok = true;
            for p in &args[1..] {
                ok &= analyze(Path::new(p));
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("favorites") if args.len() == 2 => favorites(Path::new(&args[1])),
        Some("track") if args.len() == 3 => track(&args[1], &args[2]),
        _ => {
            eprintln!("usage: chromabi-cli analyze <png>... | favorites <favorites.ini> | track <w> <h>  (raw rgb24 frames on stdin)");
            ExitCode::from(2)
        }
    }
}

fn analyze(path: &Path) -> bool {
    println!("== {}", path.display());
    let frame = match Frame::load_png(path) {
        Ok(f) => f,
        Err(e) => {
            println!("  error: {e}");
            return false;
        }
    };
    let palettes = detect::find_palettes(&frame);
    let Some(&pal) = palettes.first().filter(|_| palettes.len() == 1) else {
        println!(
            "  dye window: not found ({} palette candidates)",
            palettes.len()
        );
        return false;
    };
    println!(
        "  palette: inner top-left ({}, {}), {}x{}",
        pal.x, pal.y, PALETTE_SIZE, PALETTE_SIZE
    );
    let pixels = detect::extract_palette(&frame, pal);
    for (i, r) in ocr::read_results(&frame, pal).iter().enumerate() {
        match r {
            None => {
                let raw: Vec<String> = ocr::debug_slot(&frame, pal, i)
                    .iter()
                    .map(|l| {
                        l.as_ref()
                            .map_or("-".into(), |l| format!("{}({:.2})", l.text, l.worst))
                    })
                    .collect();
                if raw.iter().all(|s| s == "-") {
                    println!("  slot {}: no result", i + 1);
                } else {
                    println!("  slot {}: unreadable  raw: {}", i + 1, raw.join(" "));
                }
            }
            Some(r) => {
                let t = Target::single(r.rgb, 1, Tolerance::MaxChannel(0));
                let hits = palette_search(&pixels, PALETTE_SIZE, &t).len();
                let hex = match r.hex {
                    HexCheck::Agrees => "hex agrees",
                    HexCheck::Unreadable => "hex not checked",
                };
                println!(
                    "  slot {}: {}  ({hex}; exact in palette: {hits} px)",
                    i + 1,
                    r.rgb
                );
            }
        }
    }
    true
}

fn favorites(path: &Path) -> ExitCode {
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let r = madye::parse_favorites(&text);
    for t in &r.targets {
        let tol = match t.tolerance {
            Tolerance::MaxChannel(e) => format!("error {e}"),
            Tolerance::DeltaE(e) => format!("dE {e}"),
        };
        println!(
            "{:<12} {}  matches {}  {tol}",
            t.label(),
            t.colors[0],
            t.matches
        );
    }
    for s in &r.skipped {
        println!("skipped {s}");
    }
    println!("{} favorites, {} skipped", r.targets.len(), r.skipped.len());
    ExitCode::SUCCESS
}
/// Reads raw rgb24 frames from stdin (e.g. from ffmpeg) and prints one CSV
/// line per frame: frame, palette x/y, number of readable results, cursors.
fn track(w: &str, h: &str) -> ExitCode {
    use std::io::Read;
    let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) else {
        eprintln!("bad size");
        return ExitCode::from(2);
    };
    let mut buf = vec![0u8; (w * h * 3) as usize];
    let mut stdin = std::io::stdin().lock();
    let mut n = 0u64;
    let mut pal = None;
    println!("frame,pal_x,pal_y,results,cursors");
    while stdin.read_exact(&mut buf).is_ok() {
        let frame = Frame::from_rgb_bytes(w, h, &buf);
        if pal.is_none() || n.is_multiple_of(30) {
            pal = detect::find_palette(&frame).or(pal);
        }
        match pal {
            None => println!("{n},,,,"),
            Some(p) => {
                let results = ocr::read_results(&frame, p).iter().flatten().count();
                let cur: Vec<String> = chromabi::cursor::find_cursors(&frame, p)
                    .iter()
                    .map(|c| format!("{}:{}", c.x, c.y))
                    .collect();
                println!("{n},{},{},{results},{}", p.x, p.y, cur.join(" "));
            }
        }
        n += 1;
    }
    ExitCode::SUCCESS
}
