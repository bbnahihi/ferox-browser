use std::path::Path;
use rusqlite::{params, Connection, Result};

use crate::ipc::BrowserSettings;

mod browser_state;
mod browsing;
mod schema;

#[derive(Debug, Clone)]
pub struct StoredSessionTab {
    pub title: String,
    pub url: String,
    pub is_pinned: bool,
    pub is_active: bool,
    pub workspace_id: String,
    pub group_name: String,
    pub group_color: String,
}

#[derive(Debug, Clone)]
pub struct StoredClosedTab {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub is_pinned: bool,
    pub workspace_id: String,
    pub group_name: String,
    pub group_color: String,
    pub closed_at: i64,
}

#[derive(Debug, Clone)]
pub struct ExtensionMeta {
    pub id: String,
    pub install_path: String,
    pub pinned: bool,
}

#[derive(Debug, Clone)]
pub struct FilterListPref {
    pub id: String,
    pub enabled: bool,
    pub rule_count: usize,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct StoredWebPanel {
    pub id: String,
    pub title: String,
    pub url: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone)]
pub struct StoredPassword {
    pub id: i64,
    pub origin: String,
    pub username: String,
    pub password_enc: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct SyncTombstone {
    pub entity: String,
    pub item_key: String,
    pub deleted_at: i64,
}

pub fn password_tombstone_key(origin: &str, username: &str) -> String {
    format!("{}\0{}", origin.trim(), username.trim())
}

pub struct Storage {
    pub(super) conn: Connection,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -4000)?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    fn get_kv(&self, key: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .ok()
    }

