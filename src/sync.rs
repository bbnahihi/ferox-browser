use std::collections::HashSet;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::ipc::{BrowserSettings, WorkspaceInfo};
use crate::security::{
    decrypt_secret_dpapi, decrypt_vault_payload, encrypt_secret_dpapi, encrypt_vault_payload,
    normalize_password_origin, PortablePasswordRecord,
};
use crate::storage::{Storage, StoredWebPanel};
use crate::util::write_atomic;

const SYNC_FILENAME: &str = "ferox-sync-v1.feroxsync";
const SYNC_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBookmark {
    pub title: String,
    pub url: String,
    pub folder: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableSettings {
    pub language: String,
    pub theme: String,
    pub accent_color: String,
    pub search_engine: String,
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
}

impl From<&BrowserSettings> for PortableSettings {
    fn from(s: &BrowserSettings) -> Self {
        Self {
            language: s.language.clone(),
            theme: s.theme.clone(),
            accent_color: s.accent_color.clone(),
            search_engine: s.search_engine.clone(),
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
        if !self.home_url.is_empty() {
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
        dst.doh_custom_url = self.doh_custom_url.clone();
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
    sync_dir: &Path,
    passphrase: &str,
) -> Result<SyncSummary, String> {
    if passphrase.chars().count() < 6 {
        return Err("Mật khẩu đồng bộ phải có ít nhất 6 ký tự".into());
    }
    std::fs::create_dir_all(sync_dir)
        .map_err(|e| format!("Không truy cập được thư mục đồng bộ: {}", e))?;

    let sync_file = sync_dir.join(SYNC_FILENAME);
    let mut merged_bookmarks = 0usize;
    let mut merged_passwords = 0usize;
    let mut merged_workspaces = 0usize;

    if sync_file.exists() {
        let raw = std::fs::read_to_string(&sync_file)
            .map_err(|e| format!("Không đọc được tệp đồng bộ: {}", e))?;
        let plain = decrypt_vault_payload(&raw, passphrase)?;
        let remote: SyncPayload = serde_json::from_slice(&plain)
            .map_err(|e| format!("Dữ liệu đồng bộ không hợp lệ: {}", e))?;

        let existing_bm_urls: HashSet<String> =
            storage.list_bookmarks().into_iter().map(|b| b.url).collect();
        for bm in remote.bookmarks {
            let url = bm.url.trim().to_string();
            if !url.is_empty()
                && !existing_bm_urls.contains(&url)
                && storage.add_bookmark_with_folder(&bm.title, &url, &bm.folder).is_ok()
            {
                merged_bookmarks += 1;
            }
        }

        let local_ws = storage.list_workspaces();
        let existing_ws_ids: HashSet<String> = local_ws.iter().map(|w| w.id.clone()).collect();
        let mut next_pos = local_ws.len() as i64;
        for ws in remote.workspaces {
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
            if !p.url.trim().is_empty() && !existing_panels.contains(&p.url) {
                let _ = storage.upsert_web_panel(&p);
            }
        }

        let existing_wl: HashSet<String> = storage.list_whitelist().into_iter().collect();
        for host in remote.adblock_whitelist {
            let clean = host.trim().to_ascii_lowercase();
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
            if !trimmed.is_empty() && !existing_rules.contains(&trimmed) {
                let _ = storage.add_custom_rule(&trimmed);
            }
        }

        for pw in remote.passwords {
            let Some(origin) = normalize_password_origin(&pw.origin) else {
                continue;
            };
            if pw.password.is_empty() {
                continue;
            }
            if let Ok(enc) = encrypt_secret_dpapi(&pw.password) {
                if storage
                    .upsert_saved_password_with_timestamp(
                        &origin,
                        pw.username.trim(),
                        &enc,
                        pw.updated_at,
                    )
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

    let now = Utc::now().timestamp();
    let local_passwords: Vec<PortablePasswordRecord> = storage
        .list_saved_passwords()
        .into_iter()
        .filter_map(|p| {
            let plain = decrypt_secret_dpapi(&p.password_enc).ok()?;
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
        let mut s1 = BrowserSettings::default();
        db1.add_bookmark_with_folder("Rust", "https://www.rust-lang.org", "Dev")
            .unwrap();
        let enc1 = encrypt_secret_dpapi("old-pass-1").unwrap();
        db1.upsert_saved_password_with_timestamp("https://example.com", "alice", &enc1, 100)
            .unwrap();
        db1.add_custom_rule("||ads1.example^").unwrap();

        sync_with_folder(&db1, &mut s1, &dir, "syncSecret!123").unwrap();

        let db2 = Storage::open_in_memory().unwrap();
        let mut s2 = BrowserSettings::default();
        db2.add_bookmark_with_folder("Docs", "https://docs.rs", "Dev")
            .unwrap();
        let enc2 = encrypt_secret_dpapi("newer-pass-2").unwrap();
        db2.upsert_saved_password_with_timestamp("https://example.com", "alice", &enc2, 200)
            .unwrap();

        // Wrong passphrase must fail
        assert!(sync_with_folder(&db2, &mut s2, &dir, "wrongSecret!123").is_err());

        let sum2 = sync_with_folder(&db2, &mut s2, &dir, "syncSecret!123").unwrap();
        assert_eq!(sum2.merged_bookmarks, 1);

        // Sync db1 back to receive db2's additions & newer password
        let sum1 = sync_with_folder(&db1, &mut s1, &dir, "syncSecret!123").unwrap();
        assert_eq!(sum1.merged_bookmarks, 1);
        let pws1 = db1.list_saved_passwords_for_origin("https://example.com");
        assert_eq!(pws1.len(), 1);
        assert_eq!(
            decrypt_secret_dpapi(&pws1[0].password_enc).unwrap(),
            "newer-pass-2"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
