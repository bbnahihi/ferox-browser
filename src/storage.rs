use std::collections::HashMap;
use std::path::Path;
use chrono::Utc;
use rusqlite::{params, Connection, Result};

use crate::ipc::{
    BookmarkItem, BrowserSettings, CustomRuleItem, DownloadItem, HistoryItem, SitePermissionItem,
    WorkspaceInfo,
};

pub const PERMISSION_KINDS: [&str; 5] = [
    "camera",
    "microphone",
    "geolocation",
    "notifications",
    "clipboard_read",
];

#[derive(Debug, Clone)]
pub struct StoredSessionTab {
    pub title: String,
    pub url: String,
    pub is_pinned: bool,
    pub is_active: bool,
    pub workspace_id: String,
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

pub struct Storage {
    conn: Connection,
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
        conn.pragma_update(None, "busy_timeout", 3000)?;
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

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                visit_count INTEGER NOT NULL DEFAULT 1,
                visited_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_history_visited ON history(visited_at DESC);

            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                folder TEXT NOT NULL DEFAULT 'Thanh dấu trang',
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS downloads (
                id INTEGER PRIMARY KEY,
                filename TEXT NOT NULL,
                url TEXT NOT NULL,
                save_path TEXT NOT NULL,
                total_bytes INTEGER NOT NULL,
                received_bytes INTEGER NOT NULL,
                state TEXT NOT NULL,
                started_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS session_tabs (
                position INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                url TEXT NOT NULL,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_active INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS adblock_whitelist (
                host TEXT PRIMARY KEY
            );

            CREATE TABLE IF NOT EXISTS adblock_custom_rules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                rule TEXT NOT NULL UNIQUE
            );

            CREATE TABLE IF NOT EXISTS filter_lists (
                id TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL DEFAULT 1,
                rule_count INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS extensions_meta (
                id TEXT PRIMARY KEY,
                install_path TEXT NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS workspaces (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                icon TEXT NOT NULL,
                color TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS site_permissions (
                origin TEXT NOT NULL,
                kind TEXT NOT NULL,
                state TEXT NOT NULL,
                PRIMARY KEY(origin, kind)
            );
            ",
        )?;
        let _ = self.conn.execute(
            "ALTER TABLE session_tabs ADD COLUMN workspace_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        let _ = self.conn.execute(
            "ALTER TABLE workspaces ADD COLUMN isolated INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let ws_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM workspaces", [], |row| row.get(0))
            .unwrap_or(0);
        if ws_count == 0 {
            self.conn.execute(
                "INSERT INTO workspaces(id, name, icon, color, position)
                 VALUES('default', 'Chung', 'compass', '#3b82f6', 0)",
                [],
            )?;
        }
        Ok(())
    }

    pub fn load_settings(&self) -> BrowserSettings {
        let mut stmt = match self
            .conn
            .prepare("SELECT value FROM settings WHERE key = 'browser_settings'")
        {
            Ok(s) => s,
            Err(_) => return BrowserSettings::default(),
        };
        let raw: Result<String> = stmt.query_row([], |row| row.get(0));
        match raw {
            Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
            Err(_) => BrowserSettings::default(),
        }
    }

    pub fn save_settings(&self, settings: &BrowserSettings) -> Result<()> {
        let json = serde_json::to_string(settings).unwrap_or_default();
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES('browser_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn get_total_blocked(&self) -> u64 {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'total_blocked'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    }

    pub fn set_total_blocked(&self, total: u64) {
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "INSERT INTO settings(key, value) VALUES('total_blocked', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        ) {
            let _ = stmt.execute(params![total.to_string()]);
        }
    }

    pub fn record_history(&self, url: &str, title: &str) -> Result<()> {
        if url.is_empty()
            || url.starts_with("ferox://")
            || url.starts_with("https://ferox.app/")
            || url.starts_with("about:")
            || url.starts_with("chrome-extension://")
        {
            return Ok(());
        }
        let now = Utc::now().timestamp();
        let clean_title = if title.trim().is_empty() { url } else { title };
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO history(url, title, visit_count, visited_at)
             VALUES(?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
               title = excluded.title,
               visit_count = history.visit_count + 1,
               visited_at = excluded.visited_at",
        )?;
        stmt.execute(params![url, clean_title, now])?;
        Ok(())
    }

    pub fn update_history_title(&self, url: &str, title: &str) -> Result<()> {
        let clean_title = title.trim();
        if url.is_empty()
            || clean_title.is_empty()
            || url.starts_with("ferox://")
            || url.starts_with("https://ferox.app/")
            || url.starts_with("about:")
            || url.starts_with("chrome-extension://")
        {
            return Ok(());
        }
        let mut stmt = self
            .conn
            .prepare_cached("UPDATE history SET title = ?2 WHERE url = ?1 AND title != ?2")?;
        stmt.execute(params![url, clean_title])?;
        Ok(())
    }

    pub fn list_history(&self, limit: usize) -> Vec<HistoryItem> {
        let mut stmt = match self.conn.prepare_cached(
            "SELECT id, title, url, visit_count, visited_at FROM history ORDER BY visited_at DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryItem {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                visit_count: row.get(3)?,
                visited_at: row.get(4)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Vec<HistoryItem> {
        let pattern = format!("%{}%", query.trim());
        let mut stmt = match self.conn.prepare_cached(
            "SELECT id, title, url, visit_count, visited_at FROM history
             WHERE url LIKE ?1 OR title LIKE ?1
             ORDER BY visit_count DESC, visited_at DESC LIMIT ?2",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map(params![pattern, limit as i64], |row| {
            Ok(HistoryItem {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                visit_count: row.get(3)?,
                visited_at: row.get(4)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn delete_history_item(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn list_bookmarks(&self) -> Vec<BookmarkItem> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, title, url, folder, created_at FROM bookmarks ORDER BY id DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(BookmarkItem {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                folder: row.get(3)?,
                created_at: row.get(4)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.conn
            .prepare_cached("SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1")
            .and_then(|mut stmt| stmt.query_row(params![url], |_| Ok(true)))
            .unwrap_or(false)
    }

    pub fn toggle_bookmark(&self, title: &str, url: &str) -> Result<bool> {
        if self.is_bookmarked(url) {
            self.conn
                .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])?;
            Ok(false)
        } else {
            self.add_bookmark(title, url)?;
            Ok(true)
        }
    }

    pub fn add_bookmark(&self, title: &str, url: &str) -> Result<()> {
        if url.is_empty() {
            return Ok(());
        }
        let now = Utc::now().timestamp();
        let clean_title = if title.trim().is_empty() { url } else { title };
        self.conn.execute(
            "INSERT INTO bookmarks(title, url, folder, created_at)
             VALUES(?1, ?2, 'Thanh dấu trang', ?3)
             ON CONFLICT(url) DO UPDATE SET title = excluded.title",
            params![clean_title, url, now],
        )?;
        Ok(())
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn upsert_download(&self, item: &DownloadItem) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO downloads(id, filename, url, save_path, total_bytes, received_bytes, state, started_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               filename = excluded.filename,
               save_path = excluded.save_path,
               total_bytes = excluded.total_bytes,
               received_bytes = excluded.received_bytes,
               state = excluded.state",
        )?;
        stmt.execute(params![
            item.id as i64,
            item.filename,
            item.url,
            item.save_path,
            item.total_bytes,
            item.received_bytes,
            item.state,
            item.started_at
        ])?;
        Ok(())
    }

    pub fn list_downloads(&self) -> Vec<DownloadItem> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, filename, url, save_path, total_bytes, received_bytes, state, started_at
             FROM downloads ORDER BY started_at DESC, id DESC LIMIT 100",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            let state: String = row.get(6)?;
            Ok(DownloadItem {
                id: row.get::<_, i64>(0)? as u64,
                filename: row.get(1)?,
                url: row.get(2)?,
                save_path: row.get(3)?,
                total_bytes: row.get(4)?,
                received_bytes: row.get(5)?,
                can_resume: state == "paused",
                state,
                started_at: row.get(7)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn clear_downloads(&self) -> Result<()> {
        self.conn.execute("DELETE FROM downloads", [])?;
        Ok(())
    }

    pub fn save_session_tabs(&self, tabs: &[StoredSessionTab]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM session_tabs", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO session_tabs(position, title, url, is_pinned, is_active, workspace_id)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (idx, t) in tabs.iter().enumerate() {
                let ws = if t.workspace_id.trim().is_empty() {
                    "default"
                } else {
                    t.workspace_id.as_str()
                };
                stmt.execute(params![
                    idx as i64,
                    t.title,
                    t.url,
                    if t.is_pinned { 1 } else { 0 },
                    if t.is_active { 1 } else { 0 },
                    ws
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_session_tabs(&self) -> Vec<StoredSessionTab> {
        let mut stmt = match self.conn.prepare(
            "SELECT title, url, is_pinned, is_active, workspace_id FROM session_tabs ORDER BY position ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            let ws: String = row.get::<_, Option<String>>(4)?.unwrap_or_else(|| "default".to_string());
            Ok(StoredSessionTab {
                title: row.get(0)?,
                url: row.get(1)?,
                is_pinned: row.get::<_, i64>(2)? != 0,
                is_active: row.get::<_, i64>(3)? != 0,
                workspace_id: if ws.trim().is_empty() {
                    "default".to_string()
                } else {
                    ws
                },
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_whitelist(&self) -> Vec<String> {
        let mut stmt = match self
            .conn
            .prepare("SELECT host FROM adblock_whitelist ORDER BY host ASC")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| row.get(0)) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn set_whitelisted(&self, host: &str, whitelisted: bool) -> Result<()> {
        let clean = host.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        if whitelisted {
            self.conn.execute(
                "INSERT OR IGNORE INTO adblock_whitelist(host) VALUES(?1)",
                params![clean],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM adblock_whitelist WHERE host = ?1",
                params![clean],
            )?;
        }
        Ok(())
    }

    pub fn list_custom_rules(&self) -> Vec<CustomRuleItem> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, rule FROM adblock_custom_rules ORDER BY id DESC")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(CustomRuleItem {
                id: row.get(0)?,
                rule: row.get(1)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn add_custom_rule(&self, rule: &str) -> Result<()> {
        let trimmed = rule.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO adblock_custom_rules(rule) VALUES(?1)",
            params![trimmed],
        )?;
        Ok(())
    }

    pub fn remove_custom_rule(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM adblock_custom_rules WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn list_filter_list_prefs(&self) -> Vec<FilterListPref> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, enabled, rule_count, updated_at FROM filter_lists")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(FilterListPref {
                id: row.get(0)?,
                enabled: row.get::<_, i64>(1)? != 0,
                rule_count: row.get::<_, i64>(2)? as usize,
                updated_at: row.get(3)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn save_filter_list_pref(&self, pref: &FilterListPref) -> Result<()> {
        self.conn.execute(
            "INSERT INTO filter_lists(id, enabled, rule_count, updated_at)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
               enabled = excluded.enabled,
               rule_count = excluded.rule_count,
               updated_at = excluded.updated_at",
            params![
                pref.id,
                if pref.enabled { 1 } else { 0 },
                pref.rule_count as i64,
                pref.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn upsert_extension_meta(&self, meta: &ExtensionMeta) -> Result<()> {
        self.conn.execute(
            "INSERT INTO extensions_meta(id, install_path, pinned)
             VALUES(?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
               install_path = excluded.install_path,
               pinned = excluded.pinned",
            params![meta.id, meta.install_path, if meta.pinned { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn list_extension_meta(&self) -> Vec<ExtensionMeta> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, install_path, pinned FROM extensions_meta")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(ExtensionMeta {
                id: row.get(0)?,
                install_path: row.get(1)?,
                pinned: row.get::<_, i64>(2)? != 0,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn delete_extension_meta(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM extensions_meta WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_workspaces(&self) -> Vec<WorkspaceInfo> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, name, icon, color, isolated FROM workspaces ORDER BY position ASC, rowid ASC")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(WorkspaceInfo {
                id: row.get(0)?,
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                isolated: row.get::<_, i64>(4).unwrap_or(0) != 0,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn upsert_workspace(&self, ws: &WorkspaceInfo, position: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO workspaces(id, name, icon, color, position, isolated)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               icon = excluded.icon,
               color = excluded.color,
               position = excluded.position,
               isolated = excluded.isolated",
            params![
                ws.id,
                ws.name,
                ws.icon,
                ws.color,
                position,
                ws.isolated as i64
            ],
        )?;
        Ok(())
    }

    pub fn delete_workspace(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM workspaces WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_all_site_permissions(&self) -> HashMap<(String, String), String> {
        let mut map = HashMap::new();
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT origin, kind, state FROM site_permissions")
        else {
            return map;
        };
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            for item in rows.flatten() {
                map.insert((item.0, item.1), item.2);
            }
        }
        map
    }

    pub fn get_site_permissions_for_origin(&self, origin: &str) -> Vec<SitePermissionItem> {
        let mut existing = HashMap::new();
        if !origin.is_empty() {
            if let Ok(mut stmt) = self
                .conn
                .prepare_cached("SELECT kind, state FROM site_permissions WHERE origin = ?1")
            {
                if let Ok(rows) = stmt.query_map(params![origin], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                }) {
                    for (k, s) in rows.flatten() {
                        existing.insert(k, s);
                    }
                }
            }
        }
        PERMISSION_KINDS
            .iter()
            .map(|&kind| SitePermissionItem {
                kind: kind.to_string(),
                state: existing
                    .get(kind)
                    .cloned()
                    .unwrap_or_else(|| "ask".to_string()),
            })
            .collect()
    }

    pub fn set_site_permission(&self, origin: &str, kind: &str, state: &str) -> Result<()> {
        let clean_origin = origin.trim().to_ascii_lowercase();
        let clean_kind = kind.trim().to_ascii_lowercase();
        if clean_origin.is_empty() || clean_kind.is_empty() {
            return Ok(());
        }
        if state == "allow" || state == "deny" {
            self.conn.execute(
                "INSERT INTO site_permissions(origin, kind, state)
                 VALUES(?1, ?2, ?3)
                 ON CONFLICT(origin, kind) DO UPDATE SET state = excluded.state",
                params![clean_origin, clean_kind, state],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM site_permissions WHERE origin = ?1 AND kind = ?2",
                params![clean_origin, clean_kind],
            )?;
        }
        Ok(())
    }

    pub fn import_bookmarks_batch(&self, items: &[(String, String, String)]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().timestamp();
        let tx = self.conn.unchecked_transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO bookmarks(title, url, folder, created_at)
                 VALUES(?1, ?2, ?3, ?4)",
            )?;
            for (title, url, folder) in items {
                let clean_url = url.trim();
                if clean_url.is_empty() {
                    continue;
                }
                let clean_title = if title.trim().is_empty() {
                    clean_url
                } else {
                    title.trim()
                };
                let clean_folder = if folder.trim().is_empty() {
                    "Thanh dấu trang"
                } else {
                    folder.trim()
                };
                inserted += stmt.execute(params![clean_title, clean_url, clean_folder, now])?;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    pub fn import_history_batch(&self, items: &[(String, String, i64, i64)]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let fallback_now = Utc::now().timestamp();
        let tx = self.conn.unchecked_transaction()?;
        let mut affected = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO history(url, title, visit_count, visited_at)
                 VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(url) DO UPDATE SET
                   title = CASE WHEN excluded.visited_at >= history.visited_at THEN excluded.title ELSE history.title END,
                   visit_count = MAX(history.visit_count, excluded.visit_count),
                   visited_at = MAX(history.visited_at, excluded.visited_at)",
            )?;
            for (title, url, visit_count, visited_at) in items {
                let clean_url = url.trim();
                let lower = clean_url.to_ascii_lowercase();
                if clean_url.is_empty()
                    || !(lower.starts_with("http://") || lower.starts_with("https://"))
                {
                    continue;
                }
                let clean_title = if title.trim().is_empty() {
                    clean_url
                } else {
                    title.trim()
                };
                let count = (*visit_count).max(1);
                let ts = if *visited_at > 0 { *visited_at } else { fallback_now };
                affected += stmt.execute(params![clean_url, clean_title, count, ts])?;
            }
        }
        tx.commit()?;
        Ok(affected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            },
            StoredSessionTab {
                title: "New Tab".into(),
                url: "ferox://newtab".into(),
                is_pinned: false,
                is_active: true,
                workspace_id: "work".into(),
            },
        ])
        .unwrap();
        let tabs = db.load_session_tabs();
        assert_eq!(tabs.len(), 2);
        assert!(tabs[0].is_pinned);
        assert!(tabs[1].is_active);
        assert_eq!(tabs[1].workspace_id, "work");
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
}
