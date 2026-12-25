use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_14};
use webview2_com::ClearServerCertificateErrorActionsCompletedHandler;
use windows_core::Interface;

use crate::adblock_engine::{compile_engine_off_thread, download_filter_lists};
use crate::events::BgEvent;
use crate::extensions::{
    build_extension_info, find_extension_updates, format_permission_list, read_extension_consent,
    ExtensionUpdate,
};
use crate::importer::{
    detect_installed_browsers, import_from_detected_browser, BrowserEngineKind, DetectedBrowser,
};
use crate::ipc::{
    BrowserStateSnapshot, DetectedBrowserInfo, HostEvent, PendingPasswordPrompt,
    RecentlyClosedTabItem, SavedPasswordItem, SiteCredentialSummary, SitePermissionItem,
    TabSummary,
};
use crate::security::{build_privacy_shield_script, check_homograph_host};
use crate::sync::sync_with_folder;
use crate::urls::{internal_page_name, to_display_url, to_real_url, INTERNAL_PAGES};
use crate::util::{extract_host, is_http_url, PERMISSION_KINDS};
use crate::webview::{
    add_browser_extension, add_document_created_script, allow_tab_internal_nav,
    apply_tab_security_settings,
    build_find_in_page_script, clear_browsing_data, close_controller, execute_find_in_page,
    execute_script, get_source_url, go_back, go_forward, hard_reload, move_focus_programmatic,
    navigate, open_devtools, post_json, reload, remove_document_created_script, set_controller_visible,
    set_muted, set_zoom_factor, show_system_print_ui, stop, url_origin, TabScriptKind,
};
use crate::window::{clear_clipboard_if_matches, copy_text_to_clipboard};
use crate::youtube_adblock::YOUTUBE_ADBLOCK_SCRIPT;

use super::BrowserApp;

fn clear_cert_error_actions(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(wv14) = webview.cast::<ICoreWebView2_14>() {
            let handler =
                ClearServerCertificateErrorActionsCompletedHandler::create(Box::new(|_| Ok(())));
            let _ = wv14.ClearServerCertificateErrorActions(&handler);
        }
    }
}

impl BrowserApp {
    pub(super) fn should_enable_youtube_adblock(&self) -> bool {
        self.settings.adblock_enabled
            && !self
                .adblock
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .is_host_whitelisted("youtube.com")
    }

    pub(super) fn should_enable_privacy_script(&self) -> bool {
        self.settings.anti_fingerprint.eq_ignore_ascii_case("strict")
    }

    pub(super) fn sync_privacy_scripts(&mut self) {
        let enable = self.should_enable_privacy_script();
        let wl = if enable {
            self.adblock
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .list_whitelist()
        } else {
            Vec::new()
        };
        for t in &mut self.tabs {
            let Some(wv) = &t.webview else {
                t.privacy_script_id = None;
                continue;
            };
            if let Some(old_id) = t.privacy_script_id.take() {
                remove_document_created_script(wv, &old_id);
            }
            if enable {
                let script = build_privacy_shield_script(
                    &self.settings.anti_fingerprint,
                    self.privacy_seed,
                    &t.internal_sym_key,
                    &wl,
                );
                add_document_created_script(
                    wv,
                    &script,
                    t.id,
                    TabScriptKind::Privacy,
                    self.tx.clone(),
                );
            }
        }
    }

    pub(super) fn sync_tab_security_settings(&self) {
        let perms = self
            .site_permissions
            .read()
            .unwrap_or_else(|e| e.into_inner());
        for t in &self.tabs {
            if let Some(wv) = &t.webview {
                let origin = url_origin(t.pending_nav_url.as_deref().unwrap_or(&t.url));
                let js_enabled = if origin.is_empty() {
                    true
                } else {
                    perms
                        .get(&(origin, "javascript".to_string()))
                        .map(|v| v != "deny")
                        .unwrap_or(true)
                };
                apply_tab_security_settings(
                    wv,
                    js_enabled,
                    self.settings.autofill_enabled && !t.is_private,
                    false,
                );
            }
        }
    }

    pub(super) fn sync_youtube_adblock_scripts(&mut self) {
        let enable = self.should_enable_youtube_adblock();
        for t in &mut self.tabs {
            let Some(wv) = &t.webview else {
                t.yt_adblock_script_id = None;
                continue;
            };
            if enable {
                if t.yt_adblock_script_id.is_none() {
                    add_document_created_script(
                        wv,
                        YOUTUBE_ADBLOCK_SCRIPT,
                        t.id,
                        TabScriptKind::Feature,
                        self.tx.clone(),
                    );
                }
            } else if let Some(sid) = t.yt_adblock_script_id.take() {
                remove_document_created_script(wv, &sid);
            }
        }
    }

    pub(super) fn clear_saved_password_clipboard(&mut self) {
        if let Some((_seq, secret)) = self.clipboard_clear_secret.take() {
            clear_clipboard_if_matches(self.window.hwnd_main, &secret);
        }
    }

    pub(super) fn lock_browser(&mut self) {
        if self.is_locked {
            return;
        }
        self.is_locked = true;
        self.clear_saved_password_clipboard();
        if self.vault.requires_pin() {
            self.vault.lock();
            self.pending_password_save = None;
            self.sync_password_autofill_all_tabs();
        }
        self.dismiss_all_pending_dialogs();
        self.dismiss_floating_overlays();
        self.close_popup_with_opts(true, false);
        self.close_glance();
        if self.miniplayer_tab_id.is_some() {
            self.exit_miniplayer(true, false);
        }
        for t in &self.tabs {
            t.set_visible_cached(false);
        }
        if let Some(ctrl) = &self.side_panel_ctrl {
            set_controller_visible(ctrl, false);
        }
        self.window.set_lock_screen(true);
        set_controller_visible(&self.shell_ctrl, true);
        move_focus_programmatic(&self.shell_ctrl);
        self.mark_shell_dirty();
        self.refresh_open_internal_pages("passwords");
        self.refresh_open_internal_pages("settings");
        self.flush_ui_updates();
    }

    pub(super) fn lock_vault_only(&mut self) {
        if !self.vault.requires_pin() {
            return;
        }
        self.vault.lock();
        self.clear_saved_password_clipboard();
        self.pending_password_save = None;
        self.sync_password_autofill_all_tabs();
        self.mark_shell_dirty();
        self.refresh_open_internal_pages("passwords");
        self.refresh_open_internal_pages("settings");
    }

