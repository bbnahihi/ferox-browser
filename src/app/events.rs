use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use base64::Engine;
use chrono::Utc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_STATE_DENY,
};

use crate::events::{AppEvent, GlanceAction, MiniplayerAction, PageContextAction, PanelAction};
use crate::ipc::{DownloadItem, HostEvent, UiCommand, UpdateStatusInfo};
use crate::media_bridge::{
    build_force_fallback_enter_miniplayer_script, build_hover_pip_toggle_script,
    build_set_pinned_script,
};
use crate::os_integration::spawn_new_window;
use crate::security::{
    assess_download_risk, build_fill_password_script, can_autofill_origin, check_homograph_host,
};
use crate::shortcuts::{match_shortcut, BrowserShortcut};
use crate::storage::ExtensionMeta;
use crate::urls::{
    build_blocked_url, build_blocked_url_with_fallback, build_error_url,
    build_search_url_with_custom, can_show_pending_url, extract_error_target_url,
    internal_page_name, is_web_content_url, same_url, to_display_url, to_real_url,
};
use crate::util::{extract_host, is_http_url};
use crate::webview::{
    allow_tab_internal_nav, apply_browser_identity,
    build_browser_identity_from_native_json, close_controller, configure_virtual_host,
    download_pause, ensure_webview_resumed, execute_media_script, execute_script, get_source_url,
    measure_browser_memory, move_focus_programmatic, navigate, refresh_extensions,
    remove_document_created_script, set_controller_bounds, set_controller_parent,
    set_controller_visible, set_memory_target_low, set_zoom_factor,
    show_system_print_ui, url_origin, web_error_status_code,
};
use crate::window::{
    destroy_auth_popup_hwnd, set_process_eco_qos, TIMER_AUTO_UPDATE, TIMER_MEDIA_POLL,
    TIMER_MEMORY_POLL, TIMER_SESSION_SAVE, TIMER_SIDEBAR_ANIM, TIMER_SIDEBAR_HOVER,
    TIMER_TAB_SLEEP, TIMER_TOP_CHROME_ANIM, TIMER_TOP_CHROME_HOVER,
};

use super::popups::PopupKind;
use super::BrowserApp;

impl BrowserApp {
    pub fn drain_background_results(&mut self) {
        while let Ok(ev) = self.bg_rx.try_recv() {
            self.handle_event(ev.into());
        }
    }

