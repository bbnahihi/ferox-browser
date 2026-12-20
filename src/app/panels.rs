use std::path::PathBuf;

use chrono::Utc;
use directories::UserDirs;

use crate::events::BgEvent;
use crate::ipc::WebPanelItem;
use crate::reader_mode::build_reader_mode_script;
use crate::security::{build_webview_cloak_script, generate_bridge_token};
use crate::storage::{Storage, StoredWebPanel};
use crate::updater;
use crate::url_cleaner::clean_tracking_url;
use crate::util::extract_host;
use crate::webview::{
    add_document_created_script_fire_and_forget, apply_browser_identity, capture_screenshot_cdp,
    close_controller, create_controller_sync, ensure_webview_resumed, execute_reader_mode_script,
    navigate, set_controller_bounds, set_controller_visible, set_memory_target_low,
    wire_auxiliary_events, AuxWebViewTarget,
};
use crate::window::copy_text_to_clipboard;

use super::BrowserApp;

pub(super) fn load_web_panel_items(storage: &Storage) -> Vec<WebPanelItem> {
    storage
        .list_web_panels()
        .unwrap_or_default()
        .into_iter()
        .map(|p| WebPanelItem {
            id: p.id,
            title: p.title,
            url: p.url,
            sort_order: p.sort_order,
        })
        .collect()
}

impl BrowserApp {
    pub(super) fn toggle_reader_mode(&mut self) {
        self.toggle_reader_mode_for_tab(None);
    }

    pub(super) fn toggle_reader_mode_for_tab(&mut self, explicit_tab_id: Option<u64>) {
        let tid = explicit_tab_id.unwrap_or(self.active_tab_id);
        let Some(tab) = self.tabs.iter().find(|t| t.id == tid) else {
            return;
        };
        if !tab.url.starts_with("http://") && !tab.url.starts_with("https://") {
            self.send_toast(
                self.tr(
                    "Chế độ đọc chỉ hỗ trợ trang web http/https",
                    "Reader Mode only supports http/https web pages",
                ),
                "info",
            );
            return;
        }
        let tab_id = tab.id;
        let script =
            build_reader_mode_script(self.is_en(), &tab.reader_token, &tab.internal_sym_key);
        if let Some(wv) = &tab.webview {
            execute_reader_mode_script(wv, &script, tab_id, self.tx.clone());
        }
    }

    pub(super) fn screenshots_dir(&self) -> PathBuf {
        if let Some(ud) = UserDirs::new() {
            if let Some(pic) = ud.picture_dir() {
                return pic.join("Ferox Screenshots");
            }
            if let Some(dl) = ud.download_dir() {
                return dl.join("Ferox Screenshots");
            }
        }
        self.data_dir.join("screenshots")
    }

    pub(super) fn capture_screenshot(&mut self, full_page: bool) {
        self.capture_screenshot_for_tab(full_page, None);
    }

    pub(super) fn capture_screenshot_for_tab(
        &mut self,
        full_page: bool,
        explicit_tab_id: Option<u64>,
    ) {
        let tid = explicit_tab_id.unwrap_or(self.active_tab_id);
        let Some(tab) = self.tabs.iter().find(|t| t.id == tid) else {
            return;
        };
        if let Some(wv) = &tab.webview {
            capture_screenshot_cdp(wv, full_page, self.tx.clone());
        }
    }

    fn ensure_side_panel_webview(&mut self) -> bool {
        if self.side_panel_ctrl.is_some() && self.side_panel_wv.is_some() {
            return true;
        }
        let Ok((ctrl, wv)) =
            create_controller_sync(&self.env, self.window.hwnd_panel_content, false, None)
        else {
            return false;
        };
        apply_browser_identity(&wv, &self.browser_identity);
        let cloak = build_webview_cloak_script(&generate_bridge_token());
        add_document_created_script_fire_and_forget(&wv, &cloak);
        wire_auxiliary_events(
            AuxWebViewTarget::SidePanel,
            &wv,
            &ctrl,
            &self.env,
            &self.adblock_event_refs(),
            &self.security_state,
            self.tx.clone(),
        );
        self.side_panel_ctrl = Some(ctrl);
        self.side_panel_wv = Some(wv);
        true
    }

    pub(super) fn toggle_side_panel(&mut self) {
        if self.side_panel_open {
            self.close_side_panel();
        } else {
            let target = self.side_panel_url.clone();
            let title = self.side_panel_title.clone();
            self.open_side_panel_url(&target, Some(&title));
        }
    }

