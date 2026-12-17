use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

mod bookmarks_codec;
mod discovery;
mod readers;
mod registry;

use bookmarks_codec::parse_chromium_bookmarks_json;
pub use bookmarks_codec::{export_netscape_bookmarks_html, parse_netscape_bookmarks_html};
pub use discovery::detect_installed_browsers;
#[cfg(test)]
use discovery::{discover_chromium_profiles, discover_gecko_profiles};
#[cfg(test)]
use readers::{read_gecko_bookmarks, read_gecko_history};
use readers::{read_chromium_history, read_gecko_places};
#[cfg(test)]
use registry::parse_command_exe_path;

const DEFAULT_HISTORY_IMPORT_LIMIT: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowserEngineKind {
    Chromium,
    Gecko,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBrowser {
    pub id: String,
    pub name: String,
    pub browser_name: String,
    pub profile_name: String,
    pub kind: BrowserEngineKind,
    pub detected_via: String,
    pub exe_path: Option<String>,
    pub profile_dir: String,
    pub bookmarks_path: Option<String>,
    pub bookmarks_size: u64,
    pub history_path: Option<String>,
    pub history_size: u64,
}

#[allow(clippy::type_complexity)]
pub fn import_from_detected_browser(
    browser: &DetectedBrowser,
    want_bookmarks: bool,
    want_history: bool,
) -> Result<(Vec<(String, String, String)>, Vec<(String, String, i64, i64)>), String> {
    let mut bookmarks = Vec::new();
    let mut history = Vec::new();

    match browser.kind {
        BrowserEngineKind::Chromium => {
            if want_bookmarks {
                if let Some(ref p) = browser.bookmarks_path {
                    let raw = std::fs::read_to_string(p)
                        .map_err(|e| format!("Không đọc được dấu trang {}: {}", browser.name, e))?;
                    bookmarks = parse_chromium_bookmarks_json(&raw)?;
                }
            }
            if want_history {
                if let Some(ref p) = browser.history_path {
                    history = read_chromium_history(Path::new(p), DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
            }
        }
        BrowserEngineKind::Gecko => {
            let bm_path = want_bookmarks
                .then_some(browser.bookmarks_path.as_deref())
                .flatten();
            let hist_path = want_history
                .then_some(browser.history_path.as_deref())
                .flatten();
            match (bm_path, hist_path) {
                (Some(bp), Some(hp)) if bp == hp => {
                    return read_gecko_places(
                        Path::new(bp),
                        true,
                        true,
                        DEFAULT_HISTORY_IMPORT_LIMIT,
                    );
                }
                (Some(bp), Some(hp)) => {
                    (bookmarks, _) =
                        read_gecko_places(Path::new(bp), true, false, DEFAULT_HISTORY_IMPORT_LIMIT)?;
                    (_, history) =
                        read_gecko_places(Path::new(hp), false, true, DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
                (Some(bp), None) => {
                    (bookmarks, _) =
                        read_gecko_places(Path::new(bp), true, false, DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
                (None, Some(hp)) => {
                    (_, history) =
                        read_gecko_places(Path::new(hp), false, true, DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
                (None, None) => {}
            }
        }
    }

    Ok((bookmarks, history))
}

pub fn default_export_path() -> PathBuf {
    let stamp = Local::now().format("%Y%m%d").to_string();
    let filename = format!("ferox-bookmarks-{}.html", stamp);
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let dl = profile.join("Downloads");
        if dl.is_dir() {
            return dl.join(filename);
        }
        return profile.join(filename);
    }
    PathBuf::from(filename)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::BookmarkItem;
    use rusqlite::Connection;

    #[test]
    fn test_parse_chromium_bookmarks_json_nested_and_filtered() {
        let sample = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/" },
                        { "type": "url", "name": "Bookmarklet", "url": "javascript:alert(1)" },
                        {
                            "type": "folder",
                            "name": "Dev",
                            "children": [
                                { "type": "url", "name": "GitHub", "url": "https://github.com/" }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "name": "Other bookmarks",
                    "children": []
                }
            }
        }"#;

        let parsed = parse_chromium_bookmarks_json(sample).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0],
            (
                "Rust".to_string(),
                "https://www.rust-lang.org/".to_string(),
                "Bookmarks bar".to_string()
            )
        );
        assert_eq!(
            parsed[1],
            (
                "GitHub".to_string(),
                "https://github.com/".to_string(),
                "Dev".to_string()
            )
        );
    }

    #[test]
    fn test_netscape_html_export_import_roundtrip() {
        let items = vec![
            BookmarkItem {
                id: 1,
                title: "Docs & Guides <Ferox>".to_string(),
                url: "https://example.com/?a=1&b=2".to_string(),
                folder: "Work".to_string(),
                created_at: 1700000000,
            },
            BookmarkItem {
                id: 2,
                title: "Rust".to_string(),
                url: "https://www.rust-lang.org/".to_string(),
                folder: "Thanh dấu trang".to_string(),
                created_at: 1700000001,
            },
        ];

        let html = export_netscape_bookmarks_html(&items);
        let parsed = parse_netscape_bookmarks_html(&html);
        assert_eq!(parsed.len(), 2);
        assert!(parsed.iter().any(|(t, u, f)| {
            t == "Docs & Guides <Ferox>" && u == "https://example.com/?a=1&b=2" && f == "Work"
        }));
        assert!(parsed.iter().any(|(t, u, f)| {
            t == "Rust" && u == "https://www.rust-lang.org/" && f == "Thanh dấu trang"
        }));
    }

    #[test]
    fn test_read_chromium_history_and_gecko_places() {
        let dir = std::env::temp_dir().join(format!("ferox_imp_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let chrom_path = dir.join("History");
        {
            let c = Connection::open(&chrom_path).unwrap();
            c.execute_batch(
                "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
                 INSERT INTO urls VALUES(1, 'https://rust-lang.org/', 'Rust', 4, 1, 13380000000000000, 0);
                 INSERT INTO urls VALUES(2, 'https://hidden.example/', 'Hidden', 1, 0, 13380000000000000, 1);
                 INSERT INTO urls VALUES(3, 'chrome://settings', 'Settings', 2, 0, 13380000000000000, 0);",
            )
            .unwrap();
        }
        let chrom_hist = read_chromium_history(&chrom_path, 50).unwrap();
        assert_eq!(chrom_hist.len(), 1);
        assert_eq!(chrom_hist[0].0, "Rust");
        assert_eq!(chrom_hist[0].1, "https://rust-lang.org/");
        assert_eq!(chrom_hist[0].2, 4);
        assert_eq!(
            chrom_hist[0].3,
            (13_380_000_000_000_000i64 - 11_644_473_600_000_000i64) / 1_000_000
        );

        let places_path = dir.join("places.sqlite");
        {
            let c = Connection::open(&places_path).unwrap();
            c.execute_batch(
                "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, hidden INTEGER, last_visit_date INTEGER);
                 CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT);
                 INSERT INTO moz_places VALUES(10, 'https://zen-browser.app/', 'Zen', 7, 0, 1734000000000000);
                 INSERT INTO moz_places VALUES(11, 'about:config', 'Config', 3, 0, 1734000000000000);
                 INSERT INTO moz_bookmarks VALUES(1, 2, NULL, 0, 'toolbar');
                 INSERT INTO moz_bookmarks VALUES(2, 1, 10, 1, 'Zen Browser');
                 INSERT INTO moz_bookmarks VALUES(3, 1, 11, 1, 'Ignored About');",
            )
            .unwrap();
        }
        let gecko_bms = read_gecko_bookmarks(&places_path).unwrap();
        assert_eq!(gecko_bms.len(), 1);
        assert_eq!(
            gecko_bms[0],
            (
                "Zen Browser".to_string(),
                "https://zen-browser.app/".to_string(),
                "Thanh dấu trang".to_string()
            )
        );
        let gecko_hist = read_gecko_history(&places_path, 50).unwrap();
        assert_eq!(gecko_hist.len(), 1);
        assert_eq!(
            gecko_hist[0],
            ("Zen".to_string(), "https://zen-browser.app/".to_string(), 7, 1734000000)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_command_exe_path() {
        assert_eq!(
            parse_command_exe_path(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#
            ),
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string())
        );
        assert_eq!(
            parse_command_exe_path(
                r#"C:\Apps\Comet\Application\comet.exe --profile-directory=Default"#
            ),
            Some(r"C:\Apps\Comet\Application\comet.exe".to_string())
        );
        assert_eq!(parse_command_exe_path("   "), None);
    }

    #[test]
    fn test_discover_chromium_multi_profile_with_local_state() {
        let dir = std::env::temp_dir().join(format!("ferox_chrom_prof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Default")).unwrap();
        std::fs::create_dir_all(dir.join("Profile 1")).unwrap();
        std::fs::create_dir_all(dir.join("Guest Profile")).unwrap();

        std::fs::write(
            dir.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"gaia_name":"Work Account"}}}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("Default").join("Bookmarks"), r#"{"roots":{}}"#).unwrap();
        std::fs::write(dir.join("Default").join("History"), b"sqlite-stub").unwrap();
        std::fs::write(dir.join("Profile 1").join("History"), b"sqlite-stub-2").unwrap();
        std::fs::write(dir.join("Guest Profile").join("History"), b"ignored").unwrap();

        let profiles = discover_chromium_profiles(&dir);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].key, "Default");
        assert_eq!(profiles[0].profile_name, "Personal");
        assert!(profiles[0].bookmarks_path.is_some());
        assert!(profiles[0].history_path.is_some());
        assert_eq!(profiles[1].key, "Profile 1");
        assert_eq!(profiles[1].profile_name, "Work Account");
        assert!(profiles[1].bookmarks_path.is_none());
        assert!(profiles[1].history_path.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_discover_gecko_profiles_ini_and_fallback() {
        let dir = std::env::temp_dir().join(format!("ferox_gecko_prof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p1 = dir.join("Profiles").join("abc.default-release");
        let p2 = dir.join("Profiles").join("xyz.extra");
        std::fs::create_dir_all(&p1).unwrap();
        std::fs::create_dir_all(&p2).unwrap();

        std::fs::write(p1.join("places.sqlite"), b"gecko-places-1").unwrap();
        std::fs::write(p2.join("places.sqlite"), b"gecko-places-2-larger").unwrap();
        std::fs::write(
            dir.join("profiles.ini"),
            "[Profile0]\nName=Main Zen\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n",
        )
        .unwrap();

        let profiles = discover_gecko_profiles(&dir);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].profile_name, "Main Zen");
        assert!(profiles[0].is_default);
        assert_eq!(profiles[1].profile_name, "xyz.extra");
        assert!(!profiles[1].is_default);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_detect_installed_browsers_runs_cleanly() {
        let detected = detect_installed_browsers();
        for b in &detected {
            assert!(!b.id.is_empty());
            assert!(!b.name.is_empty());
            assert!(b.bookmarks_path.is_some() || b.history_path.is_some());
            assert!(!b.browser_name.to_ascii_lowercase().contains("ferox"));
            println!(
                "[DETECT] {} | id={} | via={} | bm={:?} ({}) | hist={:?} ({})",
                b.name,
                b.id,
                b.detected_via,
                b.bookmarks_path,
                b.bookmarks_size,
                b.history_path,
                b.history_size
            );
        }
    }
}