    pub fn handle_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::WindowMinimized(minimized) => self.on_window_minimized(minimized),
            AppEvent::WindowMoved => self.on_window_moved(),
            AppEvent::WindowGeometryChanged => self.save_window_geometry(),
            AppEvent::BrowserMouseNav { forward } => {
                if !self.is_locked {
                    if forward {
                        self.go_forward();
                    } else {
                        self.go_back();
                    }
                }
            }
            AppEvent::SidebarHoverEnter => self.open_floating_sidebar(),
            AppEvent::TopChromeHoverEnter => self.open_floating_top_chrome(),
            AppEvent::ClearPasswordClipboard(seq) => {
                if self
                    .clipboard_clear_secret
                    .as_ref()
                    .is_some_and(|(s, _)| *s == seq)
                {
                    self.clear_saved_password_clipboard();
                }
            }
            AppEvent::WindowClosing => self.on_window_closing(),
            AppEvent::TimerTick(id) => self.on_timer_tick(id),
            AppEvent::PopupLostFocus => self.clear_popup_state(),
            AppEvent::Shortcut {
                vk,
                ctrl,
                shift,
                alt,
            } => self.handle_shortcut(vk, ctrl, shift, alt),
            AppEvent::WebMessage { source_tag, json } => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&json) {
                    self.handle_ui_command(source_tag, cmd);
                }
            }
            AppEvent::NativeBrowserIdentityDetected(json) => {
                if let Some(identity) =
                    build_browser_identity_from_native_json(&json, self.browser_version.as_deref())
                {
                    if identity != self.browser_identity {
                        self.browser_identity = identity;
                        for t in &self.tabs {
                            if let Some(wv) = &t.webview {
                                apply_browser_identity(wv, &self.browser_identity);
                            }
                        }
                        if let Some(wv) = &self.glance_wv {
                            apply_browser_identity(wv, &self.browser_identity);
                        }
                        if let Some(wv) = &self.side_panel_wv {
                            apply_browser_identity(wv, &self.browser_identity);
                        }
                    }
                }
            }
            AppEvent::AdBlocked => self.on_ad_blocked(),
            AppEvent::ReaderModeState { tab_id, active } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.reader_mode_active = active;
                }
                self.mark_shell_dirty();
            }
            AppEvent::PasswordCaptureCandidate {
                tab_id,
                origin,
                username,
                password,
            } => {
                if self.is_locked
                    || !self.vault.is_unlocked()
                    || !self.settings.password_autosave_enabled
                    || origin.is_empty()
                    || password.is_empty()
                {
                    return;
                }
                let is_private_tab = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .is_none_or(|t| t.is_private);
                if is_private_tab {
                    return;
                }
                let existing = self.storage.list_saved_passwords_for_origin(&origin);
                let matched = existing.iter().find(|p| p.username == username);
                if let Some(prev) = matched {
                    if self
                        .vault
                        .decrypt_password(&prev.origin, &prev.username, &prev.password_enc)
                        .as_deref()
                        == Ok(password.as_str())
                    {
                        return;
                    }
                }
                let is_update = matched.is_some();
                let host = extract_host(&origin);
                self.pending_password_save = Some(super::PendingPasswordSave {
                    tab_id,
                    origin,
                    host,
                    username,
                    password,
                    is_update,
                });
                self.mark_shell_dirty();
                if tab_id == self.active_tab_id {
                    self.open_passwords_popup();
                }
            }
            AppEvent::PasswordAutofillQuery { tab_id, origin } => {
                let matches_tab = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .is_some_and(|t| !t.is_private && url_origin(&t.url) == origin);
                if matches_tab {
                    self.push_autofill_credentials_to_tab(tab_id);
                }
            }
            AppEvent::PasswordAutofillRequest {
                tab_id,
                origin,
                id,
                auto,
            } => {
                if !self.settings.autofill_enabled || !self.vault.is_unlocked() {
                    return;
                }
                let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
                    return;
                };
                let tab_origin = url_origin(&tab.url);
                if tab.is_private || tab_origin.is_empty() || tab_origin != origin {
                    return;
                }
                let Some(item) = self.storage.get_saved_password_by_id(id) else {
                    return;
                };
                let allowed = if auto {
                    let secure_origin = tab_origin.starts_with("https://")
                        || tab_origin.starts_with("http://localhost")
                        || tab_origin.starts_with("http://127.0.0.1");
                    secure_origin && tab_origin == item.origin
                } else {
                    tab_origin == item.origin
                };
                if !allowed {
                    // The page can influence its own dropdown, so another origin's password is
                    // released only by a choice in browser-owned UI (FillSavedPassword).
                    if !auto
                        && !self.is_locked
                        && tab_id == self.active_tab_id
                        && self.popup_kind.is_none()
                        && can_autofill_origin(&tab_origin, &item.origin)
                    {
                        self.open_passwords_popup();
                    }
                    return;
                }
                if let Ok(pw) =
                    self.vault
                        .decrypt_password(&item.origin, &item.username, &item.password_enc)
                {
                    if let Some(wv) = &tab.webview {
                        let script = build_fill_password_script(
                            &tab.internal_sym_key,
                            &tab_origin,
                            &item.username,
                            &pw,
                            auto,
                        );
                        execute_script(wv, &script);
                    }
                }
            }
            AppEvent::TabNavStarting { tab_id, url } => self.on_tab_nav_starting(tab_id, &url),
            AppEvent::TabNavCompleted {
                tab_id,
                url,
                title,
                can_back,
                can_fwd,
                is_success,
                error_status,
                http_status,
                network_error,
            } => self.on_tab_nav_completed(
                tab_id,
                &url,
                &title,
                can_back,
                can_fwd,
                is_success,
                error_status,
                http_status,
                network_error,
            ),
            AppEvent::TabProcessFailed {
                tab_id,
                kind,
                code,
                url,
            } => {
                if kind == "browser_exited" {
                    self.recover_from_engine_exit();
                } else if kind == "render_unresponsive" {
                    self.ask_about_unresponsive_tab(tab_id, &url);
                } else {
                    self.dismiss_pending_dialogs_for_tab(tab_id);
                    self.show_tab_crash_page(tab_id, &code, &url);
                }
            }
            AppEvent::EngineProcessExited => self.recover_from_engine_exit(),
            AppEvent::InternalSchemeRedirect { tab_id, target_url } => {
                let real = to_real_url(&target_url);
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if target_url.starts_with("ferox://error") {
                        t.error_original_url = extract_error_target_url(&target_url);
                    } else {
                        t.error_original_url = None;
                    }
                    t.url = target_url;
                    t.is_loading = false;
                    if let Some(wv) = &t.webview {
                        allow_tab_internal_nav(&self.security_state, tab_id, &real);
                        navigate(wv, &real);
                    }
                }
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            AppEvent::ContextMenuSearch { query, from_tab_id } => {
                let search_url = build_search_url_with_custom(
                    &self.settings.search_engine,
                    &self.settings.custom_search_url,
                    &query,
                );
                let priv_mode = self
                    .tabs
                    .iter()
                    .find(|t| t.id == from_tab_id)
                    .is_some_and(|t| t.is_private);
                self.create_tab(&search_url, priv_mode, true, false);
            }
            AppEvent::PageContextCommand {
                action,
                url,
                tab_id,
            } => {
                let from_priv = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .is_some_and(|t| t.is_private);
                match action {
                    PageContextAction::OpenLinkBgTab => {
                        self.create_tab(&url, from_priv, false, false);
                    }
                    PageContextAction::OpenLinkPrivateTab => {
                        self.create_tab(&url, true, true, false);
                    }
                    PageContextAction::OpenLinkSidePanel => {
                        if from_priv {
                            self.create_tab(&url, true, true, false);
                        } else {
                            self.open_side_panel_url(&url, None);
                        }
                    }
                    PageContextAction::OpenImageNewTab => {
                        self.create_tab(&url, from_priv, true, false);
                    }
                    PageContextAction::CopyCleanLink => {
                        self.copy_clean_url_str(&url);
                    }
                    PageContextAction::GoToUrlNewTab => {
                        let resolved = self.resolve_omnibox_input(&url);
                        self.create_tab(&resolved, from_priv, true, false);
                    }
                    PageContextAction::BookmarkPage => {
                        if let Some((title, tab_url)) = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| (t.title.clone(), t.url.clone()))
                        {
                            if tab_url.starts_with("http://") || tab_url.starts_with("https://") {
                                let already = self.bookmarks_cache.iter().any(|b| b.url == tab_url);
                                let _ = self.storage.toggle_bookmark(&title, &tab_url);
                                self.refresh_bookmarks_cache();
                                self.mark_shell_dirty();
                                self.refresh_open_internal_pages("bookmarks");
                                self.send_toast(
                                    if already {
                                        self.tr("Đã xóa dấu trang", "Removed bookmark")
                                    } else {
                                        self.tr("Đã lưu dấu trang", "Saved bookmark")
                                    },
                                    "success",
                                );
                            }
                        }
                    }
                    PageContextAction::CopyPageCleanUrl => {
                        self.copy_clean_url(Some(tab_id));
                    }
                    PageContextAction::CopyPageMarkdown => {
                        self.copy_markdown_link(Some(tab_id));
                    }
                    PageContextAction::ToggleReaderMode => {
                        self.toggle_reader_mode_for_tab(Some(tab_id));
                    }
                    PageContextAction::CaptureScreenshot => {
                        self.capture_screenshot_for_tab(false, Some(tab_id));
                    }
                    PageContextAction::DuplicateTab => {
                        if let Some((u, p, ws, gn, gc)) = self
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| {
                                (
                                    t.url.clone(),
                                    t.is_private,
                                    t.workspace_id.clone(),
                                    t.group_name.clone(),
                                    t.group_color.clone(),
                                )
                            })
                        {
                            let new_id = self.create_tab_in_workspace(&u, p, true, false, &ws);
                            if !gn.is_empty() {
                                if let Some(nt) = self.tabs.iter_mut().find(|t| t.id == new_id) {
                                    nt.group_name = gn;
                                    nt.group_color = gc;
                                }
                                self.mark_shell_dirty();
                            }
                        }
                    }
                }
            }
            AppEvent::TriggerSystemPrint { tab_id } => {
                if let Some(wv) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|t| t.webview.as_ref())
                {
                    show_system_print_ui(wv);
                }
            }
            AppEvent::PermissionPromptRequested {
                tab_id,
                origin,
                kind,
                args,
                deferral,
            } => {
                if self.is_locked {
                    unsafe {
                        let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                        let _ = deferral.Complete();
                    }
                    return;
                }
                let is_private = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .is_some_and(|t| t.is_private);
                let id = self.next_prompt_id;
                self.next_prompt_id += 1;
                let host = extract_host(&origin);
                self.pending_permission_prompts.push_back(super::PendingPermissionPrompt {
                    id,
                    tab_id,
                    origin,
                    host,
                    kind,
                    is_private,
                    args,
                    deferral,
                });
                if !matches!(
                    self.popup_kind,
                    Some(PopupKind::ScriptDialog) | Some(PopupKind::PermissionPrompt)
                ) {
                    self.show_next_pending_dialog();
                }
            }
            AppEvent::ScriptDialogRequested {
                tab_id,
                uri,
                kind,
                message,
                default_text,
                args,
                deferral,
            } => {
                if self.is_locked {
                    unsafe {
                        if kind == "alert" {
                            let _ = args.Accept();
                        }
                        let _ = deferral.Complete();
                    }
                    return;
                }
                let id = self.next_prompt_id;
                self.next_prompt_id += 1;
                let origin = url_origin(&uri);
                let host = extract_host(&uri);
                self.pending_script_dialogs.push_back(super::PendingScriptDialog {
                    id,
                    tab_id,
                    origin,
                    host,
                    kind,
                    message,
                    default_text,
                    reply: Some((args, deferral)),
                });
                self.present_script_dialog();
            }
            AppEvent::TabSourceChanged { tab_id, url } => {
                let display = to_display_url(&url);
                let spoof =
                    check_homograph_host(&display).map(|s| (s.unicode_host, s.punycode_host));
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.spoof_warning = spoof;
                    tab.user_nav_url = None;
                    tab.web_content_seen |= is_web_content_url(&url);
                    if display.starts_with("ferox://error") {
                        if tab.error_original_url.is_none() {
                            tab.error_original_url = extract_error_target_url(&display);
                        }
                    } else {
                        tab.error_original_url = None;
                    }
                    tab.url = display;
                }
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            AppEvent::TabTitleChanged { tab_id, title } => self.on_tab_title_changed(tab_id, title),
            AppEvent::TabHistoryChanged {
                tab_id,
                can_back,
                can_fwd,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.can_go_back = can_back;
                    tab.can_go_forward = can_fwd;
                }
                self.mark_shell_dirty();
            }
            AppEvent::TabFaviconChanged {
                tab_id,
                favicon_url,
            } => self.on_tab_favicon_changed(tab_id, favicon_url),
            AppEvent::TabAudioChanged {
                tab_id,
                is_muted,
                is_playing,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let Some(m) = is_muted {
                        tab.is_muted = m;
                    }
                    if let Some(p) = is_playing {
                        tab.is_playing_audio = p;
                        if let Some(snap) = tab.media_snapshot.as_mut() {
                            snap.is_playing = p;
                        }
                    }
                }
                self.query_tab_media(tab_id);
                self.sync_media_poll_timer();
                self.mark_shell_dirty();
            }
            AppEvent::TabZoomChanged { tab_id, zoom } => {
                let rounded = (zoom.clamp(0.25, 3.0) * 100.0).round() / 100.0;
                let mut persist_host = None;
                let mut changed = false;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if (tab.zoom_factor - rounded).abs() >= 0.005 {
                        tab.zoom_factor = rounded;
                        changed = true;
                        if !tab.is_private && is_http_url(&tab.url) {
                            let h = extract_host(&tab.url);
                            if !h.is_empty() {
                                persist_host = Some(h);
                            }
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
                if changed {
                    self.mark_shell_dirty();
                }
            }
            AppEvent::OpenUrlInNewTab { url, from_tab_id } => {
                let priv_mode = self
                    .tabs
                    .iter()
                    .find(|t| t.id == from_tab_id)
                    .is_some_and(|t| t.is_private);
                self.create_tab(&url, priv_mode, true, false);
            }
            AppEvent::HtmlFullscreenChanged(fs) => {
                if self.sidebar_overlay.is_floating_or_animating() {
                    self.hide_floating_sidebar_immediately();
                }
                if self.top_chrome_overlay.is_floating_or_animating() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.html_fullscreen = fs;
                self.window.set_fullscreen(fs);
                self.update_layout();
                self.sync_esc_intercept();
            }
            AppEvent::DownloadSavePromptRequested {
                is_private,
                url,
                default_name,
                initial_dir,
                operation,
                args,
                deferral,
            } => {
                if self.is_locked {
                    unsafe {
                        let _ = args.SetCancel(true);
                        let _ = deferral.Complete();
                    }
                    return;
                }
                let title = self.tr("Lưu tệp tải xuống tại...", "Save download as...");
                if let Some(chosen) = crate::window::pick_download_save_path(
                    Some(self.window.hwnd_main),
                    title,
                    &default_name,
                    &initial_dir,
                ) {
                    let chosen_str = chosen.to_string_lossy().to_string();
                    let final_save_path = unsafe {
                        let w = windows_core::HSTRING::from(chosen_str.as_str());
                        if args
                            .SetResultFilePath(windows_core::PCWSTR(w.as_ptr()))
                            .is_ok()
                        {
                            chosen_str
                        } else {
                            self.send_toast(
                                self.tr(
                                    "Không thể lưu tệp vào đường dẫn đã chọn, đang dùng thư mục mặc định",
                                    "Cannot save to chosen path, using default Downloads folder",
                                ),
                                "error",
                            );
                            let mut pw = windows_core::PWSTR::null();
                            if args.ResultFilePath(&mut pw).is_ok() {
                                webview2_com::take_pwstr(pw)
                            } else {
                                chosen_str
                            }
                        }
                    };
                    unsafe {
                        if self.settings.download_guard_enabled
                            && assess_download_risk(&url, &final_save_path).level != "safe"
                        {
                            let _ = operation.Pause();
                        }
                    }
                    let (dl_id, total_bytes) =
                        crate::webview::attach_download_operation_handlers(&operation, self.tx.clone());
                    unsafe {
                        let _ = deferral.Complete();
                    }
                    self.on_download_started(
                        dl_id,
                        url,
                        final_save_path,
                        total_bytes,
                        is_private,
                        operation,
                    );
                } else {
                    unsafe {
                        let _ = args.SetCancel(true);
                        let _ = deferral.Complete();
                    }
                }
            }
            AppEvent::DownloadStarted {
                id,
                url,
                save_path,
                total_bytes,
                is_private,
                operation,
            } => self.on_download_started(id, url, save_path, total_bytes, is_private, operation),
            AppEvent::DownloadProgress {
                id,
                received_bytes,
                total_bytes,
                state,
                can_resume,
            } => self.on_download_progress(id, received_bytes, total_bytes, state, can_resume),
            AppEvent::FilterListsDownloaded(results) => self.on_filter_lists_downloaded(results),
            AppEvent::AdblockEngineCompiled {
                generation,
                compiled,
            } => {
                if generation == self.adblock_rebuild_gen {
                    self.adblock
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .install_compiled_engine(*compiled);
                    self.mark_shell_dirty();
                    self.refresh_popup_if_open();
                    self.refresh_open_internal_pages("adblock");
                }
            }
            AppEvent::UpdateCheckCompleted(res) => self.on_update_check_completed(res),
            AppEvent::UpdateDownloadCompleted(res) => self.on_update_download_completed(res),
            AppEvent::WebstoreExtensionDownloaded(res) => match res {
                Ok(dir) => self.confirm_and_add_extension(&dir, true),
                Err(err) => self.send_toast(&err, "error"),
            },
            AppEvent::ExtensionUpdatesFound(updates) => self.on_extension_updates_found(updates),
            AppEvent::ExtensionAdded(res) => match res {
                Ok((id, name, path)) => {
                    let meta = ExtensionMeta {
                        id: id.clone(),
                        install_path: path,
                        pinned: true,
                    };
                    let _ = self.storage.upsert_extension_meta(&meta);
                    let install_path = meta.install_path.clone();
                    if let Some(old) = self.extensions_meta.insert(id, meta) {
                        // Reinstalling keeps the ID, so the earlier copy is now unused.
                        if old.install_path != install_path {
                            self.delete_managed_extension_dir(&old.install_path);
                        }
                    }
                    let msg = if self.is_en() {
                        format!("Installed extension: {}", name)
                    } else {
                        format!("Đã cài đặt extension: {}", name)
                    };
                    self.send_toast(&msg, "success");
                    if let Some(p7) = &self.profile7 {
                        refresh_extensions(p7, self.tx.clone());
                    }
                }
                Err(err) => self.send_toast(&err, "error"),
            },
            AppEvent::ExtensionsRefreshed(items) => {
                self.extensions_runtime = items;
                self.refresh_extensions_cache();
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("extensions");
            }
            AppEvent::ExtensionRemoved(id) => {
                let removed_meta = self.extensions_meta.remove(&id);
                let _ = self.storage.delete_extension_meta(&id);
                if let Some(meta) = removed_meta {
                    self.delete_managed_extension_dir(&meta.install_path);
                }
                if let Some(p7) = &self.profile7 {
                    refresh_extensions(p7, self.tx.clone());
                }
                self.send_toast(self.tr("Đã gỡ extension", "Removed extension"), "info");
            }
            AppEvent::RequestRefreshExtensions => {
                if let Some(p7) = &self.profile7 {
                    refresh_extensions(p7, self.tx.clone());
                }
            }
            AppEvent::FindResult {
                query,
                found,
                active_match,
                total_matches,
            } => {
                self.send_chrome_event(&HostEvent::FindResult {
                    query,
                    found,
                    active_match,
                    total_matches,
                });
            }
            AppEvent::ExternalOpenUrls(urls) => {
                if self.is_locked {
                    if urls.is_empty() {
                        if self.pending_external_urls.len() < 20 {
                            self.pending_external_urls.push(self.settings.home_url.clone());
                        }
                    } else {
                        for url in urls {
                            if self.pending_external_urls.len() < 20 {
                                self.pending_external_urls.push(url);
                            }
                        }
                    }
                    return;
                }
                if urls.is_empty() {
                    let home = self.settings.home_url.clone();
                    self.create_tab(&home, self.start_private, true, false);
                } else {
                    for url in urls {
                        self.create_tab(&url, self.start_private, true, false);
                    }
                }
            }
            AppEvent::TabGotFocus(tab_id) => {
                if let Some((l, r)) = self.active_split_pair() {
                    if (tab_id == l || tab_id == r) && self.active_tab_id != tab_id {
                        self.active_tab_id = tab_id;
                        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            t.last_active = Instant::now();
                        }
                        let (_, _, _, content_w, content_h) = self.compute_layout_metrics();
                        self.layout_content_panes(content_w, content_h);
                        self.mark_shell_dirty();
                    }
                }
            }
            AppEvent::SplitRatioChanged(ratio) => {
                self.split_ratio = ratio.clamp(0.2, 0.8);
                if self.active_split_pair().is_some() {
                    self.update_layout();
                }
            }
            AppEvent::SiteCookiesCleared { host, count } => {
                let msg = if self.is_en() {
                    format!("Cleared {} cookie(s) for {}", count, host)
                } else {
                    format!("Đã xóa {} cookie của {}", count, host)
                };
                self.send_toast(&msg, "success");
            }
            AppEvent::BrowsingDataCleared(ok) => {
                if ok {
                    self.send_toast(
                        self.tr(
                            "Đã xóa dữ liệu duyệt web đã chọn",
                            "Cleared selected browsing data",
                        ),
                        "success",
                    );
                } else {
                    self.send_toast(
                        self.tr(
                            "Không thể xóa một số dữ liệu WebView2",
                            "Could not clear some WebView2 data",
                        ),
                        "error",
                    );
                }
            }
            AppEvent::TabScriptRegistered { tab_id, script_id } => {
                let enable = self.should_enable_youtube_adblock();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if enable {
                        if let Some(prev_id) = t.yt_adblock_script_id.replace(script_id) {
                            if let Some(wv) = t
                                .webview
                                .as_ref()
                                .filter(|_| t.yt_adblock_script_id.as_deref() != Some(prev_id.as_str()))
                            {
                                remove_document_created_script(wv, &prev_id);
                            }
                        }
                    } else if let Some(wv) = &t.webview {
                        remove_document_created_script(wv, &script_id);
                    }
                }
            }
            AppEvent::TabPrivacyScriptRegistered { tab_id, script_id } => {
                let enable = self.should_enable_privacy_script();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if enable {
                        if let Some(prev_id) = t.privacy_script_id.replace(script_id) {
                            if let Some(wv) = t
                                .webview
                                .as_ref()
                                .filter(|_| t.privacy_script_id.as_deref() != Some(prev_id.as_str()))
                            {
                                remove_document_created_script(wv, &prev_id);
                            }
                        }
                    } else if let Some(wv) = &t.webview {
                        remove_document_created_script(wv, &script_id);
                    }
                }
            }
            AppEvent::TabMediaSnapshot { tab_id, snapshot } => {
                self.on_tab_media_snapshot(tab_id, snapshot);
            }
            AppEvent::MiniplayerCommand(act) => match act {
                MiniplayerAction::ReturnToTab => self.exit_miniplayer(false, true),
                MiniplayerAction::Close => {
                    self.exit_miniplayer(self.settings.miniplayer_pause_on_close, false);
                }
            },
            AppEvent::MiniplayerBridge { tab_id, nonce, act } => {
                self.on_miniplayer_bridge(tab_id, nonce, &act);
            }
            AppEvent::OpenTabMiniplayer { tab_id } => {
                if self.is_locked {
                    return;
                }
                self.miniplayer_auto_opened = false;
                self.enter_miniplayer(tab_id);
            }
            AppEvent::MiniplayerPopupCreated {
                tab_id,
                nonce,
                controller,
            } => {
                if self.miniplayer_tab_id != Some(tab_id)
                    || nonce == 0
                    || nonce != self.miniplayer_nonce
                    || self.miniplayer_reparented
                {
                    close_controller(controller);
                    return;
                }
                if let Some(prev) = self.miniplayer_popup_ctrl.take() {
                    close_controller(prev);
                }
                let (cw, ch) = self.window.miniplayer_content_size();
                set_controller_bounds(&controller, cw, ch);
                set_controller_visible(&controller, true);
                self.miniplayer_popup_ctrl = Some(controller);
            }
            AppEvent::AuthPopupCreated {
                popup_id,
                hwnd,
                controller,
            } => {
                let alive = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)).as_bool()
                };
                if !alive || self.closing_started {
                    close_controller(controller);
                    return;
                }
                if let Some((_, old_ctrl)) = self.auth_popups.insert(popup_id, (hwnd, controller)) {
                    close_controller(old_ctrl);
                }
            }
            AppEvent::AuthPopupResized {
                popup_id,
                width,
                height,
            } => {
                if let Some((_, ctrl)) = self.auth_popups.get(&popup_id) {
                    set_controller_bounds(ctrl, width, height);
                }
            }
            AppEvent::AuthPopupClosed { popup_id } => {
                if let Some((_, ctrl)) = self.auth_popups.remove(&popup_id) {
                    close_controller(ctrl);
                }
            }
            AppEvent::OpenGlance { url } => {
                if self.is_locked {
                    return;
                }
                self.open_glance(&url);
            }
            AppEvent::GlanceCommand(act) => match act {
                GlanceAction::PromoteToTab => self.promote_glance_to_tab(),
                GlanceAction::CopyCleanUrl => {
                    let u = self.glance_url.clone();
                    self.copy_clean_url_str(&u);
                }
                GlanceAction::Close => self.close_glance(),
            },
            AppEvent::GlanceNavUpdated { url, title } => {
                if !url.is_empty() {
                    self.glance_url = url;
                }
                if !title.is_empty() {
                    self.glance_title = title;
                }
                if self.glance_open {
                    self.window.update_glance_header(
                        &self.glance_title,
                        &self.glance_url,
                        self.settings.theme == "light",
                        self.is_en(),
                    );
                }
            }
            AppEvent::PanelCommand(act) => self.on_panel_command(act),
            AppEvent::SidePanelNavUpdated { url, title } => {
                if !url.is_empty() && url != "about:blank" {
                    self.side_panel_url = url;
                }
                if !title.is_empty() {
                    self.side_panel_title = title;
                }
                if self.side_panel_open {
                    self.window.update_panel_chrome(
                        &self.side_panel_title,
                        &self.side_panel_url,
                        self.settings.theme == "light",
                        self.is_en(),
                    );
                }
            }
            AppEvent::ScreenshotCaptured {
                base64_png,
                error,
            } => self.on_screenshot_captured(base64_png, error),
            AppEvent::PrewarmReady(res) => {
                self.prewarm_in_flight = false;
                if self.prewarm_newtab.is_none() {
                    if let Ok((ctrl, wv)) = res {
                        configure_virtual_host(&wv, &self.ui_dir);
                        set_memory_target_low(&wv, true);
                        set_controller_visible(&ctrl, false);
                        navigate(&wv, &to_real_url("ferox://newtab"));
                        self.prewarm_newtab = Some((ctrl, wv));
                    }
                } else if let Ok((ctrl, _wv)) = res {
                    close_controller(ctrl);
                }
            }
            AppEvent::TabControllerReady {
                tab_id,
                gen,
                result,
            } => {
                self.finish_tab_controller_ready(tab_id, gen, result);
            }
            AppEvent::HttpsUpgradeRedirect { tab_id, https_url } => {
                let original = self
                    .security_state
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .pending_https_upgrades
                    .get(&tab_id)
                    .cloned();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    // Keep a typed http:// address marked as typed after its upgrade.
                    t.user_nav_url = t
                        .user_nav_url
                        .take()
                        .filter(|u| original.is_some_and(|o| same_url(u, &o)))
                        .map(|_| https_url.clone());
                    t.is_loading = true;
                    if let Some(wv) = &t.webview {
                        navigate(wv, &https_url);
                    }
                }
                self.mark_shell_dirty();
            }
            AppEvent::SecurityWarningTriggered {
                tab_id,
                kind,
                url,
                reason,
                issuer,
            } => {
                let blocked = build_blocked_url(&kind, &url, &reason, &issuer);
                self.redirect_tab_to_blocked(tab_id, blocked, None);
            }
            AppEvent::CertErrorDetected {
                tab_id,
                url,
                error_status,
                issuer,
            } => {
                let orig_http = {
                    let mut sec = self
                        .security_state
                        .write()
                        .unwrap_or_else(|e| e.into_inner());
                    let host = extract_host(&url);
                    let matches = sec
                        .pending_https_upgrades
                        .get(&tab_id)
                        .is_some_and(|orig| extract_host(orig) == host);
                    if matches {
                        sec.pending_https_upgrades.remove(&tab_id)
                    } else {
                        sec.pending_https_upgrades.remove(&tab_id);
                        None
                    }
                };
                let blocked = build_blocked_url_with_fallback(
                    "cert",
                    &url,
                    &error_status,
                    &issuer,
                    orig_http.as_deref().unwrap_or(""),
                );
                let cert_msg = if issuer.is_empty() {
                    error_status
                } else {
                    format!("{} ({})", error_status, issuer)
                };
                self.redirect_tab_to_blocked(tab_id, blocked, Some(cert_msg));
            }
            AppEvent::PopupBlocked {
                tab_id,
                source_host,
                url,
            } => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if !url.is_empty() && !t.blocked_popups.contains(&url) {
                        if t.blocked_popups.len() >= 12 {
                            t.blocked_popups.remove(0);
                        }
                        t.blocked_popups.push(url);
                    }
                }
                let should_toast = self
                    .last_popup_toast_at
                    .is_none_or(|t| t.elapsed().as_secs() >= 4);
                if should_toast {
                    self.last_popup_toast_at = Some(Instant::now());
                    let msg = if self.is_en() {
                        format!("Blocked pop-up from {}", source_host)
                    } else {
                        format!("Đã chặn cửa sổ bật lên từ {}", source_host)
                    };
                    self.send_toast(&msg, "info");
                }
                self.mark_shell_dirty();
            }
        }
    }

    fn open_passwords_popup(&mut self) {
        let (cw, _) = self.window.client_size();
        let w_css = (cw as f64) / self.window.dpi_scale();
        let top_y = self.window.top_inset_css() + self.full_chrome_height_css() + 6.0;
        self.open_ui_popup("passwords", (w_css - 370.0).max(12.0), top_y, 330.0, 260.0);
    }

    fn redirect_tab_to_blocked(&mut self, tab_id: u64, blocked: String, cert_err: Option<String>) {
        let real = to_real_url(&blocked);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.cert_error = cert_err;
            t.error_original_url = None;
            t.url = blocked;
            t.is_loading = false;
            if let Some(wv) = &t.webview {
                allow_tab_internal_nav(&self.security_state, tab_id, &real);
                navigate(wv, &real);
            }
        }
        self.mark_shell_dirty();
    }

    /// Script dialogs outrank an open permission prompt.
    fn present_script_dialog(&mut self) {
        if self.popup_kind != Some(PopupKind::ScriptDialog) {
            if self.popup_kind == Some(PopupKind::PermissionPrompt) {
                self.popup_kind = None;
            }
            self.show_next_pending_dialog();
        }
    }

    /// WebView2 repeats this event while the page stays hung, so "Wait" is asked again later and
    /// background tabs are left alone until the user looks at them.
    fn ask_about_unresponsive_tab(&mut self, tab_id: u64, url: &str) {
        if self.is_locked
            || tab_id != self.active_tab_id
            || self.pending_script_dialogs.iter().any(|d| d.tab_id == tab_id)
        {
            return;
        }
        let id = self.next_prompt_id;
        self.next_prompt_id += 1;
        self.pending_script_dialogs.push_back(super::PendingScriptDialog {
            id,
            tab_id,
            origin: url_origin(url),
            host: extract_host(url),
            kind: "unresponsive".to_string(),
            message: String::new(),
            default_text: String::new(),
            reply: None,
        });
        self.present_script_dialog();
    }

    pub(super) fn show_tab_crash_page(&mut self, tab_id: u64, code: &str, url: &str) {
        let target_url = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| {
                if let Some(orig) = &t.error_original_url {
                    orig.clone()
                } else {
                    let d = to_display_url(url);
                    if !d.is_empty() && !d.starts_with("ferox://") && d != "about:blank" {
                        d
                    } else if !t.url.starts_with("ferox://") && t.url != "about:blank" {
                        t.url.clone()
                    } else {
                        String::new()
                    }
                }
            })
            .unwrap_or_default();
        let err_url = build_error_url("crash", code, &target_url, "");
        let orig_opt = (!target_url.is_empty()).then_some(target_url);
        self.redirect_tab_to_error(tab_id, err_url, orig_opt);
    }

    /// Every webview, Ferox's own toolbar included, dies with the engine process, so the only way
    /// back is a new Ferox process.
    fn recover_from_engine_exit(&mut self) {
        if self.engine_exited || self.closing_started {
            return;
        }
        self.engine_exited = true;
        // An engine that dies right after launch would otherwise restart forever.
        let relaunch = self.started_at.elapsed().as_secs() >= 20
            || self.window.confirm(
                "Ferox Browser",
                self.tr(
                    "Nhân trình duyệt (WebView2) đã dừng đột ngột. Khởi động lại Ferox?",
                    "The browser engine (WebView2) stopped unexpectedly. Restart Ferox?",
                ),
            );
        if relaunch {
            if self.is_locked {
                std::env::set_var(super::START_LOCKED_ENV, "1");
            }
            if self.is_secondary_window {
                let urls: Vec<String> = self
                    .tabs
                    .iter()
                    .filter(|t| !t.is_private)
                    .map(|t| t.url.clone())
                    .collect();
                let private = urls.is_empty();
                let _ = crate::os_integration::spawn_new_window_opts(&urls, self.dev_mode, private);
            } else {
                self.storage.set_crash_restore();
                self.restart_requested.store(true, Ordering::Release);
            }
        }
        self.window.close();
    }

    fn redirect_tab_to_error(
        &mut self,
        tab_id: u64,
        error_url: String,
        original_url: Option<String>,
    ) {
        let real = to_real_url(&error_url);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.error_original_url = original_url;
            t.pending_nav_url = None;
            t.url = error_url;
            t.is_loading = false;
            if let Some(wv) = &t.webview {
                allow_tab_internal_nav(&self.security_state, tab_id, &real);
                navigate(wv, &real);
            }
        }
        self.mark_shell_dirty();
    }

    fn on_window_minimized(&mut self, minimized: bool) {
        let has_active_media =
            self.miniplayer_tab_id.is_some() || self.tabs.iter().any(|t| t.is_playing_audio);
        let allow_sleep_trim = self.settings.tab_sleep_minutes > 0;
        set_process_eco_qos(minimized && !has_active_media && allow_sleep_trim);
        if minimized && self.glance_open {
            self.close_glance();
        }
        let visible_ids: Vec<u64> = if let Some((l, r)) = self.active_split_pair() {
            vec![l, r]
        } else {
            vec![self.active_tab_id]
        };
        for id in visible_ids {
            if self.miniplayer_tab_id == Some(id) {
                if minimized && !self.miniplayer_reparented {
                    if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                        t.move_to_miniplayer_bg(&self.window);
                        if let Some(ctrl) = &t.controller {
                            let (cw, ch) = self.window.miniplayer_content_size();
                            set_controller_bounds(ctrl, cw, ch);
                        }
                        t.set_visible_cached(true);
                        t.set_low_memory_cached(false);
                    }
                }
                continue;
            }
            if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                if minimized {
                    t.set_visible_cached(false);
                    if allow_sleep_trim && !t.is_playing_audio {
                        t.set_low_memory_cached(true);
                    }
                } else {
                    t.set_low_memory_cached(false);
                    t.set_visible_cached(true);
                    if let Some(wv) = &t.webview {
                        ensure_webview_resumed(wv);
                    }
                }
            }
        }
        if !minimized {
            self.update_layout();
        }
    }

    fn on_window_moved(&mut self) {
        self.close_popup();
        self.dismiss_overlays_and_reposition_glance();
    }

    fn on_window_closing(&mut self) {
        if self.closing_started {
            return;
        }
        self.closing_started = true;
        self.save_window_geometry();
        self.window.hide_main();
        self.dismiss_all_pending_dialogs();
        self.clear_saved_password_clipboard();
        if self.miniplayer_tab_id.is_some() {
            self.exit_miniplayer(true, false);
        }
        let open_popups: Vec<_> = self.auth_popups.drain().collect();
        for (_, (hwnd, ctrl)) in open_popups {
            close_controller(ctrl);
            destroy_auth_popup_hwnd(hwnd);
        }
        self.window.stop_media_poll_timer();
        self.window.destroy_miniplayer();
        if !self.is_secondary_window {
            let crash_restart =
                self.engine_exited && self.restart_requested.load(Ordering::Acquire);
            if self.settings.clear_on_exit && !crash_restart {
                let _ = self.storage.clear_history();
                let _ = self.storage.clear_downloads();
                let _ = self.storage.clear_favicons();
                let _ = self.storage.clear_session_tabs();
                if let Some(p7) = &self.profile7 {
                    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let done_cb = std::sync::Arc::clone(&done);
                    let handler = webview2_com::ClearBrowsingDataCompletedHandler::create(Box::new(
                        move |_| {
                            done_cb.store(true, Ordering::Release);
                            Ok(())
                        },
                    ));
                    let kinds = webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES
                        | webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE
                        | webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE
                        | webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE
                        | webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS
                        | webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS;
                    if unsafe { p7.ClearBrowsingData(kinds, &handler) }.is_ok() {
                        let deadline = Instant::now() + std::time::Duration::from_millis(1500);
                        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
                        while !done.load(Ordering::Acquire) && Instant::now() < deadline {
                            unsafe {
                                if windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                                    &mut msg,
                                    None,
                                    0,
                                    0,
                                    windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                                )
                                .as_bool()
                                {
                                    let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                                    windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
                                } else {
                                    std::thread::sleep(std::time::Duration::from_millis(10));
                                }
                            }
                        }
                    }
                }
            } else {
                self.save_session();
            }
            if self.settings.sync_auto_enabled
                && !self.settings.sync_folder_path.trim().is_empty()
                && self.has_sync_passphrase
            {
                self.run_sync_now(true);
            }
            let total = self
                .adblock
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .total_blocked_count();
            self.storage.set_total_blocked(total);
            if self.pending_update_installer.is_some() && !self.update_installer_launched {
                let relaunch = self.restart_requested.load(Ordering::Acquire);
                self.apply_pending_update(relaunch);
            }
        }
        self.window.destroy();
    }

    pub(super) fn save_window_geometry(&mut self) {
        if self.is_secondary_window || self.window.is_fullscreen() {
            return;
        }
        if let Some((x, y, w, h, maximized)) = self.window.get_window_placement_rect() {
            if self.settings.window_x != Some(x)
                || self.settings.window_y != Some(y)
                || self.settings.window_w != Some(w)
                || self.settings.window_h != Some(h)
                || self.settings.window_maximized != maximized
            {
                self.settings.window_x = Some(x);
                self.settings.window_y = Some(y);
                self.settings.window_w = Some(w);
                self.settings.window_h = Some(h);
                self.settings.window_maximized = maximized;
                let _ = self.storage.save_settings(&self.settings);
            }
        }
    }

    fn on_timer_tick(&mut self, id: usize) {
        if id == TIMER_SIDEBAR_ANIM {
            self.step_sidebar_animation();
        } else if id == TIMER_TOP_CHROME_ANIM {
            self.step_top_chrome_animation();
        } else if id == TIMER_TAB_SLEEP {
            self.sleep_idle_tabs();
        } else if id == TIMER_SESSION_SAVE {
            if self.session_dirty {
                self.save_session();
            }
        } else if id == TIMER_SIDEBAR_HOVER {
            self.poll_floating_sidebar_hover();
        } else if id == TIMER_TOP_CHROME_HOVER {
            self.poll_floating_top_chrome_hover();
        } else if id == TIMER_MEDIA_POLL {
            self.poll_media_states();
        } else if id == TIMER_MEMORY_POLL {
            let prev_mb = self.memory_snapshot.total_bytes / (1024 * 1024);
            let next = measure_browser_memory(&self.env);
            let next_mb = next.total_bytes / (1024 * 1024);
            self.memory_snapshot = next;
            self.enforce_memory_ceiling();
            if prev_mb != next_mb || self.popup_kind == Some(PopupKind::Memory) {
                self.mark_shell_dirty();
            }
        } else if id == TIMER_AUTO_UPDATE {
            if self.settings.auto_update_app {
                self.window.start_auto_update_timer(6 * 3600 * 1000);
                if self.pending_update_installer.is_none() {
                    self.start_update_check(true);
                }
                self.start_extension_update_check();
            } else {
                self.window.stop_auto_update_timer();
            }
        }
        if self.adblock_push_dirty {
            self.adblock_push_dirty = false;
            self.last_adblock_chrome_push = Instant::now();
            self.mark_shell_dirty();
        }
    }

    fn on_ad_blocked(&mut self) {
        self.adblock_event_pending.store(false, Ordering::Release);
        if self.last_adblock_counter_save.elapsed().as_secs() >= 5 {
            let total = self
                .adblock
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .total_blocked_count();
            self.storage.set_total_blocked(total);
            self.last_adblock_counter_save = Instant::now();
        }
        if self.last_adblock_chrome_push.elapsed().as_millis() >= 150 {
            self.last_adblock_chrome_push = Instant::now();
            self.adblock_push_dirty = false;
            self.mark_shell_dirty();
        } else {
            self.adblock_push_dirty = true;
        }
    }

    fn on_tab_nav_starting(&mut self, tab_id: u64, url: &str) {
        let display = to_display_url(url);
        if !display.starts_with("ferox://error") {
            self.dismiss_pending_dialogs_for_tab(tab_id);
        }
        if !display.starts_with("ferox://") {
            self.adblock
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .reset_tab_count(tab_id);
        }
        if self
            .pending_password_save
            .as_ref()
            .is_some_and(|p| p.tab_id == tab_id && !can_autofill_origin(&url_origin(&display), &p.origin))
        {
            self.pending_password_save = None;
        }
        let spoof = check_homograph_host(&display).map(|s| (s.unicode_host, s.punycode_host));
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.is_loading = true;
            if display.starts_with("ferox://error") {
                if tab.error_original_url.is_none() {
                    tab.error_original_url = extract_error_target_url(&display);
                }
            } else {
                tab.error_original_url = None;
                tab.pending_nav_url =
                    (!display.starts_with("ferox://") && display != "about:blank")
                        .then_some(display.clone());
            }
            let committed = tab.webview.as_ref().map(get_source_url).unwrap_or_default();
            let typed = tab.user_nav_url.take().is_some_and(|u| same_url(&u, &display));
            if typed || can_show_pending_url(tab.web_content_seen, &committed, &display) {
                tab.url = display.clone();
                tab.spoof_warning = spoof;
            }
            tab.media_snapshot = None;
            tab.reader_mode_active = false;
            if !display.starts_with("ferox://blocked") {
                tab.cert_error = None;
            }
            tab.blocked_popups.clear();
        }
        if self.miniplayer_tab_id == Some(tab_id)
            && (display.starts_with("ferox://") || !self.miniplayer_reparented)
        {
            self.exit_miniplayer(false, false);
        }
        self.session_dirty = true;
        self.sync_media_poll_timer();
        self.mark_shell_dirty();
    }

    #[allow(clippy::too_many_arguments)]
    fn on_tab_nav_completed(
        &mut self,
        tab_id: u64,
        url: &str,
        title: &str,
        can_back: bool,
        can_fwd: bool,
        is_success: bool,
        error_status: i32,
        http_status: i32,
        network_error: bool,
    ) {
        let display = to_display_url(url);
        let mut is_priv = false;
        let mut cert_err_present = false;
        let mut hist_title = String::new();
        let mut pending_nav = None;
        let spoof = check_homograph_host(&display).map(|s| (s.unicode_host, s.punycode_host));
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.is_loading = false;
            tab.web_content_seen |= is_web_content_url(url);
            tab.url = display.clone();
            pending_nav = tab.pending_nav_url.take();
            if is_success && !display.starts_with("ferox://error") {
                tab.error_original_url = None;
            } else if display.starts_with("ferox://error") && tab.error_original_url.is_none() {
                tab.error_original_url = extract_error_target_url(&display);
            }
            if !title.trim().is_empty() {
                tab.title = title.to_string();
            }
            hist_title = tab.title.clone();
            tab.can_go_back = can_back;
            tab.can_go_forward = can_fwd;
            tab.spoof_warning = spoof;
            is_priv = tab.is_private;
            cert_err_present = tab.cert_error.is_some();
        }

        let failed_https_orig = if is_success || http_status > 0 || error_status == 14 {
            self.security_state
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .pending_https_upgrades
                .remove(&tab_id);
            None
        } else if !cert_err_present {
            let mut sec = self
                .security_state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let candidate_host = if !url.is_empty() && url != "about:blank" {
                extract_host(url)
            } else {
                pending_nav.as_deref().map(extract_host).unwrap_or_default()
            };
            let matches = !candidate_host.is_empty()
                && sec
                    .pending_https_upgrades
                    .get(&tab_id)
                    .is_some_and(|orig| extract_host(orig) == candidate_host);
            if matches {
                sec.pending_https_upgrades.remove(&tab_id)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(orig_http) = failed_https_orig {
            let blocked = build_blocked_url(
                "https",
                &orig_http,
                self.tr(
                    "Trang web không hỗ trợ HTTPS hoặc không phản hồi qua kết nối bảo mật.",
                    "This website does not support HTTPS or failed to respond securely.",
                ),
                "",
            );
            self.redirect_tab_to_blocked(tab_id, blocked, None);
            return;
        }

        if !is_success
            && !cert_err_present
            && network_error
        {
            let failed_url = if !display.is_empty()
                && !display.starts_with("ferox://")
                && display != "about:blank"
            {
                display.clone()
            } else {
                pending_nav.unwrap_or_default()
            };
            if !failed_url.is_empty()
                && !failed_url.starts_with("ferox://")
                && failed_url != "about:blank"
            {
                let code = web_error_status_code(error_status);
                let err_url = build_error_url("network", code, &failed_url, "");
                self.redirect_tab_to_error(tab_id, err_url, Some(failed_url));
                return;
            }
        }

        // A stopped, superseded or download navigation is not a new visit to the page on screen.
        let page_loaded = is_success || http_status > 0;
        if page_loaded && !is_priv && !display.starts_with("ferox://") {
            let _ = self.storage.record_history(&display, &hist_title);
        }
        let new_host = extract_host(&display);
        if is_http_url(&display) && !new_host.is_empty() {
            let target_zoom = self.site_zooms.get(&new_host).copied().unwrap_or(1.0);
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                if new_host != tab.last_zoom_host {
                    tab.last_zoom_host = new_host;
                    if (tab.zoom_factor - target_zoom).abs() >= 0.005 {
                        tab.zoom_factor = target_zoom;
                        if let Some(ctrl) = &tab.controller {
                            set_zoom_factor(ctrl, target_zoom);
                        }
                    }
                }
            }
        } else if display.starts_with("ferox://") {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.last_zoom_host.clear();
                if (tab.zoom_factor - 1.0).abs() >= 0.005 {
                    tab.zoom_factor = 1.0;
                    if let Some(ctrl) = &tab.controller {
                        set_zoom_factor(ctrl, 1.0);
                    }
                }
            }
        }
        self.session_dirty = true;
        self.adblock_push_dirty = false;
        self.last_adblock_chrome_push = Instant::now();
        self.mark_shell_dirty();
        if let Some(page) = internal_page_name(&display) {
            self.push_internal_page_data(tab_id, &page);
        } else {
            if !is_priv {
                self.push_autofill_credentials_to_tab(tab_id);
            }
            if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                if let Some(wv) = t.webview.as_ref() {
                    let active_host = extract_host(&display);
                    let guard_enabled = self.settings.popup_blocker_enabled
                        && !self
                            .security_state
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .popup_allowed_hosts
                            .contains(&active_host);
                    let hover_js = build_hover_pip_toggle_script(
                        &t.internal_sym_key,
                        self.settings.hover_miniplayer_btn,
                    );
                    execute_script(wv, &hover_js);
                    let msg = serde_json::json!({
                        "__feroxHostPopupGuard": true,
                        "ferox_host_token": t.host_msg_token.as_ref(),
                        "enabled": guard_enabled,
                    });
                    if let Ok(json) = serde_json::to_string(&msg) {
                        crate::webview::post_json(wv, &json);
                    }
                }
            }
            if self.miniplayer_tab_id == Some(tab_id) && self.miniplayer_reparented {
                let is_pinned = self.window.is_miniplayer_topmost();
                if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                    if let Some(wv) = t.webview.as_ref() {
                        let script = build_force_fallback_enter_miniplayer_script(
                            &t.internal_sym_key,
                            self.miniplayer_nonce,
                            is_pinned,
                            self.is_en(),
                        );
                        execute_media_script(wv, &script, tab_id, self.tx.clone());
                    }
                }
            } else {
                self.query_tab_media(tab_id);
            }
        }
    }

    fn on_tab_title_changed(&mut self, tab_id: u64, title: String) {
        let mut url_for_hist = String::new();
        let mut is_priv = false;
        let mut changed = false;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if !title.is_empty() && tab.title != title {
                tab.title = title.clone();
                changed = true;
            }
            url_for_hist = tab.url.clone();
            is_priv = tab.is_private;
        }
        if changed {
            if !is_priv && !url_for_hist.is_empty() {
                let _ = self.storage.update_history_title(&url_for_hist, &title);
            }
            self.session_dirty = true;
            self.mark_shell_dirty();
        }
    }

    fn on_tab_favicon_changed(&mut self, tab_id: u64, favicon_url: String) {
        let mut cache_host = String::new();
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.favicon_url = favicon_url.clone();
            if !tab.is_private
                && (favicon_url.starts_with("https://")
                    || favicon_url.starts_with("http://")
                    || favicon_url.starts_with("data:"))
            {
                let h = extract_host(&tab.url);
                if !h.is_empty() && !tab.url.starts_with("ferox://") {
                    cache_host = h;
                }
            }
        }
        if !cache_host.is_empty() && favicon_url.len() <= 16_384 {
            let unchanged = self
                .favicon_cache
                .get(&cache_host)
                .is_some_and(|v| v == &favicon_url);
            if !unchanged {
                let _ = self.storage.save_favicon(&cache_host, &favicon_url);
                if self.favicon_cache.len() >= 500 && !self.favicon_cache.contains_key(&cache_host) {
                    if let Some(evict) = self.favicon_cache.keys().next().cloned() {
                        self.favicon_cache.remove(&evict);
                    }
                }
                self.favicon_cache.insert(cache_host, favicon_url);
                self.shell_dirty_favicons = true;
            }
        }
        self.mark_shell_dirty();
    }

    fn on_download_started(
        &mut self,
        id: u64,
        url: String,
        save_path: String,
        total_bytes: i64,
        is_private: bool,
        operation: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DownloadOperation,
    ) {
        let filename = PathBuf::from(&save_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());
        let risk = assess_download_risk(&url, &save_path);
        let needs_guard = self.settings.download_guard_enabled && risk.level != "safe";
        if needs_guard {
            download_pause(&operation);
        }
        let reason_text = if self.is_en() {
            risk.reason_en.clone()
        } else {
            risk.reason_vi.clone()
        };
        let dl_state = if needs_guard {
            "pending_confirm".to_string()
        } else {
            "in_progress".to_string()
        };
        let item = DownloadItem {
            id,
            filename,
            url,
            save_path,
            total_bytes,
            received_bytes: 0,
            state: dl_state,
            can_resume: needs_guard,
            started_at: Utc::now().timestamp(),
            risk_level: risk.level.to_string(),
            risk_reason: reason_text,
        };
        if is_private {
            self.private_download_ids.insert(id);
        } else {
            let _ = self.storage.upsert_download(&item);
        }
        self.downloads.insert(0, item);
        self.download_ops.insert(id, operation);
        self.shell_dirty_downloads = true;
        self.last_download_persist = Instant::now();
        self.last_download_ui_push = Instant::now();
        self.mark_shell_dirty();
        if needs_guard {
            self.send_toast(
                self.tr(
                    "Download Guard đã tạm giữ tệp có rủi ro — kiểm tra mục Tải xuống",
                    "Download Guard held a risky download — review Downloads",
                ),
                "error",
            );
            if !self.is_locked {
                let (cw, _) = self.window.client_size();
                let w_css = (cw as f64) / self.window.dpi_scale();
                let top_y = self.window.top_inset_css() + self.full_chrome_height_css() + 6.0;
                self.open_ui_popup("downloads", (w_css - 370.0).max(12.0), top_y, 350.0, 360.0);
            }
        } else {
            self.send_toast(
                self.tr("Đang tải xuống tệp mới...", "Downloading file..."),
                "info",
            );
        }
    }

    fn on_download_progress(
        &mut self,
        id: u64,
        received_bytes: i64,
        total_bytes: i64,
        state: String,
        can_resume: bool,
    ) {
        if state == "completed" || state == "interrupted" {
            self.download_ops.remove(&id);
        }
        let is_priv = self.private_download_ids.contains(&id);
        let is_en = self.is_en();
        let mut state_changed = false;
        let mut finished_toast: Option<(String, &'static str)> = None;
        if let Some(item) = self.downloads.iter_mut().find(|d| d.id == id) {
            // Do not let WebView2's paused state overwrite Download Guard's pending_confirm gate.
            let effective_state = if item.state == "pending_confirm" && state == "paused" {
                "pending_confirm".to_string()
            } else {
                state
            };
            let prev_state = item.state.clone();
            state_changed = prev_state != effective_state;
            item.received_bytes = received_bytes;
            if total_bytes > 0 {
                item.total_bytes = total_bytes;
            }
            item.state = effective_state.clone();
            item.can_resume = can_resume;
            if state_changed && prev_state != "completed" && effective_state == "completed" {
                let msg = if is_en {
                    format!("Download completed: {}", item.filename)
                } else {
                    format!("Đã tải xong: {}", item.filename)
                };
                finished_toast = Some((msg, "success"));
            }
            if !is_priv && (state_changed || self.last_download_persist.elapsed().as_millis() >= 500)
            {
                let _ = self.storage.upsert_download(item);
                self.last_download_persist = Instant::now();
            }
        }
        if let Some((msg, level)) = finished_toast {
            self.send_toast(&msg, level);
        }
        if state_changed || self.last_download_ui_push.elapsed().as_millis() >= 200 {
            self.last_download_ui_push = Instant::now();
            self.shell_dirty_downloads = true;
            self.mark_shell_dirty();
            self.refresh_open_internal_pages("downloads");
        }
    }

    fn on_filter_lists_downloaded(&mut self, results: Vec<(String, usize, i64)>) {
        let was_manual = self.filter_update_manual;
        self.filter_update_manual = false;
        let mut updated_count = 0usize;
        {
            let mut ab = self.adblock.write().unwrap_or_else(|e| e.into_inner());
            ab.is_updating = false;
            for (id, count, ts) in results {
                if let Some(pref) = ab.apply_downloaded_list(&id, count, ts) {
                    let _ = self.storage.save_filter_list_pref(&pref);
                    updated_count += 1;
                }
            }
        }
        if updated_count > 0 {
            self.spawn_adblock_rebuild();
            let msg = if self.is_en() {
                format!("Updated {} AdBlock filter list(s)", updated_count)
            } else {
                format!("Đã cập nhật {} bộ lọc AdBlock", updated_count)
            };
            self.send_toast(&msg, "success");
        } else if was_manual {
            self.send_toast(
                self.tr(
                    "Không tải được bộ lọc AdBlock (kiểm tra kết nối mạng)",
                    "Could not download AdBlock filter lists (check your network)",
                ),
                "error",
            );
        }
        self.refresh_open_internal_pages("adblock");
    }

    fn on_update_check_completed(&mut self, res: Result<crate::updater::UpdateReleaseInfo, String>) {
        let is_auto = self.update_check_is_auto;
        self.update_check_is_auto = false;
        match res {
            Ok(info) => {
                let msg = if info.update_available {
                    if self.is_en() {
                        format!(
                            "Update available: v{} (current v{})",
                            info.latest_version,
                            env!("CARGO_PKG_VERSION")
                        )
                    } else {
                        format!(
                            "Có bản mới v{} (hiện tại v{})",
                            info.latest_version,
                            env!("CARGO_PKG_VERSION")
                        )
                    }
                } else if self.is_en() {
                    format!("You are up to date (v{})", env!("CARGO_PKG_VERSION"))
                } else {
                    format!(
                        "Bạn đang dùng phiên bản mới nhất v{}",
                        env!("CARGO_PKG_VERSION")
                    )
                };
                let should_auto_download =
                    is_auto && info.update_available && self.settings.auto_update_app;
                let ready_same = self
                    .pending_update_installer
                    .as_ref()
                    .is_some_and(|p| p.version == info.latest_version && p.path.exists());
                self.update_status = UpdateStatusInfo {
                    state: if ready_same {
                        "ready".to_string()
                    } else if info.update_available {
                        "available".to_string()
                    } else {
                        "up_to_date".to_string()
                    },
                    latest_version: Some(info.latest_version.clone()),
                    release_notes: if info.release_notes.trim().is_empty() {
                        None
                    } else {
                        Some(info.release_notes.clone())
                    },
                    download_url: info.download_url.clone(),
                    message: msg,
                    update_available: info.update_available,
                };
                self.last_release_info = Some(info);
                if should_auto_download && !ready_same {
                    self.start_update_download(true);
                    return;
                }
            }
            Err(err) => {
                if is_auto {
                    self.update_status.state = "idle".to_string();
                } else {
                    self.update_status.state = "error".to_string();
                    self.update_status.message = err;
                }
            }
        }
        self.refresh_open_internal_pages("settings");
    }

    fn on_update_download_completed(
        &mut self,
        res: Result<crate::updater::VerifiedInstaller, String>,
    ) {
        let is_auto = self.update_download_is_auto;
        self.update_download_is_auto = false;
        match res {
            Ok(verified) => {
                let ver = if !verified.version.is_empty() {
                    verified.version.clone()
                } else {
                    self.last_release_info
                        .as_ref()
                        .map(|i| i.latest_version.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "latest".to_string())
                };
                self.pending_update_installer = Some(verified);
                self.update_status.state = "ready".to_string();
                self.update_status.message = if self.is_en() {
                    format!(
                        "Ready to install v{} — click Update or close Ferox",
                        ver
                    )
                } else {
                    format!(
                        "Đã sẵn sàng cài đặt v{} — bấm Cập nhật hoặc đóng trình duyệt",
                        ver
                    )
                };
                self.mark_shell_dirty();
                if is_auto {
                    let msg = if self.is_en() {
                        format!("Ferox v{} downloaded — restart or close to update", ver)
                    } else {
                        format!("Đã tải bản mới v{} — khởi động lại hoặc đóng app để cập nhật", ver)
                    };
                    self.send_toast(&msg, "info");
                } else {
                    self.apply_pending_update(true);
                }
            }
            Err(err) => {
                if is_auto {
                    self.update_status.state = if self.update_status.update_available {
                        "available".to_string()
                    } else {
                        "idle".to_string()
                    };
                } else {
                    self.update_status.state = "error".to_string();
                    self.update_status.message = err.clone();
                    let msg = if self.is_en() {
                        format!("Update failed: {}", err)
                    } else {
                        format!("Cập nhật thất bại: {}", err)
                    };
                    self.send_toast(&msg, "error");
                }
            }
        }
        self.refresh_open_internal_pages("settings");
    }

    fn on_tab_media_snapshot(
        &mut self,
        tab_id: u64,
        snapshot: Option<crate::media_bridge::RawMediaSnapshot>,
    ) {
        let mut changed = false;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            let prev_playing = t
                .media_snapshot
                .as_ref()
                .map(|s| s.is_playing)
                .unwrap_or(t.is_playing_audio);
            let next_playing = snapshot.as_ref().is_some_and(|s| s.is_playing);
            if prev_playing != next_playing
                || t.media_snapshot.is_some() != snapshot.is_some()
                || t.media_snapshot != snapshot
            {
                changed = true;
            }
            if let Some(ref snap) = snapshot {
                t.is_playing_audio = snap.is_playing;
            }
            t.media_snapshot = snapshot;
        }
        self.sync_media_poll_timer();
        if changed {
            self.mark_shell_dirty();
        }
        if self.popup_kind == Some(PopupKind::Media) {
            self.push_popup_state_update();
        }
    }

    fn on_miniplayer_bridge(&mut self, tab_id: u64, nonce: u64, act: &str) {
        if self.miniplayer_tab_id != Some(tab_id) || nonce == 0 || nonce != self.miniplayer_nonce {
            return;
        }
        match act {
            "drag" => self.window.start_miniplayer_drag(),
            "dblclick" => {
                self.window.toggle_miniplayer_size();
                let (cw, ch) = self.window.miniplayer_content_size();
                self.handle_miniplayer_resize(cw, ch);
            }
            "toggle_pin" => {
                let pinned = self.window.toggle_miniplayer_topmost();
                if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                    if let Some(wv) = t.webview.as_ref() {
                        execute_script(wv, &build_set_pinned_script(&t.internal_sym_key, pinned));
                    }
                }
            }
            "fallback_reparent" => {
                *self.miniplayer_pending.lock().unwrap_or_else(|e| e.into_inner()) = None;
                if let Some(ctrl) = self.miniplayer_popup_ctrl.take() {
                    close_controller(ctrl);
                }
                self.miniplayer_reparented = true;
                let (cw, ch) = self.window.miniplayer_content_size();
                if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
                    if let Some(ctrl) = &tab.controller {
                        set_controller_parent(ctrl, self.window.hwnd_miniplayer_content);
                        set_controller_bounds(ctrl, cw, ch);
                        set_controller_visible(ctrl, true);
                        tab.is_visible.set(true);
                        tab.in_miniplayer_bg.set(false);
                        tab.last_bounds.set((0, 0, 0, 0));
                    }
                }
                self.update_layout();
            }
            "return" => self.exit_miniplayer(false, true),
            "hide" => self.exit_miniplayer(false, false),
            "close" => self.exit_miniplayer(self.settings.miniplayer_pause_on_close, false),
            _ => {}
        }
    }

    fn on_panel_command(&mut self, act: PanelAction) {
        match act {
            PanelAction::SelectMenu => {
                let (ax, ay) = self.window.panel_anchor_css();
                self.open_ui_popup("webpanels", ax, ay, 300.0, 340.0);
            }
            PanelAction::PinCurrent => {
                if let Some((tab_url, tab_title)) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == self.active_tab_id)
                    .map(|t| (t.url.clone(), t.title.clone()))
                {
                    if tab_url.starts_with("http://") || tab_url.starts_with("https://") {
                        let title = if tab_title.trim().is_empty() {
                            extract_host(&tab_url)
                        } else {
                            tab_title
                        };
                        self.add_web_panel(&title, &tab_url);
                    } else {
                        self.send_toast(
                            self.tr(
                                "Chỉ có thể ghim trang web http/https vào Bảng web",
                                "Only http/https web pages can be pinned to Web Panels",
                            ),
                            "info",
                        );
                    }
                }
            }
            PanelAction::OpenInTab => {
                let u = self.side_panel_url.clone();
                if u.starts_with("http://") || u.starts_with("https://") {
                    self.create_tab(&u, false, true, false);
                }
            }
            PanelAction::Close => self.close_side_panel(),
        }
    }

    fn on_screenshot_captured(&self, base64_png: Option<String>, error: Option<String>) {
        if let Some(err) = error {
            self.send_toast(&err, "error");
        } else if let Some(b64) = base64_png {
            match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                Ok(bytes) => {
                    let dir = self.screenshots_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let name = format!(
                        "ferox-screenshot-{}.png",
                        Utc::now().format("%Y%m%d-%H%M%S-%3f")
                    );
                    let dest = dir.join(name);
                    match std::fs::write(&dest, bytes) {
                        Ok(()) => {
                            let msg = if self.is_en() {
                                format!("Saved screenshot: {}", dest.display())
                            } else {
                                format!("Đã lưu ảnh chụp: {}", dest.display())
                            };
                            self.send_toast(&msg, "success");
                        }
                        Err(e) => {
                            let msg = if self.is_en() {
                                format!("Failed to save screenshot: {}", e)
                            } else {
                                format!("Lưu ảnh chụp thất bại: {}", e)
                            };
                            self.send_toast(&msg, "error");
                        }
                    }
                }
                Err(e) => {
                    let msg = if self.is_en() {
                        format!("PNG decode failed: {}", e)
                    } else {
                        format!("Giải mã PNG thất bại: {}", e)
                    };
                    self.send_toast(&msg, "error");
                }
            }
        }
    }

    fn handle_shortcut(&mut self, vk: u32, ctrl: bool, shift: bool, alt: bool) {
        if self.is_locked {
            return;
        }
        let Some(shortcut) = match_shortcut(vk, ctrl, shift, alt) else {
            return;
        };
        match shortcut {
            BrowserShortcut::LockBrowser => self.request_lock_browser(),
            BrowserShortcut::NewTab => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, self.start_private, true, false);
            }
            BrowserShortcut::NewWindow => {
                if let Err(err) = spawn_new_window(&[], self.dev_mode) {
                    self.send_toast(&err, "error");
                }
            }
            BrowserShortcut::CloseTab => self.close_tab(self.active_tab_id),
            BrowserShortcut::ReopenClosedTab => self.reopen_closed_tab(),
            BrowserShortcut::NewPrivateTab => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, true, true, false);
            }
            BrowserShortcut::FocusOmnibox => {
                if self.settings.auto_hide_top_bar {
                    self.open_floating_top_chrome();
                }
                move_focus_programmatic(&self.shell_ctrl);
                self.send_chrome_event(&HostEvent::FocusOmnibox);
            }
            BrowserShortcut::FindInPage => {
                self.find_bar_open = true;
                self.update_layout();
                if self.settings.auto_hide_top_bar {
                    self.open_floating_top_chrome();
                }
                move_focus_programmatic(&self.shell_ctrl);
                self.mark_shell_dirty();
                self.send_chrome_event(&HostEvent::OpenFindBar);
            }
            BrowserShortcut::OpenHistory => {
                self.create_tab("ferox://history", false, true, false);
            }
            BrowserShortcut::OpenDownloads => {
                self.create_tab("ferox://downloads", false, true, false);
            }
            BrowserShortcut::ToggleBookmark => self.toggle_current_bookmark(),
            BrowserShortcut::BookmarkAllTabs => self.bookmark_all_open_tabs(),
            BrowserShortcut::OpenBookmarks => {
                self.create_tab("ferox://bookmarks", false, true, false);
            }
            BrowserShortcut::ToggleBookmarksBar => self.toggle_bookmarks_bar(),
            BrowserShortcut::OpenCommandPalette => self.open_command_palette(),
            BrowserShortcut::ToggleSplitView => self.toggle_split_view(),
            BrowserShortcut::ToggleSidebar => self.toggle_sidebar(),
            BrowserShortcut::ToggleAutoHideTopBar => self.toggle_auto_hide_top_bar(),
            BrowserShortcut::ToggleReaderMode => self.toggle_reader_mode(),
            BrowserShortcut::CaptureScreenshot => self.capture_screenshot(false),
            BrowserShortcut::ToggleSidePanel => self.toggle_side_panel(),
            BrowserShortcut::ToggleMuteActiveTab => self.toggle_mute_tab(self.active_tab_id, true),
            BrowserShortcut::OpenMediaControls => self.open_media_controls_popup(),
            BrowserShortcut::CopyCleanUrl => self.copy_clean_url(None),
            BrowserShortcut::ToggleMiniplayer => self.toggle_miniplayer(None),
            BrowserShortcut::PrevWorkspace => self.cycle_workspace(-1),
            BrowserShortcut::NextWorkspace => self.cycle_workspace(1),
            BrowserShortcut::SwitchTabIndex(idx) => self.switch_tab_by_index(idx),
            BrowserShortcut::CycleTab(delta) => self.cycle_tab(delta),
            BrowserShortcut::ZoomIn => self.adjust_zoom(0.1),
            BrowserShortcut::ZoomOut => self.adjust_zoom(-0.1),
            BrowserShortcut::ZoomReset => self.set_zoom(1.0),
            BrowserShortcut::Print => self.print_active_tab(),
            BrowserShortcut::Reload => self.reload_active_tab(),
            BrowserShortcut::HardReload => self.hard_reload_active_tab(),
            BrowserShortcut::OpenDevTools => self.open_devtools(),
            BrowserShortcut::ToggleFullscreen => self.toggle_fullscreen_mode(),
            BrowserShortcut::GoBack => self.go_back(),
            BrowserShortcut::GoForward => self.go_forward(),
            BrowserShortcut::GoHome => {
                let home = self.settings.home_url.clone();
                self.navigate_active_tab(&home);
            }
            BrowserShortcut::ClearBrowsingDataShortcut => {
                self.create_tab("ferox://settings?section=privacy", false, true, false);
            }
            BrowserShortcut::ViewSource => {
                if let Some((url, is_priv)) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == self.active_tab_id)
                    .map(|t| (t.url.clone(), t.is_private))
                {
                    if is_http_url(&url) {
                        self.create_tab(&format!("view-source:{}", url), is_priv, true, false);
                    }
                }
            }
            BrowserShortcut::FindNext => {
                if self.find_bar_open && !self.last_find_query.trim().is_empty() {
                    let q = self.last_find_query.clone();
                    self.run_find_in_page(q, true, self.last_find_match_case);
                } else {
                    self.find_bar_open = true;
                    self.update_layout();
                    if self.settings.auto_hide_top_bar {
                        self.open_floating_top_chrome();
                    }
                    move_focus_programmatic(&self.shell_ctrl);
                    self.mark_shell_dirty();
                    self.send_chrome_event(&HostEvent::OpenFindBar);
                }
            }
            BrowserShortcut::FindPrev => {
                if self.find_bar_open && !self.last_find_query.trim().is_empty() {
                    let q = self.last_find_query.clone();
                    self.run_find_in_page(q, false, self.last_find_match_case);
                } else {
                    self.find_bar_open = true;
                    self.update_layout();
                    if self.settings.auto_hide_top_bar {
                        self.open_floating_top_chrome();
                    }
                    move_focus_programmatic(&self.shell_ctrl);
                    self.mark_shell_dirty();
                    self.send_chrome_event(&HostEvent::OpenFindBar);
                }
            }
            BrowserShortcut::Escape => {
                if self.glance_open {
                    self.close_glance();
                } else if self.popup_kind.is_some() {
                    self.close_popup();
                } else if self.find_bar_open {
                    self.close_find_bar();
                } else if self.window.is_fullscreen() && !self.html_fullscreen {
                    self.window.set_fullscreen(false);
                    self.update_layout();
                } else if self
                    .tabs
                    .iter()
                    .find(|t| t.id == self.active_tab_id)
                    .is_some_and(|t| t.is_loading)
                {
                    self.stop_active_tab();
                } else if self.chrome_input_focused {
                    self.chrome_input_focused = false;
                    self.send_chrome_event(&HostEvent::EscapeChrome);
                    if self.top_chrome_overlay.is_floating_or_animating() {
                        self.hide_floating_top_chrome_immediately();
                    }
                    if let Some(ctrl) = self
                        .tabs
                        .iter()
                        .find(|t| t.id == self.active_tab_id)
                        .and_then(|t| t.controller.as_ref())
                    {
                        move_focus_programmatic(ctrl);
                    }
                }
                self.sync_esc_intercept();
            }
        }
    }
}