    pub(super) fn unlock_vault_with_pin(&mut self, pin: &str) -> Result<(), String> {
        self.vault.unlock_with_pin(&self.storage, pin)?;
        if self.vault.migrate_legacy_records(&self.storage) > 0 {
            self.refresh_saved_passwords_cache();
        }
        self.sync_password_autofill_all_tabs();
        self.mark_shell_dirty();
        self.refresh_open_internal_pages("passwords");
        self.refresh_open_internal_pages("settings");
        if !self.is_secondary_window
            && self.settings.sync_auto_enabled
            && !self.settings.sync_folder_path.trim().is_empty()
            && self.has_sync_passphrase
        {
            self.run_sync_now(true);
        }
        Ok(())
    }

    pub(super) fn unlock_browser(&mut self) {
        if !self.is_locked {
            return;
        }
        self.is_locked = false;
        self.pin_failed_attempts = 0;
        self.pin_locked_until = None;
        self.window.set_lock_screen(false);
        let visible_pair = self.active_split_pair();
        for t in &self.tabs {
            if Self::tab_matches_visible(t.id, self.active_tab_id, visible_pair)
                && !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(t.id))
            {
                t.set_visible_cached(true);
            }
        }
        self.update_layout();
        self.mark_shell_dirty();
        self.flush_ui_updates();
        let queued = std::mem::take(&mut self.pending_external_urls);
        for url in queued {
            self.create_tab(&url, self.start_private, true, false);
        }
    }

    pub(super) fn burn_session(&mut self) {
        self.dismiss_all_pending_dialogs();
        self.clear_saved_password_clipboard();
        self.pending_password_save = None;
        if self.vault.requires_pin() {
            self.vault.lock();
        }
        if self.miniplayer_tab_id.is_some() {
            self.exit_miniplayer(true, false);
        }
        self.close_glance();
        self.close_side_panel();
        self.split_pair = None;
        let _ = self.storage.clear_closed_tabs();
        clear_cert_error_actions(&self.shell_wv);
        let mut cleared_profiles = std::collections::HashSet::new();
        for t in &self.tabs {
            if let Some(wv) = &t.webview {
                let profile_key = (
                    t.is_private,
                    self.effective_profile_name(t.is_private, t.is_pinned, &t.workspace_id),
                );
                if (profile_key.0 || profile_key.1.is_some())
                    && cleared_profiles.insert(profile_key)
                {
                    clear_cert_error_actions(wv);
                }
            }
        }
        for mut t in self.tabs.drain(..) {
            if let Some(ctrl) = t.controller.take() {
                close_controller(ctrl);
            }
        }
        {
            let mut sec = self
                .security_state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            sec.pending_https_upgrades.clear();
            sec.allowed_internal_nav.clear();
            sec.last_top_nav_url.clear();
            sec.https_exceptions.clear();
            sec.threat_bypass_hosts.clear();
            sec.cert_bypass_hosts.clear();
            sec.popup_allowed_hosts.clear();
        }
        self.favicon_cache.clear();
        self.shell_dirty_favicons = true;
        self.active_tab_id = 0;
        self.clear_downloads_list();
        let _ = self.storage.clear_history();
        let _ = self.storage.clear_favicons();
        let _ = self.storage.clear_session_tabs();
        if let Some(p7) = &self.profile7 {
            clear_browsing_data(p7, true, true, true, self.tx.clone());
        }
        let home = self.settings.home_url.clone();
        self.create_tab(&home, false, true, false);
        self.send_toast(
            self.tr("Đã đốt sạch phiên duyệt web!", "Burned browsing session!"),
            "success",
        );
    }

    pub(super) fn clear_downloads_list(&mut self) {
        self.downloads
            .retain(|d| matches!(d.state.as_str(), "in_progress" | "paused" | "pending_confirm"));
        let _ = self.storage.clear_downloads();
        self.shell_dirty_downloads = true;
        self.mark_shell_dirty();
    }

    pub(super) fn toggle_bookmarks_bar(&mut self) {
        self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
        let _ = self.storage.save_settings(&self.settings);
        self.update_layout();
        self.mark_shell_dirty();
    }

    pub(super) fn request_lock_browser(&mut self) {
        if self.pin_hash.is_some() {
            self.lock_browser();
        } else {
            self.send_toast(
                self.tr(
                    "Hãy đặt mã PIN trước trong Cài đặt → Bảo mật",
                    "Set a PIN first in Settings → Security",
                ),
                "info",
            );
        }
    }

    pub(super) fn sync_esc_intercept(&self) {
        let active_loading = self
            .tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .is_some_and(|t| t.is_loading);
        let intercept = self.glance_open
            || self.popup_kind.is_some()
            || self.find_bar_open
            || (self.window.is_fullscreen() && !self.html_fullscreen)
            || active_loading;
        self.esc_intercept_active
            .store(intercept, Ordering::Relaxed);
    }

    pub(super) fn toggle_fullscreen_mode(&mut self) {
        self.dismiss_floating_overlays();
        if self.html_fullscreen {
            if let Some(wv) = self.active_tab_webview() {
                execute_script(
                    wv,
                    "if (document.fullscreenElement && document.exitFullscreen) { document.exitFullscreen().catch(()=>{}); }",
                );
            }
        }
        self.html_fullscreen = false;
        self.window.toggle_fullscreen();
        self.update_layout();
        self.sync_esc_intercept();
    }

    pub(super) fn sync_auxiliary_theme(&self) {
        let light = self.settings.theme == "light";
        let en = self.is_en();
        if self.side_panel_open {
            self.window
                .update_panel_chrome(&self.side_panel_title, &self.side_panel_url, light, en);
        }
        if self.glance_open {
            self.window
                .update_glance_header(&self.glance_title, &self.glance_url, light, en);
        }
    }

    pub(super) fn open_command_palette(&mut self) {
        let (cw, _) = self.window.client_size();
        let scale = self.window.dpi_scale();
        let client_w_css = (cw as f64) / scale;
        let width = 560.0_f64.min((client_w_css - 24.0).max(300.0));
        let anchor_x = ((client_w_css - width) / 2.0).max(8.0);
        let anchor_y = self.window.top_inset_css() + self.top_offset_for_content_css() + 14.0;
        self.open_ui_popup("palette", anchor_x, anchor_y, width, 400.0);
    }

    pub(super) fn handle_palette_action(&mut self, action: &str) {
        match action {
            "split_toggle" => self.toggle_split_view(),
            "split_swap" => self.swap_split_panes(),
            "split_close" => self.close_split_view(),
            "new_workspace" => {
                let (cw, _) = self.window.client_size();
                let scale = self.window.dpi_scale();
                let client_w_css = (cw as f64) / scale;
                let anchor_x = if self.settings.sidebar_collapsed {
                    12.0
                } else {
                    18.0
                };
                let anchor_y = self.window.top_inset_css() + self.top_offset_for_content_css() + 16.0;
                let w = 310.0_f64.min((client_w_css - 24.0).max(260.0));
                self.open_ui_popup("workspaces", anchor_x, anchor_y, w, 390.0);
            }
            "toggle_sidebar" => self.toggle_sidebar(),
            "toggle_auto_hide_top" => self.toggle_auto_hide_top_bar(),
            "open_media" => self.open_media_controls_popup(),
            "toggle_miniplayer" => self.toggle_miniplayer(None),
            "toggle_bookmarks_bar" => self.toggle_bookmarks_bar(),
            "private_tab" => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, true, true, false);
            }
            "new_tab" => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, self.start_private, true, false);
            }
            "sleep_idle" => {
                let ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.id != self.active_tab_id
                            && !self.is_tab_in_active_split(t.id)
                            && !t.is_pinned
                            && !t.is_sleeping
                            && !t.is_playing_audio
                    })
                    .map(|t| t.id)
                    .collect();
                let count = ids.len();
                for id in ids {
                    self.sleep_tab_by_id(id);
                }
                let msg = if self.is_en() {
                    format!("Put {} background tab(s) to sleep", count)
                } else {
                    format!("Đã ngủ đông {} tab nền", count)
                };
                self.send_toast(&msg, "info");
            }
            "toggle_theme" => {
                self.settings.theme = if self.settings.theme == "light" {
                    "dark".to_string()
                } else {
                    "light".to_string()
                };
                let _ = self.storage.save_settings(&self.settings);
                self.window.set_window_theme(self.settings.theme == "light");
                self.sync_auxiliary_theme();
                self.sync_password_autofill_all_tabs();
                self.update_layout();
                self.mark_shell_dirty();
                for page in INTERNAL_PAGES.iter().filter(|p| p.in_omnibox).map(|p| p.slug) {
                    self.refresh_open_internal_pages(page);
                }
            }
            "new_window" => {
                if let Err(err) = crate::os_integration::spawn_new_window(&[], self.dev_mode) {
                    self.send_toast(&err, "error");
                }
            }
            "sync_now" => self.run_sync_now(false),
            "open_settings" => self.open_internal_new_tab("settings"),
            "open_bookmarks" => self.open_internal_new_tab("bookmarks"),
            "open_history" => self.open_internal_new_tab("history"),
            "open_downloads" => self.open_internal_new_tab("downloads"),
            "open_passwords" => self.open_internal_new_tab("passwords"),
            "open_extensions" => self.open_internal_new_tab("extensions"),
            "open_adblock" => self.open_internal_new_tab("adblock"),
            "devtools" => self.open_devtools(),
            "fullscreen" => self.toggle_fullscreen_mode(),
            "reopen_tab" => self.reopen_closed_tab(),
            "copy_clean_url" => self.copy_clean_url(None),
            "copy_markdown_link" => self.copy_markdown_link(None),
            "hard_reload" => self.hard_reload_active_tab(),
            "mute_active_tab" => self.toggle_mute_tab(self.active_tab_id, true),
            "bookmark_all_tabs" => self.bookmark_all_open_tabs(),
            "close_duplicates" => self.close_duplicate_tabs(),
            "toggle_reader" => self.toggle_reader_mode(),
            "capture_visible" => self.capture_screenshot(false),
            "capture_full" => self.capture_screenshot(true),
            "toggle_side_panel" => self.toggle_side_panel(),
            _ => {}
        }
    }

    fn open_internal_new_tab(&mut self, slug: &str) {
        self.create_tab(&format!("ferox://{}", slug), false, true, false);
    }

    pub(super) fn navigate_active_tab(&mut self, raw_url: &str) {
        let cleaned = self.maybe_clean_url(raw_url);
        let display = to_display_url(&cleaned);
        let real = to_real_url(&display);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            let tid = t.id;
            t.spoof_warning =
                check_homograph_host(&display).map(|s| (s.unicode_host, s.punycode_host));
            t.user_nav_url = Some(display.clone());
            t.url = display;
            if let Some(wv) = &t.webview {
                allow_tab_internal_nav(&self.security_state, tid, &real);
                navigate(wv, &real);
            }
        }
        self.session_dirty = true;
        self.mark_shell_dirty();
    }

    pub(super) fn go_back(&self) {
        if let Some(wv) = self.active_tab_webview() {
            go_back(wv);
        }
    }

    pub(super) fn go_forward(&self) {
        if let Some(wv) = self.active_tab_webview() {
            go_forward(wv);
        }
    }

    pub(super) fn reload_active_tab(&self) {
        self.reload_tab(self.active_tab_id);
    }

    pub(super) fn reload_tab(&self, tab_id: u64) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
            if let Some(wv) = &t.webview {
                if t.url.starts_with("ferox://error") {
                    if let Some(orig) = t.error_original_url.as_deref().filter(|s| !s.is_empty()) {
                        navigate(wv, orig);
                        return;
                    }
                }
                reload(wv);
            }
        }
    }

    pub(super) fn hard_reload_active_tab(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                if t.url.starts_with("ferox://error") {
                    if let Some(orig) = t.error_original_url.as_deref().filter(|s| !s.is_empty()) {
                        navigate(wv, orig);
                        return;
                    }
                }
                hard_reload(wv);
            }
        }
    }

    pub(super) fn toggle_mute_tab(&mut self, tab_id: u64, show_toast: bool) {
        let mut next_muted = None;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            let next = !t.is_muted;
            t.is_muted = next;
            if let Some(wv) = &t.webview {
                set_muted(wv, next);
            }
            next_muted = Some(next);
        }
        if let Some(muted) = next_muted {
            self.mark_shell_dirty();
            if show_toast {
                let msg = if muted {
                    self.tr("Đã tắt tiếng tab", "Muted tab")
                } else {
                    self.tr("Đã bật tiếng tab", "Unmuted tab")
                };
                self.send_toast(msg, "info");
            }
        }
    }

    pub(super) fn copy_markdown_link(&self, explicit_tab_id: Option<u64>) {
        let tid = explicit_tab_id.unwrap_or(self.active_tab_id);
        let Some((title, url)) = self
            .tabs
            .iter()
            .find(|t| t.id == tid)
            .map(|t| (t.title.clone(), t.url.clone()))
        else {
            return;
        };
        let clean = self.maybe_clean_url(&url);
        let safe_title = title.replace('[', "(").replace(']', ")");
        let md = format!(
            "[{}]({})",
            if safe_title.trim().is_empty() {
                &clean
            } else {
                &safe_title
            },
            clean
        );
        if copy_text_to_clipboard(self.window.hwnd_main, &md) {
            self.send_toast(
                self.tr("Đã sao chép liên kết Markdown", "Copied Markdown link"),
                "success",
            );
        }
    }

    pub(super) fn bookmark_all_open_tabs(&mut self) {
        let ws_id = self.active_workspace_id.clone();
        let mut added = 0usize;
        let existing_urls: std::collections::HashSet<String> = self
            .bookmarks_cache
            .iter()
            .map(|b| b.url.clone())
            .collect();
        let targets: Vec<(String, String)> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.is_private
                    && (t.is_pinned || t.workspace_id == ws_id)
                    && (t.url.starts_with("http://") || t.url.starts_with("https://"))
                    && !existing_urls.contains(&t.url)
            })
            .map(|t| {
                let title = if t.title.trim().is_empty() {
                    t.url.clone()
                } else {
                    t.title.clone()
                };
                (title, t.url.clone())
            })
            .collect();
        for (title, url) in targets {
            if self.storage.add_bookmark(&title, &url).is_ok() {
                added += 1;
            }
        }
        if added > 0 {
            self.refresh_bookmarks_cache();
            self.mark_shell_dirty();
            self.refresh_open_internal_pages("bookmarks");
            let msg = if self.is_en() {
                format!("Bookmarked {} open tab(s)", added)
            } else {
                format!("Đã lưu {} tab vào dấu trang", added)
            };
            self.send_toast(&msg, "success");
        } else {
            self.send_toast(
                self.tr("Tất cả tab web đều đã có trong dấu trang", "All web tabs are already bookmarked"),
                "info",
            );
        }
    }

    pub(super) fn stop_active_tab(&self) {
        if let Some(wv) = self.active_tab_webview() {
            stop(wv);
        }
    }

    pub(super) fn adjust_zoom(&mut self, delta: f64) {
        let current = self
            .tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .map(|t| t.zoom_factor)
            .unwrap_or(1.0);
        self.set_zoom((current + delta).clamp(0.25, 3.0));
    }

    pub(super) fn set_zoom(&mut self, zoom: f64) {
        let rounded = (zoom.clamp(0.25, 3.0) * 100.0).round() / 100.0;
        let mut persist_host = None;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            t.zoom_factor = rounded;
            if let Some(ctrl) = &t.controller {
                set_zoom_factor(ctrl, rounded);
            }
            if !t.is_private && is_http_url(&t.url) {
                let h = extract_host(&t.url);
                if !h.is_empty() {
                    persist_host = Some(h);
                }
            }
        }
        if let Some(host) = persist_host {
            if (rounded - 1.0).abs() < 0.005 {
                self.site_zooms.remove(&host);
            } else {
                self.site_zooms.insert(host.clone(), rounded);
            }
            let _ = self.storage.set_site_zoom(&host, rounded);
        }
        self.mark_shell_dirty();
    }

    pub(super) fn run_find_in_page(&mut self, query: String, forward: bool, match_case: bool) {
        self.last_find_query = query.clone();
        self.last_find_match_case = match_case;
        if query.trim().is_empty() {
            self.send_chrome_event(&HostEvent::FindResult {
                query,
                found: true,
                active_match: 0,
                total_matches: 0,
            });
            return;
        }
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &tab.webview {
                if let Some(js) = build_find_in_page_script(&query, forward, match_case) {
                    execute_find_in_page(wv, &js, query, self.tx.clone());
                }
            }
        }
    }

    pub(super) fn refresh_saved_passwords_cache(&mut self) {
        self.saved_passwords_cache = self.storage.list_saved_passwords();
    }

    pub(super) fn get_detected_browsers_cached(&self) -> Vec<DetectedBrowser> {
        let mut guard = self.detected_browsers_cache.borrow_mut();
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
        let detected = detect_installed_browsers();
        *guard = Some(detected.clone());
        detected
    }

    pub(super) fn rescan_detected_browsers(&self) -> Vec<DetectedBrowser> {
        let detected = detect_installed_browsers();
        *self.detected_browsers_cache.borrow_mut() = Some(detected.clone());
        detected
    }

    pub(super) fn open_devtools(&self) {
        if let Some(wv) = self.active_tab_webview() {
            open_devtools(wv);
        }
    }

    pub(super) fn print_active_tab(&self) {
        if let Some(wv) = self.active_tab_webview() {
            show_system_print_ui(wv);
        }
    }

    fn active_tab_webview(&self) -> Option<&webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2> {
        self.tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .and_then(|t| t.webview.as_ref())
    }

    pub(super) fn refresh_bookmarks_cache(&mut self) {
        self.bookmarks_cache = self.storage.list_bookmarks();
        self.shell_dirty_bookmarks = true;
    }

    pub(super) fn toggle_current_bookmark(&mut self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            let _ = self.storage.toggle_bookmark(&t.title, &t.url);
            self.refresh_bookmarks_cache();
            self.mark_shell_dirty();
            self.refresh_open_internal_pages("bookmarks");
        }
    }

    pub(super) fn close_find_bar(&mut self) {
        if self.find_bar_open {
            self.find_bar_open = false;
            self.update_layout();
            self.mark_shell_dirty();
        }
    }

    /// Asks for consent, then installs. `managed` folders are Ferox's own copy and are removed when
    /// the user declines.
    pub(super) fn confirm_and_add_extension(&mut self, dir: &Path, managed: bool) {
        let consent = match read_extension_consent(dir) {
            Ok(c) => c,
            Err(err) => {
                if managed {
                    self.delete_managed_extension_dir(&dir.to_string_lossy());
                }
                self.send_toast(&err, "error");
                return;
            }
        };
        let list = format_permission_list(&consent.permissions, self.is_en());
        let message = if self.is_en() {
            format!("Install extension \"{}\"?\n\nIt can use:\n{}", consent.name, list)
        } else {
            format!("Cài extension \"{}\"?\n\nExtension này có quyền:\n{}", consent.name, list)
        };
        if !self.window.confirm("Ferox Browser", &message) {
            if managed {
                self.delete_managed_extension_dir(&dir.to_string_lossy());
            }
            return;
        }
        if let Some(p7) = &self.profile7 {
            add_browser_extension(p7, dir, self.tx.clone());
        }
    }

    /// Deletes an extension folder only if it is Ferox's own copy inside `extensions/`.
    pub(super) fn delete_managed_extension_dir(&self, install_path: &str) {
        if install_path.trim().is_empty() {
            return;
        }
        let managed_root = self.data_dir.join("extensions");
        if let (Ok(root), Ok(dir)) = (
            std::fs::canonicalize(&managed_root),
            std::fs::canonicalize(install_path),
        ) {
            if dir.starts_with(&root) && dir != root {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    pub(super) fn start_extension_update_check(&self) {
        let installed: Vec<PathBuf> = self
            .extensions_meta
            .values()
            .map(|m| PathBuf::from(&m.install_path))
            .collect();
        if self.is_secondary_window || installed.is_empty() {
            return;
        }
        let root = self.data_dir.join("extensions");
        let version = crate::webview::get_browser_version(&self.env);
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let updates = find_extension_updates(&installed, &root, version.as_deref());
            if !updates.is_empty() {
                tx.emit(BgEvent::ExtensionUpdatesFound(updates));
            }
        });
    }

    pub(super) fn on_extension_updates_found(&mut self, updates: Vec<ExtensionUpdate>) {
        let root = self.data_dir.join("extensions");
        let mut staged = 0usize;
        for update in updates {
            if !update.new_permissions.is_empty() {
                let list = format_permission_list(&update.new_permissions, self.is_en());
                let message = if self.is_en() {
                    format!(
                        "\"{}\" {} asks for new permissions:\n{}\n\nUpdate it?",
                        update.name, update.version, list
                    )
                } else {
                    format!(
                        "\"{}\" {} yêu cầu thêm quyền:\n{}\n\nCập nhật?",
                        update.name, update.version, list
                    )
                };
                if self.is_locked {
                    update.discard();
                    continue;
                }
                if !self.window.confirm("Ferox Browser", &message) {
                    update.decline(&root);
                    continue;
                }
            }
            match update.stage(&root) {
                Ok(()) => staged += 1,
                Err(err) => {
                    eprintln!("Could not stage extension update: {}", err);
                    update.discard();
                }
            }
        }
        if staged > 0 {
            let message = if self.is_en() {
                format!("{} extension update(s) will apply the next time Ferox starts", staged)
            } else {
                format!("{} bản cập nhật extension sẽ được áp dụng khi mở lại Ferox", staged)
            };
            self.send_toast(&message, "info");
        }
    }

    pub(super) fn refresh_extensions_cache(&mut self) {
        self.extensions_cache = self
            .extensions_runtime
            .iter()
            .map(|rt| {
                build_extension_info(
                    rt.id.clone(),
                    rt.wv_name.clone(),
                    rt.enabled,
                    self.extensions_meta.get(&rt.id),
                )
            })
            .collect();
        self.shell_dirty_extensions = true;
    }

    pub(super) fn build_state_snapshot(&self, force_all: bool) -> BrowserStateSnapshot {
        let ab = self.adblock.read().unwrap_or_else(|e| e.into_inner());
        let perms_for_tabs = self
            .site_permissions
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let tabs: Vec<TabSummary> = self
            .tabs
            .iter()
            .map(|t| {
                let org = url_origin(&t.url);
                let js_disabled = !org.is_empty()
                    && perms_for_tabs
                        .get(&(org, "javascript".to_string()))
                        .is_some_and(|v| v == "deny");
                let effective_display = if t.url.starts_with("ferox://error") {
                    t.error_original_url
                        .clone()
                        .unwrap_or_else(|| t.url.clone())
                } else {
                    t.url.clone()
                };
                TabSummary {
                    id: t.id,
                    title: t.title.clone(),
                    url: t.url.clone(),
                    display_url: effective_display.clone(),
                    host: extract_host(&effective_display),
                    favicon_url: t.favicon_url.clone(),
                    is_loading: t.is_loading,
                    can_go_back: t.can_go_back,
                    can_go_forward: t.can_go_forward,
                    is_pinned: t.is_pinned,
                    is_muted: t.is_muted,
                    is_playing_audio: t.is_playing_audio,
                    is_sleeping: t.is_sleeping,
                    is_private: t.is_private,
                    zoom_factor: t.zoom_factor,
                    blocked_count: ab.tab_blocked_count(t.id),
                    workspace_id: t.workspace_id.clone(),
                    group_name: t.group_name.clone(),
                    group_color: t.group_color.clone(),
                    in_miniplayer: self.miniplayer_tab_id == Some(t.id),
                    is_spoof_warning: t.spoof_warning.is_some(),
                    spoof_punycode: t
                        .spoof_warning
                        .as_ref()
                        .map(|(_, p)| p.clone())
                        .unwrap_or_default(),
                    cert_error: t.cert_error.clone(),
                    blocked_popups: t.blocked_popups.clone(),
                    js_disabled,
                }
            })
            .collect();
        drop(perms_for_tabs);

        let media_sessions = self.collect_media_sessions();
        let active_tab_ref = self.tabs.iter().find(|t| t.id == self.active_tab_id);
        let active_url = active_tab_ref.map(|t| t.url.as_str()).unwrap_or("");
        let active_is_priv = active_tab_ref.is_some_and(|t| t.is_private);
        let active_host = extract_host(active_url);
        let origin = url_origin(active_url);
        let active_site_passwords: Vec<SiteCredentialSummary> =
            if self.vault.is_unlocked() && !active_is_priv && !origin.is_empty() {
                let mut exact_list = Vec::new();
                let mut same_site_list = Vec::new();
                for p in &self.saved_passwords_cache {
                    if p.origin == origin {
                        exact_list.push(SiteCredentialSummary {
                            id: p.id,
                            origin: p.origin.clone(),
                            username: p.username.clone(),
                            exact: true,
                        });
                    } else if crate::security::can_autofill_origin(&origin, &p.origin) {
                        same_site_list.push(SiteCredentialSummary {
                            id: p.id,
                            origin: p.origin.clone(),
                            username: p.username.clone(),
                            exact: false,
                        });
                    }
                }
                exact_list.extend(same_site_list);
                exact_list
            } else {
                Vec::new()
            };
        let pending_password_prompt = if self.vault.is_unlocked() {
            self.pending_password_save
                .as_ref()
                .filter(|p| !active_is_priv && p.origin == origin)
                .map(|p| PendingPasswordPrompt {
                    origin: p.origin.clone(),
                    host: p.host.clone(),
                    username: p.username.clone(),
                    is_update: p.is_update,
                })
        } else {
            None
        };
        let current_is_bookmarked =
            !active_url.is_empty() && self.bookmarks_cache.iter().any(|b| b.url == active_url);
        let current_site_whitelisted = ab.is_host_whitelisted(&active_host);
        let perms_map = self
            .site_permissions
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let active_site_permissions = PERMISSION_KINDS
            .iter()
            .map(|&kind| SitePermissionItem {
                kind: kind.to_string(),
                state: perms_map
                    .get(&(origin.clone(), kind.to_string()))
                    .cloned()
                    .unwrap_or_else(|| "ask".to_string()),
            })
            .collect();
        drop(perms_map);

        let bookmarks = (force_all || self.shell_dirty_bookmarks)
            .then(|| self.bookmarks_cache.clone());
        let extensions = (force_all || self.shell_dirty_extensions)
            .then(|| self.extensions_cache.clone());
        let downloads = (force_all || self.shell_dirty_downloads)
            .then(|| self.downloads.clone());
        let favicon_cache = (force_all || self.shell_dirty_favicons)
            .then(|| self.favicon_cache.clone());
        let split = self.active_split_pair();

        BrowserStateSnapshot {
            tabs,
            active_tab_id: self.active_tab_id,
            settings: self.settings.clone(),
            bookmarks,
            current_is_bookmarked,
            extensions,
            downloads,
            adblock_enabled: ab.is_enabled(),
            current_site_whitelisted,
            total_blocked_count: ab.total_blocked_count(),
            find_bar_open: self.find_bar_open,
            reader_mode_active: self
                .tabs
                .iter()
                .find(|t| t.id == self.active_tab_id)
                .is_some_and(|t| t.reader_mode_active),
            is_maximized: self.window.is_maximized(),
            sidebar_floating: self.sidebar_overlay.hover_open,
            chrome_floating: self.top_chrome_overlay.hover_open,
            shell_chrome_height: self.visible_chrome_height_css(),
            workspaces: self.workspaces.clone(),
            active_workspace_id: self.active_workspace_id.clone(),
            split_left_id: split.map(|(l, _)| l),
            split_right_id: split.map(|(_, r)| r),
            is_split_active: split.is_some(),
            active_site_permissions,
            media_sessions,
            miniplayer_tab_id: self.miniplayer_tab_id,
            side_panel_open: self.side_panel_open,
            side_panel_url: self.side_panel_url.clone(),
            web_panels: (force_all || self.shell_dirty_web_panels)
                .then(|| self.web_panels.clone()),
            favicon_cache,
            is_locked: self.is_locked,
            has_pin: self.pin_hash.is_some(),
            restart_required: self.restart_required,
            pending_update_version: self
                .pending_update_installer
                .as_ref()
                .map(|p| p.version.clone()),
            active_site_passwords,
            pending_password_prompt,
            has_sync_passphrase: self.has_sync_passphrase,
            vault_status: self.vault.status_info(),
            memory: self.memory_snapshot.clone(),
        }
    }

    pub(super) fn mark_shell_dirty(&mut self) {
        self.shell_state_dirty = true;
        self.sync_esc_intercept();
    }

    pub fn flush_ui_updates(&mut self) {
        if self.shell_state_dirty {
            self.shell_state_dirty = false;
            let snapshot = self.build_state_snapshot(false);
            let ev = HostEvent::StateUpdate(snapshot);
            if let Ok(json) = serde_json::to_string(&ev) {
                post_json(&self.shell_wv, &json);
            }
            self.push_popup_state_update();
            self.shell_dirty_bookmarks = false;
            self.shell_dirty_extensions = false;
            self.shell_dirty_downloads = false;
            self.shell_dirty_web_panels = false;
            self.shell_dirty_favicons = false;
        }
    }

    pub(super) fn spawn_adblock_rebuild(&mut self) {
        self.adblock_rebuild_gen = self.adblock_rebuild_gen.wrapping_add(1);
        let generation = self.adblock_rebuild_gen;
        let inputs = self
            .adblock
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .prepare_rebuild_inputs();
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let compiled = compile_engine_off_thread(inputs);
            tx.emit(BgEvent::AdblockEngineCompiled {
                generation,
                compiled: Box::new(compiled),
            });
        });
    }

    pub(super) fn send_chrome_event(&self, ev: &HostEvent) {
        if let Ok(json) = serde_json::to_string(ev) {
            post_json(&self.shell_wv, &json);
        }
    }

    pub(super) fn send_toast(&self, message: &str, level: &str) {
        self.send_chrome_event(&HostEvent::Toast {
            message: message.to_string(),
            level: level.to_string(),
        });
    }

    pub(super) fn push_internal_page_data(&self, tab_id: u64, page: &str) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let Some(wv) = &tab.webview else { return };

        let active_host = extract_host(&tab.url);
        let ev = HostEvent::PageData {
            page: page.to_string(),
            settings: self.settings.clone(),
            adblock: (page == "adblock" || page == "newtab").then(|| {
                self.adblock
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .snapshot(tab_id, &active_host)
            }),
            extensions: (page == "extensions").then(|| self.extensions_cache.clone()),
            history: (page == "history" || page == "newtab").then(|| {
                if page == "newtab" {
                    self.storage.list_omnibox_history_candidates("", 120)
                } else {
                    self.storage.list_history(250)
                }
            }),
            recently_closed: (page == "history" || page == "newtab").then(|| {
                self.storage
                    .list_closed_tabs(15)
                    .into_iter()
                    .map(|c| RecentlyClosedTabItem {
                        id: c.id,
                        url: c.url,
                        title: c.title,
                        closed_at: c.closed_at,
                    })
                    .collect()
            }),
            bookmarks: (page == "bookmarks" || page == "newtab" || page == "settings")
                .then(|| self.bookmarks_cache.clone()),
            downloads: (page == "downloads").then(|| self.downloads.clone()),
            is_default_browser_registered: (page == "settings")
                .then(crate::os_integration::is_registered_browser),
            detected_browsers: (page == "bookmarks" || page == "history" || page == "settings")
                .then(|| {
                    self.get_detected_browsers_cached()
                        .into_iter()
                        .map(|b| DetectedBrowserInfo {
                            id: b.id,
                            name: b.name,
                            browser_name: b.browser_name,
                            profile_name: b.profile_name,
                            engine: match b.kind {
                                BrowserEngineKind::Chromium => "Chromium".to_string(),
                                BrowserEngineKind::Gecko => "Gecko".to_string(),
                            },
                            detected_via: b.detected_via,
                            exe_path: b.exe_path,
                            profile_dir: b.profile_dir,
                            has_bookmarks: b.bookmarks_path.is_some(),
                            has_history: b.history_path.is_some(),
                            bookmarks_path: b.bookmarks_path,
                            bookmarks_size: b.bookmarks_size,
                            history_path: b.history_path,
                            history_size: b.history_size,
                        })
                        .collect()
                }),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            update_status: (page == "settings").then(|| self.update_status.clone()),
            passwords: (page == "passwords").then(|| {
                if !self.vault.is_unlocked() {
                    return Vec::new();
                }
                self.saved_passwords_cache
                    .iter()
                    .map(|p| {
                        let host = extract_host(&p.origin);
                        SavedPasswordItem {
                            id: p.id,
                            origin: p.origin.clone(),
                            host,
                            username: p.username.clone(),
                            updated_at: p.updated_at,
                        }
                    })
                    .collect()
            }),
            favicon_cache: (page == "newtab"
                || page == "bookmarks"
                || page == "history"
                || page == "passwords"
                || page == "settings")
                .then(|| self.favicon_cache.clone()),
            has_pin: self.pin_hash.is_some(),
            has_sync_passphrase: self.has_sync_passphrase,
            vault_status: self.vault.status_info(),
            restart_required: self.restart_required,
        };
        if let Ok(json) = serde_json::to_string(&ev) {
            post_json(wv, &json);
        }
    }

    pub(super) fn import_browser_data(
        &mut self,
        browser_id: &str,
        want_bookmarks: bool,
        want_history: bool,
        permission_granted: bool,
    ) {
        if !permission_granted {
            self.send_toast(
                self.tr(
                    "Chưa được cấp quyền đọc dữ liệu trình duyệt nguồn",
                    "Permission not granted to read source browser data",
                ),
                "error",
            );
            return;
        }
        if !want_bookmarks && !want_history {
            return;
        }
        let detected = self.get_detected_browsers_cached();
        let Some(browser) = detected.into_iter().find(|x| x.id == browser_id) else {
            self.send_toast(
                self.tr(
                    "Không tìm thấy hồ sơ trình duyệt đã chọn",
                    "Selected browser profile not found",
                ),
                "error",
            );
            return;
        };
        match import_from_detected_browser(&browser, want_bookmarks, want_history) {
            Ok((bms, hist)) => {
                let added_bm = if want_bookmarks {
                    self.storage.import_bookmarks_batch(&bms).unwrap_or(0)
                } else {
                    0
                };
                let added_hist = if want_history {
                    self.storage.import_history_batch(&hist).unwrap_or(0)
                } else {
                    0
                };
                if want_bookmarks {
                    self.refresh_bookmarks_cache();
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("bookmarks");
                }
                if want_history {
                    self.refresh_open_internal_pages("history");
                }
                let en = self.is_en();
                let msg = match (want_bookmarks, want_history) {
                    (true, true) => {
                        if en {
                            format!(
                                "Imported {} new bookmark(s) and {} history item(s) from {}",
                                added_bm, added_hist, browser.name
                            )
                        } else {
                            format!(
                                "Đã nhập {} dấu trang mới và {} mục lịch sử từ {}",
                                added_bm, added_hist, browser.name
                            )
                        }
                    }
                    (true, false) => {
                        if en {
                            format!(
                                "Imported {} new bookmark(s) from {} ({} total)",
                                added_bm,
                                browser.name,
                                bms.len()
                            )
                        } else {
                            format!(
                                "Đã nhập {} dấu trang mới từ {} (tổng {})",
                                added_bm,
                                browser.name,
                                bms.len()
                            )
                        }
                    }
                    (false, true) => {
                        if en {
                            format!(
                                "Imported {} history item(s) from {}",
                                added_hist, browser.name
                            )
                        } else {
                            format!(
                                "Đã nhập {} mục lịch sử từ {}",
                                added_hist, browser.name
                            )
                        }
                    }
                    (false, false) => unreachable!(),
                };
                self.send_toast(&msg, "success");
            }
            Err(err) => self.send_toast(&err, "error"),
        }
    }

    pub(super) fn refresh_open_internal_pages(&self, page: &str) {
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| internal_page_name(&t.url).as_deref() == Some(page))
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.push_internal_page_data(id, page);
        }
        if page == "bookmarks" {
            let settings_ids: Vec<u64> = self
                .tabs
                .iter()
                .filter(|t| internal_page_name(&t.url).as_deref() == Some("settings"))
                .map(|t| t.id)
                .collect();
            for id in settings_ids {
                self.push_internal_page_data(id, "settings");
            }
        }
    }

    pub(super) fn start_filter_list_update(&mut self) {
        let targets = {
            let mut ab = self.adblock.write().unwrap_or_else(|e| e.into_inner());
            if ab.is_updating {
                return;
            }
            ab.is_updating = true;
            ab.enabled_list_targets()
        };
        self.refresh_open_internal_pages("adblock");

        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let results = download_filter_lists(targets);
            tx.emit(BgEvent::FilterListsDownloaded(results));
        });
    }

    pub(super) fn run_sync_now(&mut self, silent: bool) {
        if !self.vault.is_unlocked() {
            if !silent {
                self.send_toast(
                    self.tr(
                        "Kho mật khẩu đang khóa — hãy mở khóa bằng mã PIN trước khi đồng bộ",
                        "Password vault is locked — unlock with your PIN before syncing",
                    ),
                    "error",
                );
            }
            return;
        }
        let folder = self.settings.sync_folder_path.trim().to_string();
        if folder.is_empty() {
            if !silent {
                self.send_toast(
                    self.tr("Hãy chọn thư mục đồng bộ trước", "Choose a sync folder first"),
                    "error",
                );
            }
            return;
        }
        let Some(enc_pass) = self.storage.get_sync_passphrase_enc() else {
            if !silent {
                self.send_toast(
                    self.tr(
                        "Hãy đặt mật khẩu mã hóa đồng bộ trước",
                        "Set a sync passphrase first",
                    ),
                    "error",
                );
            }
            return;
        };
        let Ok(passphrase) = self.vault.decrypt_sync_passphrase(&enc_pass) else {
            if !silent {
                self.send_toast(
                    self.tr(
                        "Không giải mã được mật khẩu đồng bộ đã lưu",
                        "Could not decrypt stored sync passphrase",
                    ),
                    "error",
                );
            }
            return;
        };

        let prev_bm_count = self.bookmarks_cache.len();
        let prev_rules: Vec<String> = self
            .storage
            .list_custom_rules()
            .into_iter()
            .map(|r| r.rule)
            .collect();
        let prev_wl = self.storage.list_whitelist();
        let prev_adblock = self.settings.adblock_enabled;
        let prev_cosmetic = self.settings.cosmetic_filtering;
        let prev_gpc = self.settings.gpc_enabled;
        let prev_fp = self.settings.anti_fingerprint.clone();
        let prev_doh = (
            self.settings.doh_mode.clone(),
            self.settings.doh_provider.clone(),
            self.settings.doh_custom_url.clone(),
        );
        let prev_theme = self.settings.theme.clone();

        match sync_with_folder(
            &self.storage,
            &mut self.settings,
            &self.vault,
            std::path::Path::new(&folder),
            &passphrase,
        ) {
            Ok(summary) => {
                self.refresh_bookmarks_cache();
                self.refresh_saved_passwords_cache();
                self.workspaces = self.storage.list_workspaces();
                let panels = self.storage.list_web_panels().unwrap_or_default();
                self.web_panels = panels
                    .into_iter()
                    .map(|p| crate::ipc::WebPanelItem {
                        id: p.id,
                        title: p.title,
                        url: p.url,
                        sort_order: p.sort_order,
                    })
                    .collect();
                self.shell_dirty_web_panels = true;

                // Propagate synced settings into live runtime guards and engines
                {
                    let mut sec = self.security_state.write().unwrap_or_else(|e| e.into_inner());
                    sec.update_from_settings(&self.settings);
                }
                self.adblock_enabled_flag
                    .store(self.settings.adblock_enabled, Ordering::Relaxed);
                self.gpc_enabled_flag
                    .store(self.settings.gpc_enabled, Ordering::Relaxed);
                if prev_theme != self.settings.theme {
                    self.window.set_window_theme(self.settings.theme == "light");
                }
                if prev_doh
                    != (
                        self.settings.doh_mode.clone(),
                        self.settings.doh_provider.clone(),
                        self.settings.doh_custom_url.clone(),
                    )
                {
                    let _ = crate::security::apply_doh_to_local_state(
                        &self.data_dir.join("profile"),
                        &self.settings.doh_mode,
                        &self.settings.doh_provider,
                        &self.settings.doh_custom_url,
                    );
                }
                let new_rules_items = self.storage.list_custom_rules();
                let new_rules: Vec<String> = new_rules_items.iter().map(|r| r.rule.clone()).collect();
                let new_wl = self.storage.list_whitelist();
                let rules_changed = new_rules != prev_rules;
                let wl_changed = new_wl != prev_wl;
                {
                    let mut ab = self.adblock.write().unwrap_or_else(|e| e.into_inner());
                    ab.set_enabled(self.settings.adblock_enabled);
                    ab.set_cosmetic_enabled(self.settings.cosmetic_filtering);
                    if wl_changed {
                        ab.replace_whitelist(&new_wl);
                    }
                    if rules_changed {
                        ab.set_custom_rules_no_rebuild(new_rules_items);
                    }
                }
                if prev_gpc != self.settings.gpc_enabled
                    || prev_fp != self.settings.anti_fingerprint
                    || wl_changed
                {
                    self.sync_privacy_scripts();
                }
                if rules_changed {
                    self.spawn_adblock_rebuild();
                }
                if prev_adblock != self.settings.adblock_enabled
                    || prev_cosmetic != self.settings.cosmetic_filtering
                    || wl_changed
                {
                    self.sync_youtube_adblock_scripts();
                }
                self.sync_tab_security_settings();

                self.mark_shell_dirty();
                if !silent || self.bookmarks_cache.len() != prev_bm_count || summary.merged_passwords > 0 {
                    if summary.merged_passwords > 0 {
                        self.sync_password_autofill_all_tabs();
                    }
                    for page in ["settings", "bookmarks", "passwords", "adblock"] {
                        self.refresh_open_internal_pages(page);
                    }
                }
                if !silent {
                    let msg = if self.is_en() {
                        format!(
                            "Synced (+{} bookmarks, +{} workspaces, {} password records)",
                            summary.merged_bookmarks,
                            summary.merged_workspaces,
                            summary.merged_passwords
                        )
                    } else {
                        format!(
                            "Đồng bộ hoàn tất (+{} dấu trang, +{} workspace, {} mật khẩu)",
                            summary.merged_bookmarks,
                            summary.merged_workspaces,
                            summary.merged_passwords
                        )
                    };
                    self.send_toast(&msg, "success");
                }
            }
            Err(err) => {
                if !silent {
                    self.send_toast(&err, "error");
                }
            }
        }
    }

    pub(super) fn push_autofill_credentials_to_tab(&self, tab_id: u64) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.is_private || tab.url.starts_with("ferox://") {
            return;
        }
        let Some(wv) = &tab.webview else {
            return;
        };
        let origin = url_origin(&get_source_url(wv));
        if origin.is_empty() {
            return;
        }
        let enabled = self.settings.autofill_enabled;
        let items: Vec<serde_json::Value> = if enabled && self.vault.is_unlocked() {
            self.storage
                .list_saved_passwords_matching_origin(&origin)
                .into_iter()
                .map(|(p, exact)| {
                    serde_json::json!({
                        "id": p.id,
                        "origin": p.origin,
                        "host": extract_host(&p.origin),
                        "username": p.username,
                        "exact": exact,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let payload = serde_json::json!({
            "__feroxHostPwCreds": true,
            "ferox_host_token": tab.host_msg_token.as_ref(),
            "enabled": enabled,
            "origin": origin,
            "lang": self.settings.language,
            "theme": self.settings.theme,
            "items": items,
        });
        if let Ok(json) = serde_json::to_string(&payload) {
            post_json(wv, &json);
        }
    }

    pub(super) fn sync_password_autofill_all_tabs(&self) {
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| !t.is_private && !t.url.starts_with("ferox://") && t.webview.is_some())
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.push_autofill_credentials_to_tab(id);
        }
    }
}