    fn set_kv(&self, key: &str, value: &str) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        stmt.execute(params![key, value])?;
        Ok(())
    }

    fn delete_kv(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn load_settings(&self) -> BrowserSettings {
        self.get_kv("browser_settings")
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &BrowserSettings) -> Result<()> {
        let json = serde_json::to_string(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.set_kv("browser_settings", &json)
    }

    pub fn get_total_blocked(&self) -> u64 {
        self.get_kv("total_blocked")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    }

    pub fn set_total_blocked(&self, total: u64) {
        let _ = self.set_kv("total_blocked", &total.to_string());
    }

    /// Makes the next start reopen the session once, even when session restore is off.
    pub fn set_crash_restore(&self) {
        let _ = self.set_kv("crash_restore", "1");
    }

    pub fn take_crash_restore(&self) -> bool {
        let pending = self.get_kv("crash_restore").is_some();
        if pending {
            let _ = self.delete_kv("crash_restore");
        }
        pending
    }

    pub fn get_pin_hash(&self) -> Option<String> {
        self.get_kv("browser_pin_hash")
            .filter(|s| !s.trim().is_empty())
    }

    pub fn set_pin_hash(&self, hash: Option<&str>) -> Result<()> {
        match hash {
            Some(h) if !h.trim().is_empty() => self.set_kv("browser_pin_hash", h),
            _ => self.delete_kv("browser_pin_hash"),
        }
    }

    pub fn get_vault_key_record_raw(&self) -> Option<String> {
        self.get_kv("vault_dek_v1")
            .filter(|s| !s.trim().is_empty())
    }

    pub fn set_vault_key_record_if_absent(&self, json: &str) -> Result<bool> {
        let rows = self.conn.execute(
            "INSERT OR IGNORE INTO settings(key, value) VALUES('vault_dek_v1', ?1)",
            params![json],
        )?;
        Ok(rows > 0)
    }

    pub fn set_pin_and_vault_atomically(
        &self,
        pin_hash: Option<&str>,
        vault_json: &str,
    ) -> Result<()> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let res = (|| -> Result<()> {
            match pin_hash {
                Some(h) if !h.trim().is_empty() => {
                    self.conn.execute(
                        "INSERT INTO settings(key, value) VALUES('browser_pin_hash', ?1)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        params![h],
                    )?;
                }
                _ => {
                    self.conn.execute(
                        "DELETE FROM settings WHERE key = 'browser_pin_hash'",
                        [],
                    )?;
                }
            }
            self.conn.execute(
                "INSERT INTO settings(key, value) VALUES('vault_dek_v1', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![vault_json],
            )?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                if let Err(e) = self.conn.execute_batch("COMMIT") {
                    let _ = self.conn.execute_batch("ROLLBACK");
                    return Err(e);
                }
                Ok(())
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{DownloadItem, WorkspaceInfo};

    #[test]
    fn test_history_and_bookmarks_crud() {
        let db = Storage::open_in_memory().unwrap();
        db.record_history("https://example.com/", "Example").unwrap();
        db.record_history("https://example.com/", "Example Updated").unwrap();
        db.record_history("ferox://newtab", "New Tab").unwrap(); // excluded

        let hist = db.list_history(20);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].title, "Example Updated");
        assert_eq!(hist[0].visit_count, 2);

        let added = db.toggle_bookmark("Example", "https://example.com/").unwrap();
        assert!(added);
        assert!(db.is_bookmarked("https://example.com/"));
        let bms = db.list_bookmarks();
        assert_eq!(bms.len(), 1);

        let removed = db.toggle_bookmark("Example", "https://example.com/").unwrap();
        assert!(!removed);
        assert!(!db.is_bookmarked("https://example.com/"));

        db.record_history("data:text/html,<script>", "Data URI").unwrap();
        db.record_history("javascript:alert(1)", "JS URI").unwrap();
        assert_eq!(db.list_history(20).len(), 1);

        db.add_bookmark_with_folder("Rust", "https://rust-lang.org", "Dev")
            .unwrap();
        db.add_bookmark_with_folder("Docs", "https://docs.rs", "Dev")
            .unwrap();
        db.add_bookmark_with_folder("News", "https://news.ycombinator.com", "Reading")
            .unwrap();
        let all = db.list_bookmarks();
        assert_eq!(all.len(), 3);
        let rust_id = all.iter().find(|b| b.title == "Rust").unwrap().id;
        db.update_bookmark(rust_id, "Rust Lang", "https://www.rust-lang.org/", "Systems")
            .unwrap();
        assert_eq!(
            db.rename_bookmark_folder("Dev", "Development").unwrap(),
            1
        );
        let docs_item = db
            .list_bookmarks()
            .into_iter()
            .find(|b| b.title == "Docs")
            .unwrap();
        assert_eq!(docs_item.folder, "Development");
        assert_eq!(db.delete_bookmarks_batch(&[docs_item.id]).unwrap(), 1);
        assert_eq!(db.delete_bookmark_folder("Reading").unwrap(), 1);
        assert_eq!(db.list_bookmarks().len(), 1);
    }

    #[test]
    fn test_settings_and_session_tabs() {
        let db = Storage::open_in_memory().unwrap();
        let s = BrowserSettings {
            language: "en".into(),
            tab_sleep_minutes: 5,
            ..BrowserSettings::default()
        };
        db.save_settings(&s).unwrap();
        let loaded = db.load_settings();
        assert_eq!(loaded.language, "en");
        assert_eq!(loaded.tab_sleep_minutes, 5);

        db.save_session_tabs(&[
            StoredSessionTab {
                title: "Rust".into(),
                url: "https://www.rust-lang.org/".into(),
                is_pinned: true,
                is_active: false,
                workspace_id: "default".into(),
                group_name: String::new(),
                group_color: String::new(),
            },
            StoredSessionTab {
                title: "New Tab".into(),
                url: "ferox://newtab".into(),
                is_pinned: false,
                is_active: true,
                workspace_id: "work".into(),
                group_name: "Docs".into(),
                group_color: "#22c55e".into(),
            },
        ])
        .unwrap();
        let tabs = db.load_session_tabs();
        assert_eq!(tabs.len(), 2);
        assert!(tabs[0].is_pinned);
        assert!(tabs[1].is_active);
        assert_eq!(tabs[1].workspace_id, "work");
        assert_eq!(tabs[1].group_name, "Docs");
        assert_eq!(tabs[1].group_color, "#22c55e");
    }

    #[test]
    fn test_downloads_and_adblock_rules() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_download(&DownloadItem {
            id: 42,
            filename: "installer.exe".into(),
            url: "https://example.com/installer.exe".into(),
            save_path: "C:\\Downloads\\installer.exe".into(),
            total_bytes: 1024,
            received_bytes: 512,
            state: "in_progress".into(),
            can_resume: false,
            started_at: 1000,
            risk_level: "danger".into(),
            risk_reason: String::new(),
        })
        .unwrap();
        let dls = db.list_downloads();
        assert_eq!(dls.len(), 1);
        assert_eq!(dls[0].received_bytes, 512);

        db.set_whitelisted("Example.COM", true).unwrap();
        assert_eq!(db.list_whitelist(), vec!["example.com".to_string()]);
        db.add_custom_rule("||badads.example^").unwrap();
        assert_eq!(db.list_custom_rules().len(), 1);
    }

    #[test]
    fn test_update_history_title_preserves_visit_count() {
        let db = Storage::open_in_memory().unwrap();
        db.record_history("https://example.org/post", "Loading").unwrap();
        db.update_history_title("https://example.org/post", "Full Article Title").unwrap();
        db.update_history_title("ferox://newtab", "Ignored").unwrap();

        let hist = db.list_history(10);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].title, "Full Article Title");
        assert_eq!(hist[0].visit_count, 1);
    }

    #[test]
    fn test_workspaces_permissions_and_batch_bookmarks() {
        let db = Storage::open_in_memory().unwrap();
        let ws = db.list_workspaces();
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].id, "default");

        db.upsert_workspace(
            &WorkspaceInfo {
                id: "work".into(),
                name: "Work".into(),
                icon: "briefcase".into(),
                color: "#22c55e".into(),
                isolated: true,
            },
            1,
        )
        .unwrap();
        let ws_after = db.list_workspaces();
        assert_eq!(ws_after.len(), 2);
        assert!(ws_after.iter().find(|w| w.id == "work").unwrap().isolated);
        assert!(!ws_after.iter().find(|w| w.id == "default").unwrap().isolated);
        db.delete_workspace("work").unwrap();
        assert_eq!(db.list_workspaces().len(), 1);

        db.set_site_permission("https://meet.google.com", "camera", "allow")
            .unwrap();
        db.set_site_permission("https://meet.google.com", "microphone", "deny")
            .unwrap();
        let perms = db.get_site_permissions_for_origin("https://meet.google.com");
        assert_eq!(perms.len(), 5);
        assert_eq!(perms.iter().find(|p| p.kind == "camera").unwrap().state, "allow");
        assert_eq!(perms.iter().find(|p| p.kind == "microphone").unwrap().state, "deny");
        assert_eq!(perms.iter().find(|p| p.kind == "notifications").unwrap().state, "ask");

        db.set_site_permission("https://meet.google.com", "camera", "ask")
            .unwrap();
        assert_eq!(db.list_all_site_permissions().len(), 1);

        let inserted = db
            .import_bookmarks_batch(&[
                ("Rust".into(), "https://www.rust-lang.org/".into(), "Dev".into()),
                ("Rust Dup".into(), "https://www.rust-lang.org/".into(), "Dev".into()),
                ("Docs".into(), "https://docs.rs/".into(), "Dev".into()),
            ])
            .unwrap();
        assert_eq!(inserted, 2);
        assert_eq!(db.list_bookmarks().len(), 2);

        let hist_n = db
            .import_history_batch(&[
                ("Example".into(), "https://example.com/".into(), 5, 1700000100),
                ("Internal".into(), "chrome://settings".into(), 1, 1700000100),
                ("Example Newer".into(), "https://example.com/".into(), 3, 1700000200),
            ])
            .unwrap();
        assert_eq!(hist_n, 2);
        let hist = db.list_history(10);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].title, "Example Newer");
        assert_eq!(hist[0].visit_count, 5);
        assert_eq!(hist[0].visited_at, 1700000200);
    }

    #[test]
    fn test_fts5_history_and_bookmarks_search_and_rebuild() {
        // Simulate a pre-existing DB created before FTS5 tables/triggers existed.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                visit_count INTEGER NOT NULL DEFAULT 1,
                visited_at INTEGER NOT NULL
            );
            CREATE TABLE bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                folder TEXT NOT NULL DEFAULT 'Thanh dấu trang',
                created_at INTEGER NOT NULL
            );
            INSERT INTO history(url, title, visit_count, visited_at)
            VALUES('https://doc.rust-lang.org/book/', 'The Rust Programming Language', 3, 1700000000);
            INSERT INTO bookmarks(title, url, folder, created_at)
            VALUES('Rust Docs', 'https://docs.rs/', 'Development', 1700000000);
            ",
        )
        .unwrap();

        let db = Storage { conn };
        db.init_schema().unwrap();

        // Pre-existing rows are searchable after rebuild.
        let pre_hist = db.search_history("rust", 10);
        assert_eq!(pre_hist.len(), 1);
        assert_eq!(pre_hist[0].title, "The Rust Programming Language");

        let pre_bm = db.search_bookmarks("docs", 10).unwrap();
        assert_eq!(pre_bm.len(), 1);
        assert_eq!(pre_bm[0].url, "https://docs.rs/");

        // Incremental insert, update, and delete stay in sync.
        db.record_history("https://example.com/foo:bar?baz=1", "Special Query Page")
            .unwrap();
        db.record_history("https://mozilla.org/en-US/", "MDN Web Docs")
            .unwrap();

        let mdn = db.search_history("mdn web", 10);
        assert_eq!(mdn.len(), 1);
        assert_eq!(mdn[0].url, "https://mozilla.org/en-US/");

        // Special characters (like foo:bar?baz) do not fail FTS5 and find matches.
        let special = db.search_history("foo:bar?baz", 10);
        assert_eq!(special.len(), 1);
        assert_eq!(special[0].url, "https://example.com/foo:bar?baz=1");

        // Punctuation-only query falls back cleanly to LIKE.
        let punct = db.search_history("://", 10);
        assert_eq!(punct.len(), 3);

        // Delete removes item from FTS5 index too.
        db.delete_history_item(special[0].id).unwrap();
        assert!(db.search_history("foo:bar?baz", 10).is_empty());

        // Update title & clear_history keep FTS5 synchronized.
        db.update_history_title("https://mozilla.org/en-US/", "Developer Network")
            .unwrap();
        assert!(db.search_history("mdn", 10).is_empty());
        assert_eq!(db.search_history("developer network", 10).len(), 1);
        db.clear_history().unwrap();
        assert!(db.search_history("rust", 10).is_empty());

        // Bookmarks incremental insert/delete + special characters + punctuation fallback.
        db.add_bookmark("Issue Tracker", "https://github.com/org/repo?foo:bar?baz")
            .unwrap();
        let bm_special = db.search_bookmarks("foo:bar?baz", 10).unwrap();
        assert_eq!(bm_special.len(), 1);
        assert_eq!(bm_special[0].title, "Issue Tracker");

        let bm_punct = db.search_bookmarks("?foo:", 10).unwrap();
        assert_eq!(bm_punct.len(), 1);

        db.delete_bookmark(bm_special[0].id).unwrap();
        assert!(db.search_bookmarks("foo:bar?baz", 10).unwrap().is_empty());
    }

    #[test]
    fn test_favicon_cache_and_size_cap() {
        let db = Storage::open_in_memory().unwrap();
        db.save_favicon("  Example.COM ", "data:image/png;base64,AAAA")
            .unwrap();
        db.save_favicon("", "data:image/png;base64,IGNORED")
            .unwrap();
        db.save_favicon("empty.com", "   ").unwrap();

        let oversized = format!("data:image/png;base64,{}", "A".repeat(256 * 1024));
        db.save_favicon("too-big.example", &oversized).unwrap();

        let favicons = db.list_favicons(10).unwrap();
        assert_eq!(favicons.len(), 1);
        assert_eq!(favicons[0].0, "example.com");
        assert_eq!(favicons[0].1, "data:image/png;base64,AAAA");

        // Updating existing host replaces data URL.
        db.save_favicon("example.com", "data:image/png;base64,BBBB")
            .unwrap();
        let updated = db.list_favicons(10).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].1, "data:image/png;base64,BBBB");
    }

    #[test]
    fn test_web_panels_defaults_and_crud() {
        let db = Storage::open_in_memory().unwrap();
        let panels = db.list_web_panels().unwrap();
        assert_eq!(panels.len(), 5);
        assert_eq!(panels[0].title, "Wikipedia");
        assert_eq!(panels[0].url, "https://en.wikipedia.org");
        assert_eq!(panels[1].title, "GitHub");
        assert_eq!(panels[2].title, "DuckDuckGo");
        assert_eq!(panels[3].title, "DevDocs");
        assert_eq!(panels[4].title, "MDN");

        db.upsert_web_panel(&StoredWebPanel {
            id: "rust".into(),
            title: "Rust Docs".into(),
            url: "https://doc.rust-lang.org".into(),
            sort_order: 5,
        })
        .unwrap();
        assert_eq!(db.list_web_panels().unwrap().len(), 6);

        db.upsert_web_panel(&StoredWebPanel {
            id: "rust".into(),
            title: "Rust Book".into(),
            url: "https://doc.rust-lang.org/book/".into(),
            sort_order: 0,
        })
        .unwrap();
        let after_update = db.list_web_panels().unwrap();
        let rust_panel = after_update.iter().find(|p| p.id == "rust").unwrap();
        assert_eq!(rust_panel.title, "Rust Book");
        assert_eq!(rust_panel.url, "https://doc.rust-lang.org/book/");
        assert_eq!(rust_panel.sort_order, 0);

        db.remove_web_panel("rust").unwrap();
        assert_eq!(db.list_web_panels().unwrap().len(), 5);
    }

    #[test]
    fn test_clear_downloads_preserves_active_and_pending() {
        let db = Storage::open_in_memory().unwrap();
        for (id, st) in [(1, "completed"), (2, "paused"), (3, "pending_confirm")] {
            db.upsert_download(&DownloadItem {
                id,
                filename: format!("f{id}.bin"),
                url: format!("https://example.com/{id}.bin"),
                save_path: format!("C:\\dl\\f{id}.bin"),
                total_bytes: 100,
                received_bytes: 50,
                state: st.into(),
                can_resume: st == "paused",
                started_at: id as i64,
                risk_level: "safe".into(),
                risk_reason: String::new(),
            })
            .unwrap();
        }
        db.clear_downloads().unwrap();
        let rem = db.list_downloads();
        assert_eq!(rem.len(), 2);
        assert!(rem.iter().any(|d| d.state == "paused"));
        assert!(rem.iter().any(|d| d.state == "pending_confirm"));
    }

    #[test]
    fn test_saved_passwords_crud_and_origin_lookup() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_saved_password("https://example.com", "alice", "dpapi:enc1")
            .unwrap();
        db.upsert_saved_password("https://example.com", "alice", "dpapi:enc2")
            .unwrap();
        db.upsert_saved_password("https://other.org", "bob", "dpapi:enc3")
            .unwrap();

        let for_ex = db.list_saved_passwords_for_origin("https://example.com");
        assert_eq!(for_ex.len(), 1);
        assert_eq!(for_ex[0].password_enc, "dpapi:enc2");

        let all = db.list_saved_passwords();
        assert_eq!(all.len(), 2);

        db.update_saved_password(for_ex[0].id, "https://example.com", "alice2", "dpapi:enc4")
            .unwrap();
        let fetched = db.get_saved_password_by_id(for_ex[0].id).unwrap();
        assert_eq!(fetched.username, "alice2");
        assert_eq!(fetched.password_enc, "dpapi:enc4");

        db.delete_saved_password(for_ex[0].id).unwrap();
        assert!(db.list_saved_passwords_for_origin("https://example.com").is_empty());
        assert_eq!(db.list_saved_passwords().len(), 1);
    }

    #[test]
    fn test_midword_substring_search_and_omnibox_candidates() {
        let db = Storage::open_in_memory().unwrap();
        db.record_history("https://www.youtube.com/watch?v=123", "Lo-fi Radio")
            .unwrap();
        db.record_history("https://github.com/rust-lang/rust", "Rust GitHub")
            .unwrap();
        db.add_bookmark("GitHub Home", "https://github.com/").unwrap();

        let tube = db.search_history("tube", 10);
        assert_eq!(tube.len(), 1);
        assert_eq!(tube[0].url, "https://www.youtube.com/watch?v=123");

        let hub_hist = db.search_history("hub", 10);
        assert_eq!(hub_hist.len(), 1);
        assert_eq!(hub_hist[0].url, "https://github.com/rust-lang/rust");

        let hub_bm = db.search_bookmarks("hub", 10).unwrap();
        assert_eq!(hub_bm.len(), 1);
        assert_eq!(hub_bm[0].url, "https://github.com/");

        let empty_candidates = db.list_omnibox_history_candidates("", 10);
        assert_eq!(empty_candidates.len(), 2);

        let tube_candidates = db.list_omnibox_history_candidates("tube", 10);
        assert_eq!(tube_candidates.len(), 1);
    }

    #[test]
    fn test_saved_passwords_matching_origin_subdomain_and_isolation() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_saved_password("https://accounts.example.com", "alice", "dpapi:1")
            .unwrap();
        db.upsert_saved_password("https://login.example.com", "bob", "dpapi:2")
            .unwrap();
        db.upsert_saved_password("https://a.github.io", "user_a", "dpapi:3")
            .unwrap();
        db.upsert_saved_password("http://accounts.example.com", "insecure", "dpapi:4")
            .unwrap();

        let matched = db.list_saved_passwords_matching_origin("https://login.example.com");
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].0.username, "bob");
        assert!(matched[0].1); // exact origin first
        assert_eq!(matched[1].0.username, "alice");
        assert!(!matched[1].1); // same-site subdomain second

        // Multi-tenant github.io must NOT share across subdomains
        let gh = db.list_saved_passwords_matching_origin("https://b.github.io");
        assert!(gh.is_empty());

        // HTTP page must NOT receive HTTPS credentials
        let http_only = db.list_saved_passwords_matching_origin("http://login.example.com");
        assert!(http_only.is_empty());
    }

    #[test]
    fn test_site_zoom_and_closed_tabs_persistence() {
        let db = Storage::open_in_memory().unwrap();
        db.set_site_zoom("Example.COM", 1.25).unwrap();
        let zooms = db.list_site_zooms();
        assert_eq!(zooms.get("example.com"), Some(&1.25));
        db.set_site_zoom("example.com", 1.0).unwrap();
        assert!(db.list_site_zooms().is_empty());

        let id1 = db
            .push_closed_tab(&StoredClosedTab {
                id: 0,
                url: "https://one.example.com".into(),
                title: "One".into(),
                is_pinned: false,
                workspace_id: "default".into(),
                group_name: "Dev".into(),
                group_color: "#3b82f6".into(),
                closed_at: 1000,
            })
            .unwrap();
        let id2 = db
            .push_closed_tab(&StoredClosedTab {
                id: 0,
                url: "https://two.example.com".into(),
                title: "Two".into(),
                is_pinned: false,
                workspace_id: "default".into(),
                group_name: String::new(),
                group_color: String::new(),
                closed_at: 1001,
            })
            .unwrap();
        assert_eq!(db.list_closed_tabs(10).len(), 2);
        let popped = db.pop_closed_tab().unwrap();
        assert_eq!(popped.id, id2);
        let taken = db.take_closed_tab(id1).unwrap();
        assert_eq!(taken.url, "https://one.example.com");
        assert!(db.list_closed_tabs(10).is_empty());
    }
}