    pub(super) fn open_side_panel_url(&mut self, raw_url: &str, title_opt: Option<&str>) {
        let clean_raw = raw_url.trim();
        if !clean_raw.starts_with("http://") && !clean_raw.starts_with("https://") {
            self.send_toast(
                self.tr(
                    "Bảng web chỉ hỗ trợ liên kết http/https",
                    "Side Web Panel only supports http/https URLs",
                ),
                "info",
            );
            return;
        }
        let target = self.maybe_clean_url(clean_raw);
        let needs_nav = self.side_panel_wv.is_none() || self.side_panel_url != target;
        self.side_panel_url = target.clone();
        if let Some(t) = title_opt {
            if !t.trim().is_empty() {
                self.side_panel_title = t.trim().to_string();
            }
        } else if needs_nav {
            self.side_panel_title = extract_host(&target);
        }
        if !self.ensure_side_panel_webview() {
            self.send_toast(
                self.tr(
                    "Không khởi tạo được Bảng web bên phải",
                    "Could not initialize Side Web Panel",
                ),
                "error",
            );
            return;
        }
        if let Some(wv) = &self.side_panel_wv {
            ensure_webview_resumed(wv);
            set_memory_target_low(wv, false);
            if needs_nav {
                navigate(wv, &target);
            }
        }
        self.side_panel_open = true;
        self.window.update_panel_chrome(
            &self.side_panel_title,
            &self.side_panel_url,
            self.settings.theme == "light",
            self.is_en(),
        );
        self.update_layout();
        self.mark_shell_dirty();
    }

    pub(super) fn close_side_panel(&mut self) {
        if !self.side_panel_open {
            return;
        }
        self.side_panel_open = false;
        if let Some(ctrl) = &self.side_panel_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.side_panel_wv {
            set_memory_target_low(wv, true);
        }
        self.update_layout();
        self.mark_shell_dirty();
    }

    fn reload_web_panels_cache(&mut self) {
        self.web_panels = load_web_panel_items(&self.storage);
        self.shell_dirty_web_panels = true;
        self.mark_shell_dirty();
        self.refresh_popup_if_open();
    }

