//! Saved settings, favorites and history (one JSON file).

use crate::color::Rgb;
use crate::hotkey::Hotkey;
use crate::target::Target;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub hotkey: Hotkey,
    /// Title of the game window.
    pub window_title: String,
    /// How long the mouse button is held down per click.
    pub click_hold_ms: u64,
    /// The monitor runs Windows HDR: allow for shifted capture colors.
    pub hdr: bool,
    pub max_attempts: u32,
    /// Ignore the physical mouse while searching (the hotkey or Esc stop).
    pub lock_mouse: bool,
    pub light_mode: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hotkey: Hotkey::default(),
            window_title: "Mabinogi".into(),
            click_hold_ms: 30,
            hdr: false,
            max_attempts: 500,
            lock_mouse: true,
            light_mode: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub unix_time: u64,
    pub target: String,
    /// `None` where a code wasn't recorded (some madye rows).
    pub results: [Option<Rgb>; 5],
    pub matched: [bool; 5],
    /// 0 when unknown (imported from madye).
    pub attempts: u32,
    /// "" for Chromabi finds, "madye" for imported ones.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppData {
    pub version: u32,
    pub settings: AppSettings,
    pub current: Target,
    pub favorites: Vec<Target>,
    pub history: Vec<HistoryEntry>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            version: 1,
            settings: AppSettings::default(),
            current: Target::default(),
            favorites: Vec::new(),
            history: Vec::new(),
        }
    }
}

pub const HISTORY_LIMIT: usize = 10_000;

const FILE_NAME: &str = "chromabi.json";
/// The app was called MabiDye up to 0.1.0-test.10.
const OLD_FILE_NAME: &str = "mabidye.json";

/// Where everything is saved: `%APPDATA%\Chromabi\chromabi.json`, wherever
/// the exe is. `CHROMABI_DATA` overrides it. Decided once per launch.
pub fn default_path() -> PathBuf {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        if let Some(p) = std::env::var_os("CHROMABI_DATA") {
            return PathBuf::from(p);
        }
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        let exe = std::env::current_exe().ok();
        data_path(&appdata, exe.as_deref().and_then(Path::parent))
    })
    .clone()
}

/// The data file under `appdata`. If there's none yet, data from test builds
/// is copied in, newest layout first: next to the exe (tests 10 and 11), then
/// MabiDye's folder. The old files are left alone.
fn data_path(appdata: &Path, exe_dir: Option<&Path>) -> PathBuf {
    let path = appdata.join("Chromabi").join(FILE_NAME);
    if path.exists() {
        return path;
    }
    let old = exe_dir
        .into_iter()
        .flat_map(|d| [d.join(FILE_NAME), d.join(OLD_FILE_NAME)])
        .chain([appdata.join("MabiDye").join(OLD_FILE_NAME)])
        .find(|p| p.exists());
    if let (Some(old), Some(dir)) = (old, path.parent()) {
        // Copy under a temporary name, so a failure halfway never leaves a
        // partial data file behind.
        let tmp = path.with_extension("json.tmp");
        let _ = std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::copy(&old, &tmp))
            .and_then(|_| std::fs::rename(&tmp, &path));
    }
    path
}

/// Loads saved data. A damaged file is kept as `.bad` and defaults are used,
/// with a message for the user.
pub fn load(path: &Path) -> (AppData, Option<String>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (AppData::default(), None);
    };
    match serde_json::from_slice::<AppData>(&bytes) {
        Ok(d) => (d, None),
        Err(e) => {
            let bad = path.with_extension("json.bad");
            let _ = std::fs::rename(path, &bad);
            (
                AppData::default(),
                Some(format!(
                    "Saved data couldn't be read ({e}); kept a copy at {}.",
                    bad.display()
                )),
            )
        }
    }
}

/// Writes atomically (temp file, then rename).
pub fn save(path: &Path, data: &AppData) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Adds imported favorites, skipping exact duplicates. Returns how many were added.
pub fn merge_favorites(into: &mut Vec<Target>, new: Vec<Target>) -> usize {
    let mut added = 0;
    for t in new {
        if !into.contains(&t) {
            into.push(t);
            added += 1;
        }
    }
    added
}

