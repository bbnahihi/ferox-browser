use chrono::Utc;
use rusqlite::{params, Result};

use super::Storage;
use crate::util::{DEFAULT_BOOKMARK_FOLDER, DEFAULT_WORKSPACE_COLOR, DEFAULT_WORKSPACE_ID};

impl Storage {
    fn has_column(&self, table: &str, column: &str) -> bool {
        let sql = format!("PRAGMA table_info({})", table);
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return false;
        };
        let res = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map(|rows| rows.flatten().any(|c| c.eq_ignore_ascii_case(column)));
        res.unwrap_or(false)
    }

    pub(super) fn init_schema(&self) -> Result<()> {
        let schema_sql = format!(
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
                folder TEXT NOT NULL DEFAULT '{DEFAULT_BOOKMARK_FOLDER}',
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

            CREATE TABLE IF NOT EXISTS site_favicons (
                host TEXT PRIMARY KEY,
                icon_data_url TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS web_panels (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                url TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS saved_passwords (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                origin TEXT NOT NULL,
                username TEXT NOT NULL,
                password_enc TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(origin, username)
            );
            CREATE INDEX IF NOT EXISTS idx_saved_passwords_origin ON saved_passwords(origin);

            CREATE TABLE IF NOT EXISTS sync_tombstones (
                entity TEXT NOT NULL,
                item_key TEXT NOT NULL,
                deleted_at INTEGER NOT NULL,
                PRIMARY KEY(entity, item_key)
            );

            CREATE TABLE IF NOT EXISTS site_zoom (
                host TEXT PRIMARY KEY,
                zoom REAL NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS closed_tabs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                title TEXT NOT NULL,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                workspace_id TEXT NOT NULL DEFAULT '{DEFAULT_WORKSPACE_ID}',
                group_name TEXT NOT NULL DEFAULT '',
                group_color TEXT NOT NULL DEFAULT '',
                closed_at INTEGER NOT NULL
            );
            "
        );
        self.conn.execute_batch(&schema_sql)?;
        if !self.has_column("session_tabs", "workspace_id") {
            self.conn.execute(
                &format!(
                    "ALTER TABLE session_tabs ADD COLUMN workspace_id TEXT NOT NULL DEFAULT '{DEFAULT_WORKSPACE_ID}'"
                ),
                [],
            )?;
        }
        if !self.has_column("workspaces", "isolated") {
            self.conn.execute(
                "ALTER TABLE workspaces ADD COLUMN isolated INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !self.has_column("session_tabs", "group_name") {
            self.conn.execute(
                "ALTER TABLE session_tabs ADD COLUMN group_name TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        if !self.has_column("session_tabs", "group_color") {
            self.conn.execute(
                "ALTER TABLE session_tabs ADD COLUMN group_color TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        let ws_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM workspaces", [], |row| row.get(0))
            .unwrap_or(0);
        if ws_count == 0 {
            self.conn.execute(
                "INSERT INTO workspaces(id, name, icon, color, position)
                 VALUES(?1, 'General', 'compass', ?2, 0)",
                params![DEFAULT_WORKSPACE_ID, DEFAULT_WORKSPACE_COLOR],
            )?;
        }

        let history_fts_exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'history_fts')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);
        let bookmarks_fts_exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'bookmarks_fts')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);

        self.conn.execute_batch(
            "
            CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
                title,
                url,
                content='history',
                content_rowid='id'
            );
            CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
                INSERT INTO history_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
            END;
            CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
                INSERT INTO history_fts(history_fts, rowid, title, url)
                VALUES('delete', old.id, old.title, old.url);
            END;
            CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE ON history BEGIN
                INSERT INTO history_fts(history_fts, rowid, title, url)
                VALUES('delete', old.id, old.title, old.url);
                INSERT INTO history_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
            END;

            CREATE VIRTUAL TABLE IF NOT EXISTS bookmarks_fts USING fts5(
                title,
                url,
                folder,
                content='bookmarks',
                content_rowid='id'
            );
            CREATE TRIGGER IF NOT EXISTS bookmarks_ai AFTER INSERT ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(rowid, title, url, folder)
                VALUES (new.id, new.title, new.url, new.folder);
            END;
            CREATE TRIGGER IF NOT EXISTS bookmarks_ad AFTER DELETE ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
                VALUES('delete', old.id, old.title, old.url, old.folder);
            END;
            CREATE TRIGGER IF NOT EXISTS bookmarks_au AFTER UPDATE ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
                VALUES('delete', old.id, old.title, old.url, old.folder);
                INSERT INTO bookmarks_fts(rowid, title, url, folder)
                VALUES (new.id, new.title, new.url, new.folder);
            END;
            ",
        )?;

        if !history_fts_exists {
            self.conn
                .execute("INSERT INTO history_fts(history_fts) VALUES('rebuild')", [])?;
        }
        if !bookmarks_fts_exists {
            self.conn.execute(
                "INSERT INTO bookmarks_fts(bookmarks_fts) VALUES('rebuild')",
                [],
            )?;
        }

        let panel_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM web_panels", [], |row| row.get(0))
            .unwrap_or(0);
        if panel_count == 0 {
            let now = Utc::now().timestamp();
            let defaults = [
                ("wikipedia", "Wikipedia", "https://en.wikipedia.org", 0i64),
                ("github", "GitHub", "https://github.com", 1i64),
                ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com", 2i64),
                ("devdocs", "DevDocs", "https://devdocs.io", 3i64),
                ("mdn", "MDN", "https://developer.mozilla.org", 4i64),
            ];
            let mut stmt = self.conn.prepare(
                "INSERT INTO web_panels(id, title, url, sort_order, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5)",
            )?;
            for (id, title, url, sort_order) in defaults {
                stmt.execute(params![id, title, url, sort_order, now])?;
            }
        }
        Ok(())
    }
}
