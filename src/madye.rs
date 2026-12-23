//! Importing madye data (read-only).
//!
//! `personal/favorites.ini` is a Qt INI array:
//! `[favorites]`, `size=N`, then `i\name`, `i\color` (ARGB as decimal u32),
//! `i\matches` and `i\error` for i in 1..=N.
//!
//! `personal/history.db` is SQLite with one table, `v1`: `id`, `timestamp`
//! (Unix ms), `color` (target ARGB), `matches`, `error`, and `color1`..`color5`
//! (the five result colors, ARGB; sometimes NULL). One row per find.

use crate::color::Rgb;
use crate::store::HistoryEntry;
use crate::target::{Target, Tolerance};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct ImportReport {
    pub targets: Vec<Target>,
    /// Entries that could not be read, with the reason.
    pub skipped: Vec<String>,
}

pub fn parse_favorites(ini: &str) -> ImportReport {
    let mut in_section = false;
    let mut size: Option<usize> = None;
    let mut fields: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
    for raw in ini.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case("[favorites]");
            continue;
        }
        if !in_section || line.is_empty() || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = qt_unquote(value.trim());
        if key == "size" {
            size = value.parse().ok();
        } else if let Some((idx, field)) = key.split_once('\\') {
            if let Ok(i) = idx.parse::<usize>() {
                fields
                    .entry(i)
                    .or_default()
                    .insert(field.to_string(), value);
            }
        }
    }
    let n = size.unwrap_or_else(|| fields.keys().max().copied().unwrap_or(0));
    let mut targets = Vec::new();
    let mut skipped = Vec::new();
    for i in 1..=n {
        let Some(f) = fields.get(&i) else {
            skipped.push(format!("#{i}: missing"));
            continue;
        };
        let color = f.get("color").and_then(|c| c.parse::<u32>().ok());
        let Some(argb) = color else {
            skipped.push(format!("#{i}: no color"));
            continue;
        };
        let rgb = Rgb::new((argb >> 16) as u8, (argb >> 8) as u8, argb as u8);
        let matches = f
            .get("matches")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(1)
            .clamp(1, 5);
        let error = f
            .get("error")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0)
            .min(255) as u8;
        targets.push(Target {
            name: f.get("name").cloned().unwrap_or_default(),
            colors: vec![rgb],
            tolerance: Tolerance::MaxChannel(error),
            matches,
            required: [false; 5],
        });
    }
    ImportReport { targets, skipped }
}

fn argb(v: i64) -> Rgb {
    let v = v as u32;
    Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// One row of madye's history table.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub timestamp_ms: i64,
    pub color: i64,
    pub matches: i64,
    pub error: i64,
    pub results: [Option<i64>; 5],
}

/// Reads madye's `history.db` without modifying it.
pub fn read_history_db(path: &std::path::Path) -> Result<Vec<HistoryRow>, String> {
    use rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut stmt = db
        .prepare(
            "SELECT timestamp, color, matches, error, color1, color2, color3, color4, color5 \
             FROM v1 ORDER BY id",
        )
        .map_err(|e| format!("Not a madye history file ({e})."))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(HistoryRow {
                timestamp_ms: r.get(0)?,
                color: r.get(1)?,
                matches: r.get(2)?,
                error: r.get(3)?,
                results: [r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?],
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// Converts madye history rows, naming targets after matching favorites.
pub fn history_entries(rows: &[HistoryRow], favorites: &[Target]) -> Vec<HistoryEntry> {
    rows.iter()
        .map(|row| {
            let want = argb(row.color);
            let error = row.error.clamp(0, 255) as u8;
            let matches = row.matches.clamp(1, 5) as u8;
            let label = favorites
                .iter()
                .find(|f| {
                    !f.name.is_empty()
                        && f.colors == [want]
                        && f.matches == matches
                        && f.tolerance == Tolerance::MaxChannel(error)
                })
                .map_or_else(|| want.hex(), |f| f.name.clone());
            let results = row.results.map(|c| c.map(argb));
            let matched = results.map(|c| c.is_some_and(|c| c.max_channel_diff(want) <= error));
            HistoryEntry {
                unix_time: (row.timestamp_ms.max(0) / 1000) as u64,
                target: label,
                results,
                matched,
                attempts: 0,
                source: "madye".into(),
            }
        })
        .collect()
}

/// Qt writes non-ASCII and special strings quoted with escapes.
fn qt_unquote(v: &str) -> String {
    let v = v
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(v);
    let mut out = String::new();
    let mut chars = v.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('x') => {
                let hex: String = std::iter::from_fn(|| chars.next_if(|c| c.is_ascii_hexdigit()))
                    .take(4)
                    .collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[favorites]\r\nsize=3\r\n1\\name=\r\n1\\color=4294967295\r\n1\\matches=3\r\n1\\error=0\r\n\
2\\name=Pink\r\n2\\color=4294685101\r\n2\\matches=1\r\n2\\error=0\r\n\
3\\name=\"\\xd770\\xc0c9\"\r\n3\\color=4294951349\r\n3\\matches=2\r\n3\\error=2\r\n";

    #[test]
    fn reads_madye_favorites() {
        let r = parse_favorites(SAMPLE);
        assert!(r.skipped.is_empty());
        assert_eq!(r.targets.len(), 3);
        assert_eq!(r.targets[0].colors, vec![Rgb::new(255, 255, 255)]);
        assert_eq!(r.targets[0].matches, 3);
        assert_eq!(r.targets[1].name, "Pink");
        assert_eq!(r.targets[1].colors[0].hex(), "#FBB1AD");
        assert_eq!(r.targets[2].tolerance, Tolerance::MaxChannel(2));
        assert_eq!(r.targets[2].name, "흰색");
    }

    #[test]
    fn reads_madye_history_db() {
        // Same schema and values as Kiv's madye history.db (rows 4164 and 4166).
        let dir = std::env::temp_dir().join(format!("chromabi-madye-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.db");
        let _ = std::fs::remove_file(&path);
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE v1 (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp INTEGER NOT NULL, \
                 color INTEGER NOT NULL, matches INTEGER NOT NULL, error INTEGER NOT NULL, \
                 color1 INTEGER, color2 INTEGER, color3 INTEGER, color4 INTEGER, color5 INTEGER);
                 INSERT INTO v1 VALUES (4164, 1797839790477, 4294685101, 1, 0, 4293318615, 4289107326, 4294685101, 4289968838, NULL);
                 INSERT INTO v1 VALUES (4166, 1797839812947, 4294685101, 1, 0, 4281611314, 4293849847, 4291247526, 4289023586, 4294685101);",
            )
            .unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        let rows = read_history_db(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before, "read-only");
        assert_eq!(rows.len(), 2);
        let favs = parse_favorites(SAMPLE).targets;
        let h = history_entries(&rows, &favs);
        assert_eq!(h[0].target, "Pink");
        assert_eq!(h[0].unix_time, 1_797_839_790);
        assert_eq!(h[0].results[2], Some(Rgb::new(0xFB, 0xB1, 0xAD)));
        assert_eq!(h[0].results[4], None);
        assert_eq!(h[0].matched, [false, false, true, false, false]);
        assert_eq!(h[1].matched, [false, false, false, false, true]);
        assert_eq!(h[1].source, "madye");
        assert!(read_history_db(&dir.join("missing.db")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
