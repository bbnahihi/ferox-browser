use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::ipc::{BrowserSettings, WorkspaceInfo};
use crate::security::{
    decrypt_vault_payload, encrypt_vault_payload, normalize_password_origin,
    PortablePasswordRecord,
};
use crate::storage::{password_tombstone_key, Storage, StoredWebPanel, SyncTombstone};
use crate::util::{is_http_url, write_atomic};
use crate::vault::PasswordVault;

const SYNC_FILENAME: &str = "ferox-sync-v1.feroxsync";
const SYNC_SCHEMA_VERSION: u32 = 1;
const TOMBSTONE_RETENTION_SECS: i64 = 90 * 86_400;

fn default_true_sync() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBookmark {
    pub title: String,
    pub url: String,
    pub folder: String,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableSettings {
    pub language: String,
    pub theme: String,
    pub accent_color: String,
    pub search_engine: String,
    pub custom_search_url: String,
    pub home_url: String,
    pub restore_session: bool,
    pub show_bookmarks_bar: bool,
    pub auto_hide_top_bar: bool,
    pub block_cookie_banners: bool,
    pub auto_clean_urls: bool,
    pub tab_sleep_minutes: u32,
    pub adblock_enabled: bool,
    pub block_trackers: bool,
    pub cosmetic_filtering: bool,
    pub auto_update_lists: bool,
    pub doh_mode: String,
    pub doh_provider: String,
    pub doh_custom_url: String,
    pub https_only_mode: bool,
    pub phishing_protection: bool,
    pub download_guard_enabled: bool,
    pub popup_blocker_enabled: bool,
    pub tracking_prevention: String,
    pub gpc_enabled: bool,
    pub anti_fingerprint: String,
    pub webrtc_ip_protection: bool,
    pub autofill_enabled: bool,
    pub password_autosave_enabled: bool,
    pub auto_update_app: bool,
    #[serde(default)]
    pub memory_limit_mb: u32,
    #[serde(default = "default_true_sync")]
    pub show_memory_meter: bool,
    #[serde(default)]
    pub newtab_wallpaper: String,
}

impl From<&BrowserSettings> for PortableSettings {
    fn from(s: &BrowserSettings) -> Self {
        Self {
            language: s.language.clone(),
            theme: s.theme.clone(),
            accent_color: s.accent_color.clone(),
            search_engine: s.search_engine.clone(),
            custom_search_url: s.custom_search_url.clone(),
            home_url: s.home_url.clone(),
            restore_session: s.restore_session,
            show_bookmarks_bar: s.show_bookmarks_bar,
            auto_hide_top_bar: s.auto_hide_top_bar,
            block_cookie_banners: s.block_cookie_banners,
            auto_clean_urls: s.auto_clean_urls,
            tab_sleep_minutes: s.tab_sleep_minutes,
            adblock_enabled: s.adblock_enabled,
            block_trackers: s.block_trackers,
            cosmetic_filtering: s.cosmetic_filtering,
            auto_update_lists: s.auto_update_lists,
            doh_mode: s.doh_mode.clone(),
            doh_provider: s.doh_provider.clone(),
            doh_custom_url: s.doh_custom_url.clone(),
            https_only_mode: s.https_only_mode,
            phishing_protection: s.phishing_protection,
            download_guard_enabled: s.download_guard_enabled,
            popup_blocker_enabled: s.popup_blocker_enabled,
            tracking_prevention: s.tracking_prevention.clone(),
            gpc_enabled: s.gpc_enabled,
            anti_fingerprint: s.anti_fingerprint.clone(),
            webrtc_ip_protection: s.webrtc_ip_protection,
            autofill_enabled: s.autofill_enabled,
            password_autosave_enabled: s.password_autosave_enabled,
            auto_update_app: s.auto_update_app,
            memory_limit_mb: s.memory_limit_mb,
            show_memory_meter: s.show_memory_meter,
            newtab_wallpaper: if s.newtab_wallpaper == "custom" {
                "none".to_string()
            } else {
                s.newtab_wallpaper.clone()
            },
        }
    }
}

impl PortableSettings {
    fn apply_to(&self, dst: &mut BrowserSettings) {
        if !self.language.is_empty() {
            dst.language = self.language.clone();
        }
        if !self.theme.is_empty() {
            dst.theme = self.theme.clone();
        }
        if !self.accent_color.is_empty() {
            dst.accent_color = self.accent_color.clone();
        }
        if !self.search_engine.is_empty() {
            dst.search_engine = self.search_engine.clone();
        }
        if !self.custom_search_url.is_empty() {
            if let Some(clean) = crate::urls::sanitize_custom_search_url(&self.custom_search_url) {
                dst.custom_search_url = clean;
            }
        }
        if !self.home_url.is_empty()
            && (is_http_url(&self.home_url) || self.home_url.starts_with("ferox://"))
        {
            dst.home_url = self.home_url.clone();
        }
        dst.restore_session = self.restore_session;
        dst.show_bookmarks_bar = self.show_bookmarks_bar;
        dst.auto_hide_top_bar = self.auto_hide_top_bar;
        dst.block_cookie_banners = self.block_cookie_banners;
        dst.auto_clean_urls = self.auto_clean_urls;
        dst.tab_sleep_minutes = self.tab_sleep_minutes;
        dst.adblock_enabled = self.adblock_enabled;
        dst.block_trackers = self.block_trackers;
        dst.cosmetic_filtering = self.cosmetic_filtering;
        dst.auto_update_lists = self.auto_update_lists;
        if !self.doh_mode.is_empty() {
            dst.doh_mode = self.doh_mode.clone();
        }
        if !self.doh_provider.is_empty() {
            dst.doh_provider = self.doh_provider.clone();
        }
        dst.doh_custom_url =
            crate::security::sanitize_doh_url(&self.doh_custom_url).unwrap_or_default();
        dst.https_only_mode = self.https_only_mode;
        dst.phishing_protection = self.phishing_protection;
        dst.download_guard_enabled = self.download_guard_enabled;
        dst.popup_blocker_enabled = self.popup_blocker_enabled;
        if !self.tracking_prevention.is_empty() {
            dst.tracking_prevention = self.tracking_prevention.clone();
        }
        dst.gpc_enabled = self.gpc_enabled;
        if !self.anti_fingerprint.is_empty() {
            dst.anti_fingerprint = self.anti_fingerprint.clone();
        }
        dst.webrtc_ip_protection = self.webrtc_ip_protection;
        dst.autofill_enabled = self.autofill_enabled;
        dst.password_autosave_enabled = self.password_autosave_enabled;
        dst.auto_update_app = self.auto_update_app;
        dst.memory_limit_mb = self.memory_limit_mb;
        dst.show_memory_meter = self.show_memory_meter;
        if !self.newtab_wallpaper.is_empty() && self.newtab_wallpaper != "custom" {
            dst.newtab_wallpaper = self.newtab_wallpaper.clone();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct SyncPayload {
    version: u32,
    synced_at: i64,
    bookmarks: Vec<SyncBookmark>,
    workspaces: Vec<WorkspaceInfo>,
    web_panels: Vec<StoredWebPanel>,
    adblock_whitelist: Vec<String>,
    adblock_custom_rules: Vec<String>,
    passwords: Vec<PortablePasswordRecord>,
    settings: Option<PortableSettings>,
    #[serde(default)]
    tombstones: Vec<SyncTombstone>,
}

impl Default for SyncPayload {
    fn default() -> Self {
        Self {
            version: SYNC_SCHEMA_VERSION,
            synced_at: 0,
            bookmarks: Vec::new(),
            workspaces: Vec::new(),
            web_panels: Vec::new(),
            adblock_whitelist: Vec::new(),
            adblock_custom_rules: Vec::new(),
            passwords: Vec::new(),
            settings: None,
            tombstones: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncSummary {
    pub merged_bookmarks: usize,
    pub merged_passwords: usize,
    pub merged_workspaces: usize,
    pub synced_at: i64,
}

pub fn sync_with_folder(
    storage: &Storage,
    settings: &mut BrowserSettings,
    vault: &PasswordVault,
    sync_dir: &Path,
    passphrase: &str,
) -> Result<SyncSummary, String> {
    if !vault.is_unlocked() {
        return Err("Kho mật khẩu đang khóa — vui lòng mở khóa bằng mã PIN trước khi đồng bộ".into());
    }
    if passphrase.chars().count() < 6 {
        return Err("Mật khẩu đồng bộ phải có ít nhất 6 ký tự".into());
    }
    std::fs::create_dir_all(sync_dir)
        .map_err(|e| format!("Không truy cập được thư mục đồng bộ: {}", e))?;

    let sync_file = sync_dir.join(SYNC_FILENAME);
    let mut merged_bookmarks = 0usize;
    let mut merged_passwords = 0usize;
    let mut merged_workspaces = 0usize;

    let now = Utc::now().timestamp();
    let _ = storage.prune_old_tombstones(now - TOMBSTONE_RETENTION_SECS);
    let mut tomb_map: HashMap<(String, String), i64> = storage
        .list_tombstones()
        .into_iter()
        .map(|t| ((t.entity, t.item_key), t.deleted_at))
        .collect();

    if sync_file.exists() {
        let raw = std::fs::read_to_string(&sync_file)
            .map_err(|e| format!("Không đọc được tệp đồng bộ: {}", e))?;
        let plain = decrypt_vault_payload(&raw, passphrase)?;
        let remote: SyncPayload = serde_json::from_slice(&plain)
            .map_err(|e| format!("Dữ liệu đồng bộ không hợp lệ: {}", e))?;

        for rt in &remote.tombstones {
            if rt.entity.trim().is_empty() || rt.item_key.is_empty() {
                continue;
            }
            let key = (rt.entity.clone(), rt.item_key.clone());
            let merged_ts = tomb_map.get(&key).copied().unwrap_or(0).max(rt.deleted_at);
            tomb_map.insert(key, merged_ts);
            let _ = storage.record_tombstone(&rt.entity, &rt.item_key, merged_ts);

            match rt.entity.as_str() {
                "bookmark" => {
                    let _ = storage.delete_bookmark_if_older(&rt.item_key, merged_ts);
                }
                "workspace" => {
                    if merged_ts >= settings.last_sync_at || settings.last_sync_at == 0 {
                        let _ = storage.delete_workspace_silent(&rt.item_key);
                    }
                }
                "web_panel" => {
                    let _ = storage.delete_web_panel_if_older(&rt.item_key, merged_ts);
                }
                "whitelist" => {
                    if merged_ts >= settings.last_sync_at || settings.last_sync_at == 0 {
                        let _ = storage.remove_whitelist_silent(&rt.item_key);
                    }
                }
                "custom_rule" => {
                    if merged_ts >= settings.last_sync_at || settings.last_sync_at == 0 {
                        let _ = storage.delete_custom_rule_by_text(&rt.item_key);
                    }
                }
                "password" => {
                    if let Some((origin, username)) = rt.item_key.split_once('\0') {
                        let _ = storage.delete_saved_password_if_older(origin, username, merged_ts);
                    }
                }
                _ => {}
            }
        }

        let existing_bm_urls: HashSet<String> =
            storage.list_bookmarks().into_iter().map(|b| b.url).collect();
        for bm in remote.bookmarks {
            let url = bm.url.trim().to_string();
            let bm_ts = if bm.created_at > 0 {
                bm.created_at
            } else {
                remote.synced_at
            };
            let tomb_ts = tomb_map.get(&("bookmark".to_string(), url.clone())).copied();
            if tomb_ts.is_some_and(|dt| dt >= bm_ts) {
                continue;
            }
            if !url.is_empty()
                && is_http_url(&url)
                && !existing_bm_urls.contains(&url)
                && storage
                    .add_bookmark_with_folder_and_timestamp(&bm.title, &url, &bm.folder, bm_ts)
                    .is_ok()
            {
                merged_bookmarks += 1;
            }
        }

        let local_ws = storage.list_workspaces();
        let existing_ws_ids: HashSet<String> = local_ws.iter().map(|w| w.id.clone()).collect();
        let mut next_pos = local_ws.len() as i64;
        for ws in remote.workspaces {
            if tomb_map.contains_key(&("workspace".to_string(), ws.id.clone())) {
                continue;
            }
            if !ws.id.trim().is_empty()
                && !existing_ws_ids.contains(&ws.id)
                && storage.upsert_workspace(&ws, next_pos).is_ok()
            {
                merged_workspaces += 1;
                next_pos += 1;
            }
        }

        let existing_panels: HashSet<String> = storage
            .list_web_panels()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.url)
            .collect();
        for p in remote.web_panels {
            let clean_url = p.url.trim();
            let tomb_ts = tomb_map
                .get(&("web_panel".to_string(), clean_url.to_string()))
                .copied();
            if tomb_ts.is_some_and(|dt| dt >= remote.synced_at) {
                continue;
            }
            if !clean_url.is_empty()
                && is_http_url(clean_url)
                && !existing_panels.contains(clean_url)
            {
                let _ = storage.upsert_web_panel(&p);
            }
        }

        let existing_wl: HashSet<String> = storage.list_whitelist().into_iter().collect();
        for host in remote.adblock_whitelist {
            let clean = host.trim().to_ascii_lowercase();
            if tomb_map.contains_key(&("whitelist".to_string(), clean.clone())) {
                continue;
            }
            if !clean.is_empty() && !existing_wl.contains(&clean) {
                let _ = storage.set_whitelisted(&clean, true);
            }
        }

        let existing_rules: HashSet<String> = storage
            .list_custom_rules()
            .into_iter()
            .map(|r| r.rule)
            .collect();
        for rule in remote.adblock_custom_rules {
            let trimmed = rule.trim().to_string();
            if tomb_map.contains_key(&("custom_rule".to_string(), trimmed.clone())) {
                continue;
            }
            if !trimmed.is_empty() && !existing_rules.contains(&trimmed) {
                let _ = storage.add_custom_rule(&trimmed);
            }
        }

        for pw in remote.passwords {
            let Some(origin) = normalize_password_origin(&pw.origin) else {
                continue;
            };
            let user = pw.username.trim();
            if pw.password.is_empty() {
                continue;
            }
            let pw_key = password_tombstone_key(&origin, user);
            if tomb_map
                .get(&("password".to_string(), pw_key))
                .is_some_and(|&dt| dt >= pw.updated_at)
            {
                continue;
            }
            if let Ok(enc) = vault.encrypt_password(&origin, user, &pw.password) {
                if storage
                    .upsert_saved_password_with_timestamp(&origin, user, &enc, pw.updated_at)
                    .is_ok()
                {
                    merged_passwords += 1;
                }
            }
        }

        if let Some(remote_settings) = remote.settings {
            if remote.synced_at > settings.last_sync_at {
                remote_settings.apply_to(settings);
            }
        }
    }
    let local_passwords: Vec<PortablePasswordRecord> = storage
        .list_saved_passwords()
        .into_iter()
        .filter_map(|p| {
            let plain = vault
                .decrypt_password(&p.origin, &p.username, &p.password_enc)
                .ok()?;
            Some(PortablePasswordRecord {
                origin: p.origin,
                username: p.username,
                password: plain,
                updated_at: p.updated_at,
            })
        })
        .collect();

    let payload = SyncPayload {
        version: SYNC_SCHEMA_VERSION,
        synced_at: now,
        bookmarks: storage
            .list_bookmarks()
            .into_iter()
            .map(|b| SyncBookmark {
                title: b.title,
                url: b.url,
                folder: b.folder,
                created_at: b.created_at,
            })
            .collect(),
        workspaces: storage.list_workspaces(),
        web_panels: storage.list_web_panels().unwrap_or_default(),
        adblock_whitelist: storage.list_whitelist(),
        adblock_custom_rules: storage
            .list_custom_rules()
            .into_iter()
            .map(|r| r.rule)
            .collect(),
        passwords: local_passwords,
        settings: Some(PortableSettings::from(&*settings)),
        tombstones: storage.list_tombstones(),
    };

    let json_bytes = serde_json::to_vec(&payload)
        .map_err(|e| format!("Lỗi đóng gói dữ liệu đồng bộ: {}", e))?;
    let encrypted = encrypt_vault_payload(&json_bytes, passphrase)?;
    write_atomic(&sync_file, encrypted.as_bytes())
        .map_err(|e| format!("Không ghi được tệp đồng bộ: {}", e))?;

    settings.last_sync_at = now;
    let _ = storage.save_settings(settings);

    Ok(SyncSummary {
        merged_bookmarks,
        merged_passwords,
        merged_workspaces,
        synced_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_merges_two_storages_and_prefers_newer_passwords() {
        let dir = std::env::temp_dir().join(format!("ferox_sync_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let db1 = Storage::open_in_memory().unwrap();
        let vault1 = PasswordVault::new_in_memory_for_test();
        let mut s1 = BrowserSettings::default();
        db1.add_bookmark_with_folder("Rust", "https://www.rust-lang.org", "Dev")
            .unwrap();
        let enc1 = vault1
            .encrypt_password("https://example.com", "alice", "old-pass-1")
            .unwrap();
        assert!(enc1.starts_with("vault:v3:"));
        db1.upsert_saved_password_with_timestamp("https://example.com", "alice", &enc1, 100)
            .unwrap();
        db1.add_custom_rule("||ads1.example^").unwrap();

        sync_with_folder(&db1, &mut s1, &vault1, &dir, "syncSecret!123").unwrap();

        let db2 = Storage::open_in_memory().unwrap();
        let vault2 = PasswordVault::new_in_memory_for_test();
        let mut s2 = BrowserSettings::default();
        db2.add_bookmark_with_folder("Docs", "https://docs.rs", "Dev")
            .unwrap();
        let enc2 = vault2
            .encrypt_password("https://example.com", "alice", "newer-pass-2")
            .unwrap();
        db2.upsert_saved_password_with_timestamp("https://example.com", "alice", &enc2, 200)
            .unwrap();

        // Wrong passphrase must fail
        assert!(sync_with_folder(&db2, &mut s2, &vault2, &dir, "wrongSecret!123").is_err());

        let sum2 = sync_with_folder(&db2, &mut s2, &vault2, &dir, "syncSecret!123").unwrap();
        assert_eq!(sum2.merged_bookmarks, 1);

        // Sync db1 back to receive db2's additions & newer password
        let sum1 = sync_with_folder(&db1, &mut s1, &vault1, &dir, "syncSecret!123").unwrap();
        assert_eq!(sum1.merged_bookmarks, 1);
        let pws1 = db1.list_saved_passwords_for_origin("https://example.com");
        assert_eq!(pws1.len(), 1);
        assert!(pws1[0].password_enc.starts_with("vault:v3:"));
        assert_eq!(
            vault1
                .decrypt_password(&pws1[0].origin, &pws1[0].username, &pws1[0].password_enc)
                .unwrap(),
            "newer-pass-2"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_propagates_deletions_via_tombstones() {
        let dir =
            std::env::temp_dir().join(format!("ferox_sync_tomb_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let db1 = Storage::open_in_memory().unwrap();
        let vault1 = PasswordVault::new_in_memory_for_test();
        let mut s1 = BrowserSettings::default();
        db1.add_bookmark_with_folder_and_timestamp(
            "Keep",
            "https://keep.example.com",
            "Dev",
            1_700_000_000,
        )
        .unwrap();
        db1.add_bookmark_with_folder_and_timestamp(
            "Drop",
            "https://drop.example.com",
            "Dev",
            1_700_000_000,
        )
        .unwrap();
        let enc = vault1
            .encrypt_password("https://drop.example.com", "bob", "pw12345")
            .unwrap();
        db1.upsert_saved_password_with_timestamp("https://drop.example.com", "bob", &enc, 1_700_000_000)
            .unwrap();
        db1.upsert_workspace(
            &WorkspaceInfo {
                id: "ws-temp".to_string(),
                name: "Temp".to_string(),
                icon: "compass".to_string(),
                color: "#3b82f6".to_string(),
                isolated: false,
            },
            1,
        )
        .unwrap();
        sync_with_folder(&db1, &mut s1, &vault1, &dir, "syncSecret!123").unwrap();

        let db2 = Storage::open_in_memory().unwrap();
        let vault2 = PasswordVault::new_in_memory_for_test();
        let mut s2 = BrowserSettings::default();
        sync_with_folder(&db2, &mut s2, &vault2, &dir, "syncSecret!123").unwrap();
        assert_eq!(db2.list_bookmarks().len(), 2);
        assert_eq!(db2.list_saved_passwords().len(), 1);
        assert!(db2.list_workspaces().iter().any(|w| w.id == "ws-temp"));

        // Delete bookmark, password, and workspace on db1
        let drop_id = db1
            .list_bookmarks()
            .into_iter()
            .find(|b| b.url == "https://drop.example.com")
            .unwrap()
            .id;
        db1.delete_bookmark(drop_id).unwrap();
        let pw_id = db1.list_saved_passwords()[0].id;
        db1.delete_saved_password(pw_id).unwrap();
        db1.delete_workspace("ws-temp").unwrap();
        sync_with_folder(&db1, &mut s1, &vault1, &dir, "syncSecret!123").unwrap();

        // Sync db2: deletions must propagate and stay deleted
        sync_with_folder(&db2, &mut s2, &vault2, &dir, "syncSecret!123").unwrap();
        let bms2 = db2.list_bookmarks();
        assert_eq!(bms2.len(), 1);
        assert_eq!(bms2[0].url, "https://keep.example.com");
        assert!(db2.list_saved_passwords().is_empty());
        assert!(!db2.list_workspaces().iter().any(|w| w.id == "ws-temp"));

        // Re-sync db1 to ensure db2 didn't resurrect anything
        sync_with_folder(&db1, &mut s1, &vault1, &dir, "syncSecret!123").unwrap();
        assert_eq!(db1.list_bookmarks().len(), 1);
        assert!(db1.list_saved_passwords().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
