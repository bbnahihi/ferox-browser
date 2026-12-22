use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, Result};

use super::Storage;
use super::{
    password_tombstone_key, ExtensionMeta, FilterListPref, StoredPassword, StoredSessionTab,
    StoredWebPanel, SyncTombstone,
};
#[cfg(test)]
use crate::ipc::SitePermissionItem;
use crate::ipc::{CustomRuleItem, WorkspaceInfo};
#[cfg(test)]
use crate::util::PERMISSION_KINDS;
use crate::util::DEFAULT_WORKSPACE_ID;

impl Storage {
    pub fn clear_session_tabs(&self) -> Result<()> {
        self.conn.execute("DELETE FROM session_tabs", [])?;
        Ok(())
    }

    pub fn save_session_tabs(&self, tabs: &[StoredSessionTab]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM session_tabs", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO session_tabs(position, title, url, is_pinned, is_active, workspace_id, group_name, group_color)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (idx, t) in tabs.iter().enumerate() {
                let ws = if t.workspace_id.trim().is_empty() {
                    DEFAULT_WORKSPACE_ID
                } else {
                    t.workspace_id.as_str()
                };
                stmt.execute(params![
                    idx as i64,
                    t.title,
                    t.url,
                    if t.is_pinned { 1 } else { 0 },
                    if t.is_active { 1 } else { 0 },
                    ws,
                    t.group_name,
                    t.group_color
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_session_tabs(&self) -> Vec<StoredSessionTab> {
        let mut stmt = match self.conn.prepare(
            "SELECT title, url, is_pinned, is_active, workspace_id, group_name, group_color
             FROM session_tabs ORDER BY position ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            let ws: String = row
                .get::<_, Option<String>>(4)?
                .unwrap_or_else(|| DEFAULT_WORKSPACE_ID.to_string());
            Ok(StoredSessionTab {
                title: row.get(0)?,
                url: row.get(1)?,
                is_pinned: row.get::<_, i64>(2)? != 0,
                is_active: row.get::<_, i64>(3)? != 0,
                workspace_id: if ws.trim().is_empty() {
                    DEFAULT_WORKSPACE_ID.to_string()
                } else {
                    ws
                },
                group_name: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                group_color: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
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
            let _ = self.clear_tombstone("whitelist", &clean);
        } else {
            self.conn.execute(
                "DELETE FROM adblock_whitelist WHERE host = ?1",
                params![clean],
            )?;
            let _ = self.record_tombstone("whitelist", &clean, Utc::now().timestamp());
        }
        Ok(())
    }

    pub fn remove_whitelist_silent(&self, host: &str) -> Result<()> {
        let clean = host.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "DELETE FROM adblock_whitelist WHERE host = ?1",
            params![clean],
        )?;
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
        let _ = self.clear_tombstone("custom_rule", trimmed);
        Ok(())
    }

    pub fn remove_custom_rule(&self, id: i64) -> Result<()> {
        let rule_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT rule FROM adblock_custom_rules WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .ok();
        self.conn.execute(
            "DELETE FROM adblock_custom_rules WHERE id = ?1",
            params![id],
        )?;
        if let Some(rule) = rule_opt {
            let _ = self.record_tombstone("custom_rule", rule.trim(), Utc::now().timestamp());
        }
        Ok(())
    }

    pub fn delete_custom_rule_by_text(&self, rule: &str) -> Result<()> {
        let trimmed = rule.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "DELETE FROM adblock_custom_rules WHERE rule = ?1",
            params![trimmed],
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
        let _ = self.clear_tombstone("workspace", &ws.id);
        Ok(())
    }

    pub fn delete_workspace(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM workspaces WHERE id = ?1", params![id])?;
        if id != DEFAULT_WORKSPACE_ID && !id.trim().is_empty() {
            let _ = self.record_tombstone("workspace", id.trim(), Utc::now().timestamp());
        }
        Ok(())
    }

    pub fn delete_workspace_silent(&self, id: &str) -> Result<()> {
        if id.trim().is_empty() || id == DEFAULT_WORKSPACE_ID {
            return Ok(());
        }
        self.conn
            .execute("DELETE FROM workspaces WHERE id = ?1", params![id.trim()])?;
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

    #[cfg(test)]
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

    pub fn list_web_panels(&self) -> Result<Vec<StoredWebPanel>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, url, sort_order FROM web_panels
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredWebPanel {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                sort_order: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_web_panel(&self, panel: &StoredWebPanel) -> Result<()> {
        let clean_id = panel.id.trim();
        let clean_url = panel.url.trim();
        if clean_id.is_empty() || clean_url.is_empty() {
            return Ok(());
        }
        let clean_title = if panel.title.trim().is_empty() {
            clean_url
        } else {
            panel.title.trim()
        };
        let now = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO web_panels(id, title, url, sort_order, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title,
               url = excluded.url,
               sort_order = excluded.sort_order",
            params![clean_id, clean_title, clean_url, panel.sort_order, now],
        )?;
        let _ = self.clear_tombstone("web_panel", clean_url);
        Ok(())
    }

    pub fn remove_web_panel(&self, id: &str) -> Result<()> {
        let clean_id = id.trim();
        if clean_id.is_empty() {
            return Ok(());
        }
        let url_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT url FROM web_panels WHERE id = ?1",
                params![clean_id],
                |row| row.get(0),
            )
            .ok();
        self.conn
            .execute("DELETE FROM web_panels WHERE id = ?1", params![clean_id])?;
        if let Some(url) = url_opt {
            let _ = self.record_tombstone("web_panel", url.trim(), Utc::now().timestamp());
        }
        Ok(())
    }

    pub fn delete_web_panel_if_older(&self, url: &str, deleted_at: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM web_panels WHERE url = ?1 AND created_at <= ?2",
            params![url.trim(), deleted_at],
        )?;
        Ok(())
    }

    pub fn upsert_saved_password(
        &self,
        origin: &str,
        username: &str,
        password_enc: &str,
    ) -> Result<()> {
        let now = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO saved_passwords(origin, username, password_enc, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(origin, username) DO UPDATE SET
               password_enc = excluded.password_enc,
               updated_at = excluded.updated_at",
            params![origin, username, password_enc, now],
        )?;
        let _ = self.clear_tombstone("password", &password_tombstone_key(origin, username));
        Ok(())
    }

    pub fn update_saved_password(
        &self,
        id: i64,
        origin: &str,
        username: &str,
        password_enc: &str,
    ) -> Result<()> {
        let old_row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT origin, username FROM saved_passwords WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        let now = Utc::now().timestamp();
        self.conn.execute(
            "UPDATE saved_passwords
             SET origin = ?2, username = ?3, password_enc = ?4, updated_at = ?5
             WHERE id = ?1",
            params![id, origin, username, password_enc, now],
        )?;
        let new_key = password_tombstone_key(origin, username);
        if let Some((old_origin, old_user)) = old_row {
            let old_key = password_tombstone_key(&old_origin, &old_user);
            if old_key != new_key {
                let _ = self.record_tombstone("password", &old_key, now);
            }
        }
        let _ = self.clear_tombstone("password", &new_key);
        Ok(())
    }

    pub fn list_saved_passwords(&self) -> Vec<StoredPassword> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, origin, username, password_enc, updated_at
             FROM saved_passwords ORDER BY updated_at DESC, id DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(StoredPassword {
                id: row.get(0)?,
                origin: row.get(1)?,
                username: row.get(2)?,
                password_enc: row.get(3)?,
                updated_at: row.get(4)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_saved_passwords_for_origin(&self, origin: &str) -> Vec<StoredPassword> {
        let mut stmt = match self.conn.prepare_cached(
            "SELECT id, origin, username, password_enc, updated_at
             FROM saved_passwords WHERE origin = ?1 ORDER BY updated_at DESC, id DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map(params![origin], |row| {
            Ok(StoredPassword {
                id: row.get(0)?,
                origin: row.get(1)?,
                username: row.get(2)?,
                password_enc: row.get(3)?,
                updated_at: row.get(4)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_saved_passwords_matching_origin(&self, origin: &str) -> Vec<(StoredPassword, bool)> {
        let mut results: Vec<(StoredPassword, bool)> = self
            .list_saved_passwords_for_origin(origin)
            .into_iter()
            .map(|p| (p, true))
            .collect();

        if origin.starts_with("https://") {
            if let Some(site_key) = crate::security::registrable_site_key(origin) {
                let pattern = format!("https://%{}", site_key);
                if let Ok(mut stmt) = self.conn.prepare_cached(
                    "SELECT id, origin, username, password_enc, updated_at
                     FROM saved_passwords
                     WHERE origin LIKE ?1 AND origin != ?2
                     ORDER BY updated_at DESC, id DESC",
                ) {
                    if let Ok(rows) = stmt.query_map(params![pattern, origin], |row| {
                        Ok(StoredPassword {
                            id: row.get(0)?,
                            origin: row.get(1)?,
                            username: row.get(2)?,
                            password_enc: row.get(3)?,
                            updated_at: row.get(4)?,
                        })
                    }) {
                        for item in rows.flatten() {
                            if crate::security::can_autofill_origin(origin, &item.origin) {
                                results.push((item, false));
                            }
                        }
                    }
                }
            }
        }
        results
    }

    pub fn get_saved_password_by_id(&self, id: i64) -> Option<StoredPassword> {
        self.conn
            .prepare_cached(
                "SELECT id, origin, username, password_enc, updated_at
                 FROM saved_passwords WHERE id = ?1 LIMIT 1",
            )
            .and_then(|mut stmt| {
                stmt.query_row(params![id], |row| {
                    Ok(StoredPassword {
                        id: row.get(0)?,
                        origin: row.get(1)?,
                        username: row.get(2)?,
                        password_enc: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                })
            })
            .ok()
    }

    pub fn delete_saved_password(&self, id: i64) -> Result<()> {
        let row_opt: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT origin, username FROM saved_passwords WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        self.conn
            .execute("DELETE FROM saved_passwords WHERE id = ?1", params![id])?;
        if let Some((origin, username)) = row_opt {
            let _ = self.record_tombstone(
                "password",
                &password_tombstone_key(&origin, &username),
                Utc::now().timestamp(),
            );
        }
        Ok(())
    }

    pub fn delete_saved_password_if_older(
        &self,
        origin: &str,
        username: &str,
        deleted_at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "DELETE FROM saved_passwords WHERE origin = ?1 AND username = ?2 AND updated_at <= ?3",
            params![origin.trim(), username.trim(), deleted_at],
        )?;
        Ok(())
    }

    pub fn upsert_saved_password_with_timestamp(
        &self,
        origin: &str,
        username: &str,
        password_enc: &str,
        updated_at: i64,
    ) -> Result<()> {
        let ts = if updated_at > 0 {
            updated_at
        } else {
            Utc::now().timestamp()
        };
        self.conn.execute(
            "INSERT INTO saved_passwords(origin, username, password_enc, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(origin, username) DO UPDATE SET
               password_enc = CASE
                 WHEN excluded.updated_at >= saved_passwords.updated_at THEN excluded.password_enc
                 ELSE saved_passwords.password_enc
               END,
               updated_at = MAX(saved_passwords.updated_at, excluded.updated_at)",
            params![origin, username, password_enc, ts],
        )?;
        let _ = self.clear_tombstone("password", &password_tombstone_key(origin, username));
        Ok(())
    }

    pub fn update_saved_password_enc_preserving_ts(
        &self,
        id: i64,
        password_enc: &str,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE saved_passwords SET password_enc = ?2 WHERE id = ?1",
            params![id, password_enc],
        )?;
        Ok(())
    }

    pub fn record_tombstone(&self, entity: &str, item_key: &str, deleted_at: i64) -> Result<()> {
        if entity.trim().is_empty() || item_key.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO sync_tombstones(entity, item_key, deleted_at)
             VALUES(?1, ?2, ?3)
             ON CONFLICT(entity, item_key) DO UPDATE SET
               deleted_at = MAX(sync_tombstones.deleted_at, excluded.deleted_at)",
            params![entity, item_key, deleted_at],
        )?;
        Ok(())
    }

    pub fn clear_tombstone(&self, entity: &str, item_key: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM sync_tombstones WHERE entity = ?1 AND item_key = ?2",
            params![entity, item_key],
        )?;
        Ok(())
    }

    pub fn list_tombstones(&self) -> Vec<SyncTombstone> {
        let mut stmt = match self.conn.prepare(
            "SELECT entity, item_key, deleted_at FROM sync_tombstones ORDER BY deleted_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |row| {
            Ok(SyncTombstone {
                entity: row.get(0)?,
                item_key: row.get(1)?,
                deleted_at: row.get(2)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn prune_old_tombstones(&self, min_keep_ts: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM sync_tombstones WHERE deleted_at < ?1",
            params![min_keep_ts],
        )?;
        Ok(())
    }

    pub fn get_sync_passphrase_enc(&self) -> Option<String> {
        self.get_kv("sync_passphrase_dpapi")
            .filter(|s| !s.trim().is_empty())
    }

    pub fn set_sync_passphrase_enc(&self, enc: &str) -> Result<()> {
        self.set_kv("sync_passphrase_dpapi", enc)
    }

    pub fn clear_sync_passphrase_enc(&self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM settings WHERE key = 'sync_passphrase_dpapi'",
            [],
        )?;
        Ok(())
    }
}