/// Adds imported history, skipping entries already present, newest first.
/// Returns how many were added.
pub fn merge_history(into: &mut Vec<HistoryEntry>, new: Vec<HistoryEntry>) -> usize {
    let seen: std::collections::HashSet<(u64, [Option<Rgb>; 5])> =
        into.iter().map(|h| (h.unix_time, h.results)).collect();
    let before = into.len();
    let mut fresh: Vec<HistoryEntry> = new
        .into_iter()
        .filter(|h| !seen.contains(&(h.unix_time, h.results)))
        .collect();
    fresh.dedup_by_key(|h| (h.unix_time, h.results));
    into.extend(fresh);
    into.sort_by(|a, b| b.unix_time.cmp(&a.unix_time));
    into.truncate(HISTORY_LIMIT);
    into.len().saturating_sub(before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Tolerance;

    #[test]
    fn round_trip_and_damaged_file() {
        let dir = std::env::temp_dir().join(format!("chromabi-store-{}", std::process::id()));
        let path = dir.join("chromabi.json");
        let mut d = AppData::default();
        let mut t = Target::single(Rgb::new(0xFB, 0xB1, 0xAD), 2, Tolerance::DeltaE(1.5));
        t.name = "Pink".into();
        t.colors.push(Rgb::new(1, 2, 3));
        t.required[2] = true;
        d.favorites.push(t.clone());
        d.settings.hdr = true;
        d.settings.hotkey = Hotkey::parse("F8").unwrap();
        save(&path, &d).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"#FBB1AD\"") && text.contains("deltaE"),
            "{text}"
        );
        assert_eq!(load(&path), (d.clone(), None));
        // Old/partial files fill in defaults.
        std::fs::write(&path, r#"{"settings":{"hdr":true}}"#).unwrap();
        let (p, msg) = load(&path);
        assert!(msg.is_none() && p.settings.hdr && p.settings.window_title == "Mabinogi");
        assert_eq!(p.settings.hotkey, Hotkey::default());
        std::fs::write(&path, "{broken").unwrap();
        let (p, msg) = load(&path);
        assert_eq!(p, AppData::default());
        assert!(msg.unwrap().contains(".bad"));
        assert!(path.with_extension("json.bad").exists());
        // History written before results became optional still loads.
        std::fs::write(
            &path,
            r##"{"history":[{"unixTime":5,"target":"x","results":["#FFFFFF","#000000","#FFFFFF","#000000","#FFFFFF"],"matched":[true,false,true,false,true],"attempts":2}]}"##,
        )
        .unwrap();
        let (p, msg) = load(&path);
        assert!(msg.is_none());
        assert_eq!(p.history[0].results[1], Some(Rgb::new(0, 0, 0)));
        assert_eq!(p.history[0].source, "");
        let mut favs = vec![t.clone()];
        assert_eq!(merge_favorites(&mut favs, vec![t, Target::default()]), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn data_lives_in_appdata() {
        let root = std::env::temp_dir().join(format!("chromabi-data-{}", std::process::id()));
        let (app, appdata) = (root.join("app"), root.join("appdata"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(appdata.join("MabiDye")).unwrap();
        let path = appdata.join("Chromabi").join("chromabi.json");
        let read = || std::fs::read_to_string(&path).unwrap();
        let locate = || assert_eq!(data_path(&appdata, Some(&app)), path);
        // Fresh start: nothing to copy, nothing created next to the app.
        locate();
        assert!(!path.exists());
        assert_eq!(std::fs::read_dir(&app).unwrap().count(), 0);
        // Older data is copied in, the newest layout first, and kept.
        for (old, text) in [
            (appdata.join("MabiDye").join("mabidye.json"), "MabiDye"),
            (app.join("mabidye.json"), "test 10"),
            (app.join("chromabi.json"), "test 11"),
        ] {
            let _ = std::fs::remove_file(&path);
            std::fs::write(&old, text).unwrap();
            locate();
            assert_eq!(read(), text);
            assert!(old.exists());
        }
        // Once there, the AppData file is the only one used.
        std::fs::write(&path, "current").unwrap();
        locate();
        assert_eq!(read(), "current");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn history_merge_dedupes_and_sorts() {
        let e = |t: u64| HistoryEntry {
            unix_time: t,
            target: "x".into(),
            results: [Some(Rgb::new(t as u8, 0, 0)), None, None, None, None],
            matched: [true, false, false, false, false],
            attempts: 0,
            source: "madye".into(),
        };
        let mut h = vec![e(5)];
        assert_eq!(merge_history(&mut h, vec![e(3), e(5), e(9), e(9)]), 2);
        assert_eq!(
            h.iter().map(|x| x.unix_time).collect::<Vec<_>>(),
            vec![9, 5, 3]
        );
        assert_eq!(merge_history(&mut h, vec![e(3)]), 0);
    }
}
