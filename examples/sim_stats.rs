//! Success rate of the auto-find loop over 200 simulated sessions (SDR and HDR-shifted).
//! cargo run --release --example sim_stats
use chromabi::plan::CaptureSlack;
use chromabi::session::{Event, Outcome, Session, Settings};
use chromabi::sim::SimGame;
use chromabi::{Rgb, Target, Tolerance};
fn main() {
    let mut sw: Vec<Rgb> = (0..47u32)
        .map(|i| {
            Rgb::new(
                (i * 37 % 200) as u8 + 20,
                (i * 71 % 180) as u8 + 30,
                (i * 13 % 220) as u8 + 10,
            )
        })
        .collect();
    let white = Rgb::new(255, 255, 255);
    sw.push(white);
    for (label, shift, slack, need, laggy) in [
        ("sdr 3 white", (0, 0, 0), 0u8, 3u8, false),
        ("hdr 2 white", (-5i16, 4i16, -6i16), 10, 2, false),
        ("laggy sdr 3 white", (0, 0, 0), 0u8, 3u8, true),
        ("laggy hdr 2 white", (-5i16, 4i16, -6i16), 10, 2, true),
    ] {
        let mut stats = std::collections::BTreeMap::<String, u32>::new();
        let (mut attempts, mut hovers_none, mut hovers) = (0u64, 0u64, 0u64);
        for seed in 1..=200u64 {
            let mut g = SimGame::new(seed * 7919, sw.clone());
            if laggy {
                g = g.laggy();
            }
            g.capture_shift = shift;
            let t = Target::single(white, need, Tolerance::MaxChannel(0));
            let mut s = Session::new(
                &mut g,
                Settings {
                    max_attempts: 100,
                    slack: CaptureSlack(slack),
                    ..Settings::default()
                },
            );
            let out = s.run(&t);
            for e in &s.log {
                if let Event::Hover { preview, .. } = e {
                    hovers += 1;
                    hovers_none += preview.is_none() as u64;
                }
            }
            drop(s);
            assert!(
                g.dyed.is_none() && g.cancel_while_picking == 0,
                "unsafe click in seed {seed}"
            );
            let k = match out {
                Outcome::Found { attempts: a, .. } => {
                    attempts += a as u64;
                    "found".to_string()
                }
                o => format!("{o:?}"),
            };
            *stats.entry(k).or_default() += 1;
        }
        println!(
            "{label}: {stats:?} mean attempts {:.1} hovers {hovers} unreadable {hovers_none}",
            attempts as f64 / stats.get("found").copied().unwrap_or(1) as f64
        );
    }
}
