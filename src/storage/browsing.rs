use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, Result, Row};

use super::{Storage, StoredClosedTab};
use crate::ipc::{BookmarkItem, DownloadItem, HistoryItem};
use crate::util::{is_http_url, DEFAULT_BOOKMARK_FOLDER, DEFAULT_WORKSPACE_ID};

fn map_history_row(row: &Row<'_>) -> Result<HistoryItem> {
    Ok(HistoryItem {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        visit_count: row.get(3)?,
        visited_at: row.get(4)?,
    })
}

fn normalize_bookmark_folder(folder: &str) -> &str {
    let trimmed = folder.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("Bookmarks Bar")
        || trimmed.eq_ignore_ascii_case(DEFAULT_BOOKMARK_FOLDER)
    {
        DEFAULT_BOOKMARK_FOLDER
    } else {
        trimmed
    }
}

fn map_bookmark_row(row: &Row<'_>) -> Result<BookmarkItem> {
    let raw_folder: String = row.get(3)?;
    Ok(BookmarkItem {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        folder: normalize_bookmark_folder(&raw_folder).to_string(),
        created_at: row.get(4)?,
    })
}

fn build_fts_query(query: &str) -> Option<String> {
    let tokens: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn escape_like_pattern(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

impl Storage {
    fn query_fts_or_like<T, F, I, H>(
        &self,
        query: &str,
        limit: usize,
        sql: (&str, &str),
        mapper: F,
        id_of: I,
        matches_tokens: H,
    ) -> Result<Vec<T>>
    where
        F: Fn(&Row<'_>) -> Result<T>,
        I: Fn(&T) -> i64,
        H: Fn(&T, &[String]) -> bool,
    {
        let (fts_sql, like_sql) = sql;
        let mut items = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();

        if let Some(fts_query) = build_fts_query(query) {
            if let Ok(mut stmt) = self.conn.prepare_cached(fts_sql) {
                if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], &mapper) {
                    if let Ok(fts_items) = rows.collect::<Result<Vec<T>>>() {
                        for item in fts_items {
                            if seen_ids.insert(id_of(&item)) {
                                items.push(item);
                            }
                        }
                    }
                }
            }
        }

        let trimmed = query.trim();
        if items.len() < limit && !trimmed.is_empty() {
            let tokens: Vec<String> = trimmed
                .split_whitespace()
                .map(|t| t.to_ascii_lowercase())
                .filter(|t| !t.is_empty())
                .collect();
            let like_seed = tokens.first().map(|s| s.as_str()).unwrap_or(trimmed);
            let pattern = format!("%{}%", escape_like_pattern(like_seed));
            let fetch_limit = ((limit - items.len()) * 3).max(limit) as i64;
            let mut stmt = self.conn.prepare_cached(like_sql)?;
            let rows = stmt.query_map(params![pattern, fetch_limit], &mapper)?;
            for item in rows.flatten() {
                if items.len() >= limit {
                    break;
                }
                if !tokens.is_empty() && !matches_tokens(&item, &tokens) {
                    continue;
                }
                if seen_ids.insert(id_of(&item)) {
                    items.push(item);
                }
            }
        } else if items.is_empty() && trimmed.is_empty() {
            let pattern = "%".to_string();
            let mut stmt = self.conn.prepare_cached(like_sql)?;
            let rows = stmt.query_map(params![pattern, limit as i64], &mapper)?;
            return rows.collect();
        }
        Ok(items)
    }

    pub fn record_history(&self, url: &str, title: &str) -> Result<()> {
        if !is_http_url(url) {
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
        if clean_title.is_empty() || !is_http_url(url) {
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
        let rows = match stmt.query_map(params![limit as i64], map_history_row) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Vec<HistoryItem> {
        self.query_fts_or_like(
            query,
            limit,
            (
                "SELECT h.id, h.title, h.url, h.visit_count, h.visited_at
                 FROM history_fts
                 JOIN history h ON h.id = history_fts.rowid
                 WHERE history_fts MATCH ?1
                 ORDER BY bm25(history_fts, 2.0, 1.0), h.visit_count DESC, h.visited_at DESC
                 LIMIT ?2",
                "SELECT id, title, url, visit_count, visited_at FROM history
                 WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\'
                 ORDER BY visit_count DESC, visited_at DESC LIMIT ?2",
            ),
            map_history_row,
            |item| item.id,
            |item, tokens| {
                let u = item.url.to_ascii_lowercase();
                let t = item.title.to_ascii_lowercase();
                tokens.iter().all(|tok| u.contains(tok) || t.contains(tok))
            },
        )
        .unwrap_or_default()
    }

    pub fn list_omnibox_history_candidates(&self, query: &str, limit: usize) -> Vec<HistoryItem> {
        if limit == 0 {
            return Vec::new();
        }
        if !query.trim().is_empty() {
            return self.search_history(query, limit);
        }
        let half = limit.div_ceil(2).max(1) as i64;
        let mut stmt = match self.conn.prepare_cached(
            "SELECT id, title, url, visit_count, visited_at FROM (
                SELECT id, title, url, visit_count, visited_at FROM (
                    SELECT id, title, url, visit_count, visited_at FROM history ORDER BY visited_at DESC LIMIT ?1
                )
                UNION
                SELECT id, title, url, visit_count, visited_at FROM (
                    SELECT id, title, url, visit_count, visited_at FROM history ORDER BY visit_count DESC, visited_at DESC LIMIT ?1
                )
            ) ORDER BY visited_at DESC LIMIT ?2",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map(params![half, limit as i64], map_history_row) {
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
        let rows = match stmt.query_map([], map_bookmark_row) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn search_bookmarks(&self, query: &str, limit: usize) -> Result<Vec<BookmarkItem>> {
        self.query_fts_or_like(
            query,
            limit,
            (
                "SELECT b.id, b.title, b.url, b.folder, b.created_at
                 FROM bookmarks_fts
                 JOIN bookmarks b ON b.id = bookmarks_fts.rowid
                 WHERE bookmarks_fts MATCH ?1
                 ORDER BY bm25(bookmarks_fts, 2.0, 1.0, 0.5), b.id DESC
                 LIMIT ?2",
                "SELECT id, title, url, folder, created_at FROM bookmarks
                 WHERE title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\' OR folder LIKE ?1 ESCAPE '\\'
                 ORDER BY id DESC LIMIT ?2",
            ),
            map_bookmark_row,
            |item| item.id,
            |item, tokens| {
                let u = item.url.to_ascii_lowercase();
                let t = item.title.to_ascii_lowercase();
                let f = item.folder.to_ascii_lowercase();
                tokens
                    .iter()
                    .all(|tok| u.contains(tok) || t.contains(tok) || f.contains(tok))
            },
        )
    }

    pub(super) fn is_bookmarked(&self, url: &str) -> bool {
        self.conn
            .prepare_cached("SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1")
            .and_then(|mut stmt| stmt.query_row(params![url], |_| Ok(true)))
            .unwrap_or(false)
    }

    pub fn toggle_bookmark(&self, title: &str, url: &str) -> Result<bool> {
        if self.is_bookmarked(url) {
            self.conn
                .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])?;
            let _ = self.record_tombstone("bookmark", url, Utc::now().timestamp());
            Ok(false)
        } else {
            self.add_bookmark(title, url)?;
            Ok(true)
        }
    }

    pub fn add_bookmark(&self, title: &str, url: &str) -> Result<()> {
        self.add_bookmark_with_folder(title, url, DEFAULT_BOOKMARK_FOLDER)
    }

    pub fn add_bookmark_with_folder(&self, title: &str, url: &str, folder: &str) -> Result<()> {
        self.add_bookmark_with_folder_and_timestamp(title, url, folder, Utc::now().timestamp())
    }

    pub fn add_bookmark_with_folder_and_timestamp(
        &self,
        title: &str,
        url: &str,
        folder: &str,
        created_at: i64,
    ) -> Result<()> {
        let clean_url = url.trim();
        if clean_url.is_empty() || !is_http_url(clean_url) {
            return Ok(());
        }
        let now = if created_at > 0 {
            created_at
        } else {
            Utc::now().timestamp()
        };
        let clean_title = if title.trim().is_empty() {
            clean_url
        } else {
            title
        };
        let clean_folder = normalize_bookmark_folder(folder);
        self.conn.execute(
            "INSERT INTO bookmarks(title, url, folder, created_at)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(url) DO UPDATE SET
               title = excluded.title,
               folder = excluded.folder,
               created_at = MAX(bookmarks.created_at, excluded.created_at)",
            params![clean_title, clean_url, clean_folder, now],
        )?;
        let _ = self.clear_tombstone("bookmark", clean_url);
        Ok(())
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        let url_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT url FROM bookmarks WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .ok();
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        if let Some(url) = url_opt {
            let _ = self.record_tombstone("bookmark", &url, Utc::now().timestamp());
        }
        Ok(())
    }

    pub fn delete_bookmark_if_older(&self, url: &str, deleted_at: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM bookmarks WHERE url = ?1 AND created_at <= ?2",
            params![url.trim(), deleted_at],
        )?;
        Ok(())
    }

    pub fn update_bookmark(&self, id: i64, title: &str, url: &str, folder: &str) -> Result<()> {
        let clean_url = url.trim();
        if clean_url.is_empty() || !is_http_url(clean_url) {
            return Ok(());
        }
        let old_url_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT url FROM bookmarks WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .ok();
        let clean_title = if title.trim().is_empty() {
            clean_url
        } else {
            title.trim()
        };
        let clean_folder = normalize_bookmark_folder(folder);
        self.conn.execute(
            "UPDATE bookmarks SET title = ?1, url = ?2, folder = ?3 WHERE id = ?4",
            params![clean_title, clean_url, clean_folder, id],
        )?;
        if let Some(old_url) = old_url_opt {
            if old_url != clean_url {
                let _ = self.record_tombstone("bookmark", &old_url, Utc::now().timestamp());
            }
        }
        let _ = self.clear_tombstone("bookmark", clean_url);
        Ok(())
    }

    pub fn rename_bookmark_folder(&self, old_folder: &str, new_folder: &str) -> Result<usize> {
        let old_raw = old_folder.trim();
        let new_raw = new_folder.trim();
        if old_raw.is_empty() || new_raw.is_empty() {
            return Ok(0);
        }
        let old_f = normalize_bookmark_folder(old_raw);
        let new_f = normalize_bookmark_folder(new_raw);
        if old_f == new_f {
            return Ok(0);
        }
        let n = if old_f == DEFAULT_BOOKMARK_FOLDER {
            self.conn.execute(
                "UPDATE bookmarks SET folder = ?1 WHERE folder = ?2 OR folder = '' OR lower(folder) = 'bookmarks bar'",
                params![new_f, old_f],
            )?
        } else {
            self.conn.execute(
                "UPDATE bookmarks SET folder = ?1 WHERE folder = ?2",
                params![new_f, old_f],
            )?
        };
        Ok(n)
    }

    pub fn delete_bookmark_folder(&self, folder: &str) -> Result<usize> {
        let clean_raw = folder.trim();
        if clean_raw.is_empty() {
            return Ok(0);
        }
        let clean = normalize_bookmark_folder(clean_raw);
        let is_default = clean == DEFAULT_BOOKMARK_FOLDER;
        let mut urls = Vec::new();
        let select_sql = if is_default {
            "SELECT url FROM bookmarks WHERE folder = ?1 OR folder = '' OR lower(folder) = 'bookmarks bar'"
        } else {
            "SELECT url FROM bookmarks WHERE folder = ?1"
        };
        if let Ok(mut stmt) = self.conn.prepare(select_sql) {
            if let Ok(rows) = stmt.query_map(params![clean], |row| row.get::<_, String>(0)) {
                urls.extend(rows.filter_map(|r| r.ok()));
            }
        }
        let delete_sql = if is_default {
            "DELETE FROM bookmarks WHERE folder = ?1 OR folder = '' OR lower(folder) = 'bookmarks bar'"
        } else {
            "DELETE FROM bookmarks WHERE folder = ?1"
        };
        let n = self.conn.execute(delete_sql, params![clean])?;
        let now = Utc::now().timestamp();
        for url in urls {
            let _ = self.record_tombstone("bookmark", &url, now);
        }
        Ok(n)
    }

    pub fn delete_bookmarks_batch(&self, ids: &[i64]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut urls = Vec::new();
        {
            let mut q = self
                .conn
                .prepare("SELECT url FROM bookmarks WHERE id = ?1")?;
            for &id in ids {
                if let Ok(url) = q.query_row(params![id], |row| row.get::<_, String>(0)) {
                    urls.push(url);
                }
            }
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut total = 0usize;
        {
            let mut stmt = tx.prepare("DELETE FROM bookmarks WHERE id = ?1")?;
            for &id in ids {
                total += stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        let now = Utc::now().timestamp();
        for url in urls {
            let _ = self.record_tombstone("bookmark", &url, now);
        }
        Ok(total)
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
                risk_level: String::new(),
                risk_reason: String::new(),
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn max_download_id(&self) -> u64 {
        self.conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM downloads", [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()
            .filter(|&v| v > 0)
            .map(|v| v as u64)
            .unwrap_or(0)
    }

    pub fn delete_download(&self, id: u64) -> Result<()> {
        self.conn
            .execute("DELETE FROM downloads WHERE id = ?1", params![id as i64])?;
        Ok(())
    }

    pub fn clear_downloads(&self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM downloads WHERE state NOT IN ('in_progress', 'paused', 'pending_confirm')",
            [],
        )?;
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
            let mut tomb_stmt = tx.prepare(
                "DELETE FROM sync_tombstones WHERE entity = 'bookmark' AND item_key = ?1",
            )?;
            for (title, url, folder) in items {
                let clean_url = url.trim();
                if clean_url.is_empty() || !is_http_url(clean_url) {
                    continue;
                }
                let clean_title = if title.trim().is_empty() {
                    clean_url
                } else {
                    title.trim()
                };
                let clean_folder = normalize_bookmark_folder(folder);
                let n = stmt.execute(params![clean_title, clean_url, clean_folder, now])?;
                inserted += n;
                if n > 0 {
                    let _ = tomb_stmt.execute(params![clean_url]);
                }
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
                if clean_url.is_empty() || !is_http_url(clean_url) {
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

    pub fn save_favicon(&self, host: &str, icon_data_url: &str) -> Result<()> {
        const MAX_FAVICON_BYTES: usize = 256 * 1024;
        let clean_host = host.trim().to_ascii_lowercase();
        let clean_icon = icon_data_url.trim();
        if clean_host.is_empty() || clean_icon.is_empty() || clean_icon.len() > MAX_FAVICON_BYTES {
            return Ok(());
        }
        let now = Utc::now().timestamp();
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO site_favicons(host, icon_data_url, updated_at)
             VALUES(?1, ?2, ?3)
             ON CONFLICT(host) DO UPDATE SET
               icon_data_url = excluded.icon_data_url,
               updated_at = excluded.updated_at",
        )?;
        stmt.execute(params![clean_host, clean_icon, now])?;
        Ok(())
    }

    pub fn list_favicons(&self, limit: usize) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT host, icon_data_url FROM site_favicons
             ORDER BY updated_at DESC, host ASC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect()
    }

    pub fn clear_favicons(&self) -> Result<()> {
        self.conn.execute("DELETE FROM site_favicons", [])?;
        Ok(())
    }

    pub fn list_site_zooms(&self) -> HashMap<String, f64> {
        let mut map = HashMap::new();
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT host, zoom FROM site_zoom")
        else {
            return map;
        };
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        }) {
            for (host, zoom) in rows.flatten() {
                if (0.25..=3.0).contains(&zoom) && (zoom - 1.0).abs() >= 0.005 {
                    map.insert(host, zoom);
                }
            }
        }
        map
    }

    pub fn set_site_zoom(&self, host: &str, zoom: f64) -> Result<()> {
        let clean = host.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        let clamped = (zoom.clamp(0.25, 3.0) * 100.0).round() / 100.0;
        if (clamped - 1.0).abs() < 0.005 {
            self.conn
                .execute("DELETE FROM site_zoom WHERE host = ?1", params![clean])?;
        } else {
            let now = Utc::now().timestamp();
            self.conn.execute(
                "INSERT INTO site_zoom(host, zoom, updated_at)
                 VALUES(?1, ?2, ?3)
                 ON CONFLICT(host) DO UPDATE SET
                   zoom = excluded.zoom,
                   updated_at = excluded.updated_at",
                params![clean, clamped, now],
            )?;
        }
        Ok(())
    }

    pub fn push_closed_tab(&self, tab: &StoredClosedTab) -> Result<i64> {
        let now = if tab.closed_at > 0 {
            tab.closed_at
        } else {
            Utc::now().timestamp()
        };
        let ws = if tab.workspace_id.trim().is_empty() {
            DEFAULT_WORKSPACE_ID
        } else {
            tab.workspace_id.as_str()
        };
        self.conn.execute(
            "INSERT INTO closed_tabs(url, title, is_pinned, workspace_id, group_name, group_color, closed_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                tab.url,
                tab.title,
                if tab.is_pinned { 1 } else { 0 },
                ws,
                tab.group_name,
                tab.group_color,
                now
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        let _ = self.conn.execute(
            "DELETE FROM closed_tabs WHERE id NOT IN (SELECT id FROM closed_tabs ORDER BY id DESC LIMIT 25)",
            [],
        );
        Ok(id)
    }

    pub fn list_closed_tabs(&self, limit: usize) -> Vec<StoredClosedTab> {
        let mut stmt = match self.conn.prepare_cached(
            "SELECT id, url, title, is_pinned, workspace_id, group_name, group_color, closed_at
             FROM closed_tabs ORDER BY id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map(params![limit as i64], |row| {
            Ok(StoredClosedTab {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                is_pinned: row.get::<_, i64>(3)? != 0,
                workspace_id: row.get(4)?,
                group_name: row.get(5)?,
                group_color: row.get(6)?,
                closed_at: row.get(7)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn pop_closed_tab(&self) -> Option<StoredClosedTab> {
        let item = self.list_closed_tabs(1).into_iter().next()?;
        let _ = self
            .conn
            .execute("DELETE FROM closed_tabs WHERE id = ?1", params![item.id]);
        Some(item)
    }

    pub fn take_closed_tab(&self, id: i64) -> Option<StoredClosedTab> {
        let item = self
            .conn
            .query_row(
                "SELECT id, url, title, is_pinned, workspace_id, group_name, group_color, closed_at
                 FROM closed_tabs WHERE id = ?1 LIMIT 1",
                params![id],
                |row| {
                    Ok(StoredClosedTab {
                        id: row.get(0)?,
                        url: row.get(1)?,
                        title: row.get(2)?,
                        is_pinned: row.get::<_, i64>(3)? != 0,
                        workspace_id: row.get(4)?,
                        group_name: row.get(5)?,
                        group_color: row.get(6)?,
                        closed_at: row.get(7)?,
                    })
                },
            )
            .ok()?;
        let _ = self
            .conn
            .execute("DELETE FROM closed_tabs WHERE id = ?1", params![id]);
        Some(item)
    }

    pub fn clear_closed_tabs(&self) -> Result<()> {
        self.conn.execute("DELETE FROM closed_tabs", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bookmark_folder_normalization_and_max_download_id() {
        assert_eq!(normalize_bookmark_folder(""), DEFAULT_BOOKMARK_FOLDER);
        assert_eq!(normalize_bookmark_folder("   "), DEFAULT_BOOKMARK_FOLDER);
        assert_eq!(
            normalize_bookmark_folder("Bookmarks Bar"),
            DEFAULT_BOOKMARK_FOLDER
        );
        assert_eq!(
            normalize_bookmark_folder("  bookmarks bar "),
            DEFAULT_BOOKMARK_FOLDER
        );
        assert_eq!(normalize_bookmark_folder("Work"), "Work");

        let db = Storage::open_in_memory().unwrap();
        assert_eq!(db.max_download_id(), 0);

        db.add_bookmark_with_folder("A", "https://a.example", "Bookmarks Bar")
            .unwrap();
        db.add_bookmark_with_folder("B", "https://b.example", "")
            .unwrap();
        db.add_bookmark_with_folder("C", "https://c.example", "Dev")
            .unwrap();
        // Simulate a legacy DB row written with English folder name directly
        db.conn
            .execute(
                "INSERT INTO bookmarks(title, url, folder, created_at) VALUES('Legacy', 'https://legacy.example', 'bookmarks bar', 100)",
                [],
            )
            .unwrap();

        let list = db.list_bookmarks();
        assert_eq!(list.len(), 4);
        assert_eq!(
            list.iter().find(|b| b.url == "https://a.example").unwrap().folder,
            DEFAULT_BOOKMARK_FOLDER
        );
        assert_eq!(
            list.iter().find(|b| b.url == "https://b.example").unwrap().folder,
            DEFAULT_BOOKMARK_FOLDER
        );
        assert_eq!(
            list.iter().find(|b| b.url == "https://legacy.example").unwrap().folder,
            DEFAULT_BOOKMARK_FOLDER
        );
        assert_eq!(
            list.iter().find(|b| b.url == "https://c.example").unwrap().folder,
            "Dev"
        );

        let c_id = list.iter().find(|b| b.url == "https://c.example").unwrap().id;
        db.update_bookmark(c_id, "C", "https://c.example", "Bookmarks Bar")
            .unwrap();
        let list_after = db.list_bookmarks();
        assert_eq!(
            list_after.iter().find(|b| b.id == c_id).unwrap().folder,
            DEFAULT_BOOKMARK_FOLDER
        );

        db.upsert_download(&DownloadItem {
            id: 77,
            filename: "a.zip".into(),
            url: "https://example.com/a.zip".into(),
            save_path: "C:\\Downloads\\a.zip".into(),
            total_bytes: 100,
            received_bytes: 100,
            state: "completed".into(),
            can_resume: false,
            started_at: 1000,
            risk_level: String::new(),
            risk_reason: String::new(),
        })
        .unwrap();
        assert_eq!(db.max_download_id(), 77);
    }
}