    pub(super) fn add_web_panel(&mut self, title: &str, raw_url: &str) {
        let clean_url = raw_url.trim();
        if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
            return;
        }
        let id = format!("wp_{}", Utc::now().timestamp_millis());
        let sort_order = self
            .web_panels
            .iter()
            .map(|p| p.sort_order)
            .max()
            .unwrap_or(0)
            + 1;
        let stored = StoredWebPanel {
            id,
            title: title.trim().to_string(),
            url: clean_url.to_string(),
            sort_order,
        };
        let _ = self.storage.upsert_web_panel(&stored);
        self.reload_web_panels_cache();
        let msg = if self.is_en() {
            format!("Pinned {} to Web Panels", stored.title)
        } else {
            format!("Đã ghim {} vào Bảng web", stored.title)
        };
        self.send_toast(&msg, "success");
    }

    pub(super) fn remove_web_panel(&mut self, id: Option<&str>, url: Option<&str>) {
        let target_id = id.map(|s| s.to_string()).or_else(|| {
            url.and_then(|u| {
                self.web_panels
                    .iter()
                    .find(|p| p.url == u)
                    .map(|p| p.id.clone())
            })
        });
        if let Some(pid) = target_id {
            let _ = self.storage.remove_web_panel(&pid);
            self.reload_web_panels_cache();
        }
    }

    pub(super) fn start_update_check(&mut self, is_auto: bool) {
        if self.update_status.state == "checking" || self.update_status.state == "downloading" {
            return;
        }
        self.update_check_is_auto = is_auto;
        self.update_status.state = "checking".to_string();
        self.update_status.message = self
            .tr(
                "Đang kiểm tra bản phát hành mới trên GitHub...",
                "Checking GitHub for the latest release...",
            )
            .to_string();
        if !is_auto {
            self.refresh_open_internal_pages("settings");
        }

        let tx = self.bg_tx.clone();
        let current = env!("CARGO_PKG_VERSION").to_string();
        std::thread::spawn(move || {
            let res = updater::check_latest_release(&current);
            tx.emit(BgEvent::UpdateCheckCompleted(res));
        });
    }

    pub(super) fn start_update_download(&mut self, is_auto: bool) {
        let Some(info) = self.last_release_info.clone() else {
            if !is_auto {
                self.send_toast(
                    self.tr(
                        "Hãy kiểm tra cập nhật trước khi tải",
                        "Check for updates before downloading",
                    ),
                    "info",
                );
            }
            return;
        };
        if info.download_url.is_none() || info.checksums_url.is_none() {
            if !is_auto {
                self.send_toast(
                    self.tr(
                        "Bản phát hành mới thiếu bộ cài .exe hoặc SHA256SUMS.txt",
                        "Latest release is missing a .exe setup installer or SHA256SUMS.txt",
                    ),
                    "error",
                );
            }
            return;
        }
        if self
            .pending_update_installer
            .as_ref()
            .is_some_and(|pending| pending.version == info.latest_version && pending.path.exists())
        {
            self.update_status.state = "ready".to_string();
            if !is_auto {
                self.apply_pending_update(true);
            }
            return;
        }

        self.update_download_is_auto = is_auto;
        self.update_status.state = "downloading".to_string();
        self.update_status.message = self
            .tr(
                "Đang tải bộ cài & xác minh SHA-256...",
                "Downloading installer & verifying SHA-256...",
            )
            .to_string();
        self.refresh_open_internal_pages("settings");

        let updates_dir = self.data_dir.join("updates");
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = updater::download_and_verify_installer(&info, &updates_dir);
            tx.emit(BgEvent::UpdateDownloadCompleted(res));
        });
    }

    pub(super) fn apply_pending_update(&mut self, relaunch: bool) {
        if self.update_installer_launched {
            return;
        }
        let Some(pending) = self.pending_update_installer.clone() else {
            return;
        };
        if !pending.path.exists() {
            self.pending_update_installer = None;
            self.mark_shell_dirty();
            self.refresh_open_internal_pages("settings");
            return;
        }
        match updater::verify_file_sha256(&pending.path, &pending.sha256) {
            Ok(()) => {
                *self
                    .pending_installer_on_exit
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some((pending, relaunch));
                self.update_installer_launched = true;
                if relaunch && !self.closing_started {
                    self.window.close();
                }
            }
            Err(err) => {
                let _ = std::fs::remove_file(&pending.path);
                self.pending_update_installer = None;
                self.update_status.state = "error".to_string();
                self.update_status.message = err.clone();
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("settings");
                if relaunch {
                    self.send_toast(&err, "error");
                }
            }
        }
    }

    pub(super) fn copy_clean_url(&mut self, explicit_tab_id: Option<u64>) {
        let tid = explicit_tab_id.unwrap_or(self.active_tab_id);
        let Some(url) = self.tabs.iter().find(|t| t.id == tid).map(|t| t.url.clone()) else {
            return;
        };
        self.copy_clean_url_str(&url);
    }

    pub(super) fn copy_clean_url_str(&mut self, raw_url: &str) {
        let res = clean_tracking_url(raw_url);
        if copy_text_to_clipboard(self.window.hwnd_main, &res.cleaned) {
            let msg = if self.is_en() {
                if res.removed_count > 0 {
                    format!("Copied clean URL (stripped {} tracking param(s))", res.removed_count)
                } else {
                    "Copied clean URL".to_string()
                }
            } else if res.removed_count > 0 {
                format!("Đã sao chép URL sạch (bỏ {} mã theo dõi)", res.removed_count)
            } else {
                "Đã sao chép URL sạch".to_string()
            };
            self.send_toast(&msg, "success");
        }
    }

    fn ensure_glance_webview(&mut self) -> bool {
        let profile_name = self.workspace_profile_name(&self.active_workspace_id);
        if self.glance_ctrl.is_some()
            && self.glance_wv.is_some()
            && self.glance_profile == profile_name
        {
            return true;
        }
        if let Some(prev) = self.glance_ctrl.take() {
            close_controller(prev);
        }
        self.glance_wv = None;
        let Ok((ctrl, wv)) = create_controller_sync(
            &self.env,
            self.window.hwnd_glance_content,
            false,
            profile_name.as_deref(),
        ) else {
            return false;
        };
        apply_browser_identity(&wv, &self.browser_identity);
        let cloak = build_webview_cloak_script(&generate_bridge_token());
        add_document_created_script_fire_and_forget(&wv, &cloak);
        wire_auxiliary_events(
            AuxWebViewTarget::Glance,
            &wv,
            &ctrl,
            &self.env,
            &self.adblock_event_refs(),
            &self.security_state,
            self.tx.clone(),
        );
        self.glance_ctrl = Some(ctrl);
        self.glance_wv = Some(wv);
        self.glance_profile = profile_name;
        true
    }

    pub(super) fn open_glance(&mut self, raw_url: &str) {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://"))
        {
            return;
        }
        let cleaned = self.maybe_clean_url(trimmed);
        let clean = cleaned.as_str();
        self.close_popup();
        if !self.ensure_glance_webview() {
            self.create_tab(clean, false, true, false);
            return;
        }
        self.glance_url = clean.to_string();
        self.glance_title = clean.to_string();
        self.glance_open = true;
        self.sync_esc_intercept();

        if let Some(wv) = &self.glance_wv {
            ensure_webview_resumed(wv);
            set_memory_target_low(wv, false);
            navigate(wv, clean);
        }
        let (gw, gh) = self.window.show_glance(
            &self.glance_title,
            &self.glance_url,
            self.settings.theme == "light",
            self.is_en(),
        );
        if let Some(ctrl) = &self.glance_ctrl {
            set_controller_bounds(ctrl, gw, gh);
            set_controller_visible(ctrl, true);
        }
    }

    pub(super) fn close_glance(&mut self) {
        if !self.glance_open {
            return;
        }
        self.glance_open = false;
        self.sync_esc_intercept();
        self.window.hide_glance();
        if let Some(ctrl) = &self.glance_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.glance_wv {
            navigate(wv, "about:blank");
            set_memory_target_low(wv, true);
        }
    }

    pub(super) fn promote_glance_to_tab(&mut self) {
        let url = self.glance_url.clone();
        self.close_glance();
        if !url.is_empty() && url != "about:blank" {
            self.create_tab(&url, false, true, false);
        }
    }
}
