use std::sync::atomic::Ordering;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
};
use windows_core::{HSTRING, PCWSTR};

use crate::events::BgEvent;
use crate::extensions::{
    download_and_unpack_webstore_crx, parse_chrome_webstore_id, unpack_extension_package,
};
use crate::importer::{
    default_export_path, export_netscape_bookmarks_html, parse_netscape_bookmarks_html,
};
use crate::ipc::{BrowserSettings, HostEvent, UiCommand};
use crate::media_bridge::build_hover_pip_toggle_script;
use crate::os_integration::{
    open_default_apps_settings, register_default_browser, spawn_new_window, spawn_new_window_opts,
};
use crate::security::{
    build_fill_password_script, decrypt_vault_payload, encrypt_vault_payload,
    format_passwords_csv, generate_salt, hash_pin, normalize_password_origin,
    parse_passwords_universal, pin_hash_needs_upgrade, verify_pin, PortablePasswordRecord,
};
use crate::storage::ExtensionMeta;
use crate::url_cleaner::clean_tracking_url;
use crate::urls::{
    internal_page_name, looks_like_url, sanitize_custom_search_url, INTERNAL_PAGES,
};
use crate::util::{extract_host, is_http_url, write_atomic, DEFAULT_BOOKMARK_FOLDER};
use crate::webview::{
    add_browser_extension, apply_tracking_prevention, clear_browsing_data,
    clear_origin_storage_cdp, clear_site_cookies, download_cancel, download_pause,
    download_resume, ensure_webview_resumed, execute_script, get_source_url,
    measure_browser_memory, move_focus_programmatic, post_json, remove_extension,
    set_controller_bounds, set_extension_enabled, url_origin,
};
use crate::window::{
    copy_text_to_clipboard, open_shell_path, read_text_from_clipboard, show_in_explorer,
};

use super::popups::PopupKind;
use super::BrowserApp;

impl BrowserApp {
    pub(super) fn handle_ui_command(&mut self, source_tag: &'static str, cmd: UiCommand) {
        if self.is_locked {
            match cmd {
                UiCommand::ShellReady
                | UiCommand::UnlockBrowser { .. }
                | UiCommand::WindowMinimize
                | UiCommand::WindowToggleMaximize
                | UiCommand::WindowClose
                | UiCommand::WindowStartDrag => {}
                _ => return,
            }
        }
        match cmd {
            UiCommand::ShellReady => {
                self.shell_dirty_bookmarks = true;
                self.shell_dirty_extensions = true;
                self.shell_dirty_downloads = true;
                self.shell_dirty_web_panels = true;
                self.shell_dirty_favicons = true;
                self.mark_shell_dirty();
                self.flush_ui_updates();
            }
            UiCommand::ToggleSidebar => self.toggle_sidebar(),
            UiCommand::ToggleAutoHideTopBar => self.toggle_auto_hide_top_bar(),
            UiCommand::ChromeFocusChanged { focused } => self.chrome_input_focused = focused,
            UiCommand::PopupReady => {
                if let Some(kind) = self.popup_kind.clone() {
                    let suggestions = if kind == PopupKind::Omnibox {
                        self.omnibox_suggestions.clone()
                    } else {
                        Vec::new()
                    };
                    self.send_popup_mode(&kind, suggestions);
                }
            }
            UiCommand::PageReady { page } => {
                self.refresh_open_internal_pages(&page);
            }
            UiCommand::NewTab { .. }
            | UiCommand::NewWindow { .. }
            | UiCommand::MoveTabToNewWindow { .. }
            | UiCommand::SetTabGroup { .. }
            | UiCommand::UngroupTab { .. }
            | UiCommand::SwitchTab { .. }
            | UiCommand::CloseTab { .. }
            | UiCommand::CloseOtherTabs { .. }
            | UiCommand::CloseTabsBelow { .. }
            | UiCommand::CloseDuplicateTabs
            | UiCommand::ReopenClosedTab
            | UiCommand::ReopenClosedTabItem { .. }
            | UiCommand::ClearClosedTabs
            | UiCommand::DuplicateTab { .. }
            | UiCommand::ReloadTab { .. }
            | UiCommand::PinTab { .. }
            | UiCommand::ToggleMuteTab { .. }
            | UiCommand::SleepTab { .. }
            | UiCommand::WakeTab { .. }
            | UiCommand::BookmarkTab { .. }
            | UiCommand::ReloadAllWorkspaceTabs
            | UiCommand::ReloadTabGroup { .. }
            | UiCommand::UngroupTabGroup { .. }
            | UiCommand::CloseTabGroup { .. }
            | UiCommand::NewTabInGroup { .. }
            | UiCommand::ReorderTab { .. }
            | UiCommand::Navigate { .. }
            | UiCommand::PasteAndGo
            | UiCommand::OmniboxContextAction { .. }
            | UiCommand::CopyText { .. }
            | UiCommand::OpenGlance { .. }
            | UiCommand::Back
            | UiCommand::Forward
            | UiCommand::Reload
            | UiCommand::HardReload
            | UiCommand::Stop
            | UiCommand::Home => self.cmd_tabs_and_nav(cmd),

            UiCommand::ToggleBookmark
            | UiCommand::BookmarkAllTabs
            | UiCommand::AddBookmark { .. }
            | UiCommand::UpdateBookmark { .. }
            | UiCommand::DeleteBookmark { .. }
            | UiCommand::DeleteBookmarksBatch { .. }
            | UiCommand::RenameBookmarkFolder { .. }
            | UiCommand::DeleteBookmarkFolder { .. }
            | UiCommand::OpenBookmarkFolder { .. }
            | UiCommand::OpenBookmarksBarAll
            | UiCommand::ToggleBookmarksBar
            | UiCommand::ToggleAdblockGlobal
            | UiCommand::ToggleAdblockSite { .. }
            | UiCommand::AddCustomFilter { .. }
            | UiCommand::RemoveCustomFilter { .. }
            | UiCommand::ToggleFilterList { .. }
            | UiCommand::UpdateFilterLists
            | UiCommand::ClearBlockedLog => self.cmd_bookmarks_and_adblock(cmd),

            UiCommand::OpenPopup { .. }
            | UiCommand::ClosePopup
            | UiCommand::ResizePopup { .. }
            | UiCommand::OmniboxInput { .. }
            | UiCommand::OmniboxMove { .. }
            | UiCommand::OmniboxSubmit { .. }
            | UiCommand::OpenExtensionPopup { .. }
            | UiCommand::InstallExtensionFolder
            | UiCommand::InstallExtensionPackage
            | UiCommand::InstallExtensionFromWebstore { .. }
            | UiCommand::ToggleExtension { .. }
            | UiCommand::RemoveExtension { .. }
            | UiCommand::TogglePinExtension { .. }
            | UiCommand::OpenExtensionOptions { .. } => self.cmd_popups_and_extensions(cmd),

            UiCommand::FindInPage { .. }
            | UiCommand::CloseFindBar
            | UiCommand::ZoomIn
            | UiCommand::ZoomOut
            | UiCommand::ZoomReset
            | UiCommand::OpenDevTools
            | UiCommand::PrintPage
            | UiCommand::ToggleFullscreen => self.cmd_view_and_find(cmd),

            UiCommand::PauseDownload { .. }
            | UiCommand::ResumeDownload { .. }
            | UiCommand::CancelDownload { .. }
            | UiCommand::RemoveDownload { .. }
            | UiCommand::RetryDownload { .. }
            | UiCommand::OpenDownloadsFolder
            | UiCommand::SetAskWhereToSave { .. }
            | UiCommand::OpenDownloadFile { .. }
            | UiCommand::ShowDownloadInFolder { .. }
            | UiCommand::ClearDownloads
            | UiCommand::DeleteHistoryItem { .. }
            | UiCommand::ClearHistory => self.cmd_downloads_and_history(cmd),

            UiCommand::SaveSettings { settings } => self.cmd_save_settings(*settings),
            UiCommand::OpenInternalPage { page } => {
                self.close_popup();
                let target = format!("ferox://{}", page);
                if source_tag == "tab" {
                    self.navigate_active_tab(&target);
                } else {
                    self.create_tab(&target, false, true, false);
                }
            }
            UiCommand::WindowMinimize => {
                self.close_popup();
                self.window.minimize();
            }
            UiCommand::WindowToggleMaximize => {
                self.close_popup();
                self.window.toggle_maximize();
                self.update_layout();
                self.mark_shell_dirty();
            }
            UiCommand::WindowClose => self.window.close(),
            UiCommand::WindowStartDrag => {
                self.close_popup();
                if self.top_chrome_overlay.is_floating_or_animating() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.window.start_drag();
            }
            UiCommand::SwitchWorkspace { .. }
            | UiCommand::CreateWorkspace { .. }
            | UiCommand::DeleteWorkspace { .. }
            | UiCommand::MoveTabToWorkspace { .. }
            | UiCommand::CopyCleanUrl { .. }
            | UiCommand::CopyMarkdownLink { .. }
            | UiCommand::ToggleSplitView
            | UiCommand::SplitWithTab { .. }
            | UiCommand::SwapSplitPanes
            | UiCommand::ResetSplitRatio
            | UiCommand::CloseSplitView
            | UiCommand::OpenCommandPalette
            | UiCommand::PaletteAction { .. } => self.cmd_workspaces_and_split(cmd),

            UiCommand::SetSitePermission { .. }
            | UiCommand::ClearBrowsingData { .. }
            | UiCommand::BypassSecurityWarning { .. }
            | UiCommand::ApproveDownload { .. }
            | UiCommand::OpenBlockedPopup { .. }
            | UiCommand::ToggleSiteJs { .. }
            | UiCommand::ClearSiteData { .. }
            | UiCommand::BurnSession
            | UiCommand::SetPinLock { .. }
            | UiCommand::RemovePinLock { .. }
            | UiCommand::LockBrowser
            | UiCommand::UnlockBrowser { .. }
            | UiCommand::LockVault
            | UiCommand::UnlockVault { .. }
            | UiCommand::SavePassword { .. }
            | UiCommand::UpdatePassword { .. }
            | UiCommand::DeletePassword { .. }
            | UiCommand::RevealSavedPassword { .. }
            | UiCommand::CopySavedPassword { .. }
            | UiCommand::FillSavedPassword { .. }
            | UiCommand::ConfirmPendingPasswordSave { .. }
            | UiCommand::ExportPasswordsEncrypted { .. }
            | UiCommand::ImportPasswordsEncrypted { .. }
            | UiCommand::ImportPasswordsCsv
            | UiCommand::ExportPasswordsCsv
            | UiCommand::RespondPermissionPrompt { .. }
            | UiCommand::RespondScriptDialog { .. } => self.cmd_privacy_and_security(source_tag, cmd),

            UiCommand::ImportBrowserData { .. }
            | UiCommand::RescanBrowsers
            | UiCommand::ImportBookmarksHtml
            | UiCommand::ExportBookmarksHtml
            | UiCommand::RegisterDefaultBrowser
            | UiCommand::MediaControl { .. }
            | UiCommand::CloseMiniplayer { .. }
            | UiCommand::ToggleMiniplayer { .. }
            | UiCommand::ToggleReaderMode
            | UiCommand::CaptureScreenshot { .. }
            | UiCommand::OpenScreenshotsFolder
            | UiCommand::ToggleSidePanel
            | UiCommand::OpenSidePanelUrl { .. }
            | UiCommand::AddWebPanel { .. }
            | UiCommand::RemoveWebPanel { .. }
            | UiCommand::CheckForUpdates
            | UiCommand::DownloadAndInstallUpdate
            | UiCommand::ApplyPendingUpdate
            | UiCommand::PickDownloadFolder
            | UiCommand::PickSyncFolder
            | UiCommand::SetSyncPassphrase { .. }
            | UiCommand::ClearSyncPassphrase
            | UiCommand::SyncNow
            | UiCommand::SleepAllBackgroundTabs
            | UiCommand::RefreshMemoryStats
            | UiCommand::PickNewTabWallpaper
            | UiCommand::ClearNewTabWallpaper => self.cmd_media_panels_and_import(cmd),

            UiCommand::RestartBrowser => {
                self.restart_requested.store(true, Ordering::Release);
                self.window.close();
            }
        }
    }

    fn cmd_tabs_and_nav(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::NewTab {
                url,
                private,
                active,
            } => {
                self.close_popup();
                let target = url.unwrap_or_else(|| self.settings.home_url.clone());
                self.create_tab(&target, private || self.start_private, active, false);
            }
            UiCommand::NewWindow { url } => {
                self.close_popup();
                let targets = url
                    .into_iter()
                    .filter(|u| !u.trim().is_empty())
                    .collect::<Vec<_>>();
                if let Err(err) = spawn_new_window(&targets, self.dev_mode) {
                    self.send_toast(&err, "error");
                }
            }
            UiCommand::MoveTabToNewWindow { tab_id } => {
                self.close_popup();
                let Some((url, is_priv)) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .map(|t| (t.url.clone(), t.is_private))
                else {
                    return;
                };
                match spawn_new_window_opts(&[url], self.dev_mode, is_priv) {
                    Ok(()) => {
                        if self.tabs.len() <= 1 {
                            let home = self.settings.home_url.clone();
                            self.create_tab(&home, self.start_private, true, false);
                        }
                        self.close_tab(tab_id);
                    }
                    Err(err) => self.send_toast(&err, "error"),
                }
            }
            UiCommand::SetTabGroup {
                tab_id,
                group_name,
                group_color,
            } => {
                self.close_popup();
                let clean_name: String = group_name.trim().chars().take(24).collect();
                let clean_color = if group_color.trim().starts_with('#') && group_color.trim().len() == 7 {
                    group_color.trim().to_string()
                } else {
                    "#3b82f6".to_string()
                };
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    t.group_name = clean_name;
                    t.group_color = if t.group_name.is_empty() {
                        String::new()
                    } else {
                        clean_color
                    };
                }
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            UiCommand::UngroupTab { tab_id } => {
                self.close_popup();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    t.group_name.clear();
                    t.group_color.clear();
                }
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            UiCommand::SwitchTab { tab_id } => {
                self.close_popup();
                self.switch_tab(tab_id);
            }
            UiCommand::CloseTab { tab_id } => self.close_tab(tab_id),
            UiCommand::ReopenClosedTab => self.reopen_closed_tab(),
            UiCommand::ReopenClosedTabItem { id } => self.reopen_closed_tab_by_id(id),
            UiCommand::ClearClosedTabs => {
                self.clear_closed_tabs();
                self.send_toast(
                    self.tr("Đã xóa danh sách tab vừa đóng", "Cleared recently closed tabs"),
                    "info",
                );
            }
            UiCommand::DuplicateTab { tab_id } => {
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
            UiCommand::PinTab { tab_id } => {
                let mut changed_profile = false;
                if let Some((is_priv, prev_pinned, next_pinned, ws_id)) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == tab_id)
                    .map(|t| {
                        let prev = t.is_pinned;
                        t.is_pinned = !t.is_pinned;
                        (t.is_private, prev, t.is_pinned, t.workspace_id.clone())
                    })
                {
                    let prev_profile = self.effective_profile_name(is_priv, prev_pinned, &ws_id);
                    let next_profile = self.effective_profile_name(is_priv, next_pinned, &ws_id);
                    changed_profile = prev_profile != next_profile;
                }
                if changed_profile {
                    self.reset_tab_for_profile_change(tab_id);
                }
                self.tabs.sort_by_key(|t| !t.is_pinned);
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            UiCommand::ToggleMuteTab { tab_id } => self.toggle_mute_tab(tab_id, false),
            UiCommand::ReloadTab { tab_id } => self.reload_tab(tab_id),
            UiCommand::CloseOtherTabs { tab_id } => self.close_other_tabs(tab_id),
            UiCommand::CloseTabsBelow { tab_id } => self.close_tabs_below(tab_id),
            UiCommand::CloseDuplicateTabs => self.close_duplicate_tabs(),
            UiCommand::SleepTab { tab_id } => self.sleep_tab_by_id(tab_id),
            UiCommand::WakeTab { tab_id } => {
                self.close_popup();
                self.wake_tab(tab_id);
                self.mark_shell_dirty();
            }
            UiCommand::BookmarkTab { tab_id } => {
                self.close_popup();
                if let Some((title, url)) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .map(|t| (t.title.clone(), t.url.clone()))
                {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        let already = self.bookmarks_cache.iter().any(|b| b.url == url);
                        let _ = self.storage.toggle_bookmark(&title, &url);
                        self.refresh_bookmarks_cache();
                        self.mark_shell_dirty();
                        self.refresh_open_internal_pages("bookmarks");
                        let msg = if already {
                            self.tr("Đã xóa dấu trang", "Removed bookmark")
                        } else {
                            self.tr("Đã lưu dấu trang", "Saved bookmark")
                        };
                        self.send_toast(msg, "success");
                    }
                }
            }
            UiCommand::ReloadAllWorkspaceTabs => {
                self.close_popup();
                let active_ws = self.active_workspace_id.clone();
                let ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_sleeping && (t.is_pinned || t.workspace_id == active_ws)
                    })
                    .map(|t| t.id)
                    .collect();
                for id in ids {
                    self.reload_tab(id);
                }
            }
            UiCommand::ReloadTabGroup { group_name } => {
                self.close_popup();
                let active_ws = self.active_workspace_id.clone();
                let ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_pinned
                            && !t.is_sleeping
                            && t.workspace_id == active_ws
                            && t.group_name == group_name
                    })
                    .map(|t| t.id)
                    .collect();
                for id in ids {
                    self.reload_tab(id);
                }
            }
            UiCommand::UngroupTabGroup { group_name } => {
                self.close_popup();
                let active_ws = self.active_workspace_id.clone();
                for t in &mut self.tabs {
                    if !t.is_pinned
                        && t.workspace_id == active_ws
                        && t.group_name == group_name
                    {
                        t.group_name.clear();
                        t.group_color.clear();
                    }
                }
                self.session_dirty = true;
                self.mark_shell_dirty();
            }
            UiCommand::CloseTabGroup { group_name } => {
                self.close_popup();
                let active_ws = self.active_workspace_id.clone();
                let ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_pinned
                            && t.workspace_id == active_ws
                            && t.group_name == group_name
                    })
                    .map(|t| t.id)
                    .collect();
                for id in ids {
                    self.close_tab(id);
                }
            }
            UiCommand::NewTabInGroup {
                group_name,
                group_color,
            } => {
                self.close_popup();
                let home = self.settings.home_url.clone();
                let new_id = self.create_tab(&home, self.start_private, true, false);
                let clean_name: String = group_name.trim().chars().take(24).collect();
                let clean_color = if group_color.trim().starts_with('#')
                    && group_color.trim().len() == 7
                {
                    group_color.trim().to_string()
                } else {
                    "#3b82f6".to_string()
                };
                if !clean_name.is_empty() {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == new_id) {
                        t.group_name = clean_name;
                        t.group_color = clean_color;
                    }
                    self.session_dirty = true;
                    self.mark_shell_dirty();
                }
            }
            UiCommand::CopyText {
                text,
                clean_url,
                toast,
            } => {
                let final_text = if clean_url {
                    clean_tracking_url(&text).cleaned
                } else {
                    text
                };
                if !final_text.is_empty()
                    && copy_text_to_clipboard(self.window.hwnd_main, &final_text)
                {
                    if let Some(msg) = toast.filter(|m| !m.trim().is_empty()) {
                        self.send_toast(&msg, "success");
                    }
                }
            }
            UiCommand::OpenGlance { url } => {
                self.open_glance(&url);
            }
            UiCommand::PasteAndGo => {
                self.close_popup();
                if let Some(raw) = read_text_from_clipboard(self.window.hwnd_main) {
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        let resolved = self.resolve_omnibox_input(trimmed);
                        self.navigate_active_tab(&resolved);
                    }
                }
            }
            UiCommand::OmniboxContextAction { action } => {
                self.close_popup();
                let text = if action == "paste" {
                    read_text_from_clipboard(self.window.hwnd_main).unwrap_or_default()
                } else {
                    String::new()
                };
                if action != "copy" {
                    move_focus_programmatic(&self.shell_ctrl);
                }
                self.send_chrome_event(&HostEvent::OmniboxEdit { action, text });
            }
            UiCommand::ReorderTab { tab_id, to_index } => {
                if let Some(from) = self.tabs.iter().position(|t| t.id == tab_id) {
                    let was_pinned = self.tabs[from].is_pinned;
                    let item = self.tabs.remove(from);
                    let pinned_count = self.tabs.iter().filter(|t| t.is_pinned).count();
                    let idx = if was_pinned {
                        to_index.min(pinned_count)
                    } else {
                        to_index.clamp(pinned_count, self.tabs.len())
                    };
                    self.tabs.insert(idx, item);
                    self.session_dirty = true;
                    self.mark_shell_dirty();
                }
            }
            UiCommand::Navigate { input } => {
                self.close_popup();
                let resolved = self.resolve_omnibox_input(&input);
                self.navigate_active_tab(&resolved);
            }
            UiCommand::Back => self.go_back(),
            UiCommand::Forward => self.go_forward(),
            UiCommand::Reload => self.reload_active_tab(),
            UiCommand::HardReload => self.hard_reload_active_tab(),
            UiCommand::Stop => self.stop_active_tab(),
            UiCommand::Home => {
                let home = self.settings.home_url.clone();
                self.navigate_active_tab(&home);
            }
            _ => unreachable!(),
        }
    }

    fn cmd_bookmarks_and_adblock(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::ToggleBookmark => self.toggle_current_bookmark(),
            UiCommand::BookmarkAllTabs => self.bookmark_all_open_tabs(),
            UiCommand::AddBookmark { title, url, folder } => {
                let raw = url.trim();
                let target_url = if !raw.contains("://") && looks_like_url(raw) {
                    format!("https://{}", raw)
                } else {
                    raw.to_string()
                };
                if !is_http_url(&target_url) {
                    self.send_toast(
                        self.tr(
                            "URL dấu trang phải bắt đầu bằng http:// hoặc https://",
                            "Bookmark URL must start with http:// or https://",
                        ),
                        "error",
                    );
                } else if let Err(err) =
                    self.storage.add_bookmark_with_folder(&title, &target_url, &folder)
                {
                    self.send_toast(&err.to_string(), "error");
                } else {
                    self.refresh_bookmarks_cache();
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("bookmarks");
                    self.send_toast(self.tr("Đã lưu dấu trang", "Saved bookmark"), "success");
                }
            }
            UiCommand::UpdateBookmark {
                id,
                title,
                url,
                folder,
            } => {
                let raw = url.trim();
                let target_url = if !raw.contains("://") && looks_like_url(raw) {
                    format!("https://{}", raw)
                } else {
                    raw.to_string()
                };
                if !is_http_url(&target_url) {
                    self.send_toast(
                        self.tr(
                            "URL dấu trang phải bắt đầu bằng http:// hoặc https://",
                            "Bookmark URL must start with http:// or https://",
                        ),
                        "error",
                    );
                } else {
                    match self.storage.update_bookmark(id, &title, &target_url, &folder) {
                        Ok(()) => {
                            self.refresh_bookmarks_cache();
                            self.mark_shell_dirty();
                            self.refresh_open_internal_pages("bookmarks");
                            self.send_toast(
                                self.tr("Đã cập nhật dấu trang", "Updated bookmark"),
                                "success",
                            );
                        }
                        Err(err) => self.send_toast(&err.to_string(), "error"),
                    }
                }
            }
            UiCommand::DeleteBookmark { id } => {
                let _ = self.storage.delete_bookmark(id);
                self.refresh_bookmarks_cache();
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("bookmarks");
            }
            UiCommand::DeleteBookmarksBatch { ids } => {
                if let Ok(n) = self.storage.delete_bookmarks_batch(&ids) {
                    self.refresh_bookmarks_cache();
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("bookmarks");
                    let msg = if self.is_en() {
                        format!("Deleted {} bookmark(s)", n)
                    } else {
                        format!("Đã xóa {} dấu trang", n)
                    };
                    self.send_toast(&msg, "info");
                }
            }
            UiCommand::RenameBookmarkFolder {
                old_folder,
                new_folder,
            } => {
                if let Ok(n) = self.storage.rename_bookmark_folder(&old_folder, &new_folder) {
                    self.refresh_bookmarks_cache();
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("bookmarks");
                    if n > 0 {
                        self.send_toast(
                            self.tr("Đã đổi tên thư mục dấu trang", "Renamed bookmark folder"),
                            "success",
                        );
                    }
                }
            }
            UiCommand::DeleteBookmarkFolder { folder } => {
                if let Ok(n) = self.storage.delete_bookmark_folder(&folder) {
                    self.refresh_bookmarks_cache();
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("bookmarks");
                    let msg = if self.is_en() {
                        format!("Deleted folder ({} bookmark(s))", n)
                    } else {
                        format!("Đã xóa thư mục ({} dấu trang)", n)
                    };
                    self.send_toast(&msg, "info");
                }
            }
            UiCommand::OpenBookmarkFolder { folder } => {
                let is_bar = folder.trim().is_empty()
                    || folder == DEFAULT_BOOKMARK_FOLDER
                    || folder.eq_ignore_ascii_case("Bookmarks Bar");
                let urls: Vec<String> = self
                    .bookmarks_cache
                    .iter()
                    .filter(|b| {
                        if is_bar {
                            b.folder.is_empty()
                                || b.folder == DEFAULT_BOOKMARK_FOLDER
                                || b.folder.eq_ignore_ascii_case("Bookmarks Bar")
                        } else {
                            b.folder == folder
                        }
                    })
                    .take(15)
                    .map(|b| b.url.clone())
                    .collect();
                let count = urls.len();
                for u in urls {
                    self.create_tab(&u, self.start_private, false, false);
                }
                if count > 0 {
                    let msg = if self.is_en() {
                        format!("Opened {} bookmark(s) in background tabs", count)
                    } else {
                        format!("Đã mở {} dấu trang trong các tab nền", count)
                    };
                    self.send_toast(&msg, "success");
                }
            }
            UiCommand::OpenBookmarksBarAll => {
                self.close_popup();
                let urls: Vec<String> = self
                    .bookmarks_cache
                    .iter()
                    .filter(|b| {
                        b.folder.is_empty()
                            || b.folder == DEFAULT_BOOKMARK_FOLDER
                            || b.folder.eq_ignore_ascii_case("Bookmarks Bar")
                    })
                    .take(15)
                    .map(|b| b.url.clone())
                    .collect();
                let count = urls.len();
                for u in urls {
                    self.create_tab(&u, self.start_private, false, false);
                }
                if count > 0 {
                    let msg = if self.is_en() {
                        format!("Opened {} bookmark(s) in background tabs", count)
                    } else {
                        format!("Đã mở {} dấu trang trong các tab nền", count)
                    };
                    self.send_toast(&msg, "success");
                }
            }
            UiCommand::ToggleBookmarksBar => self.toggle_bookmarks_bar(),
            UiCommand::ToggleAdblockGlobal => {
                let next = !self.adblock.read().unwrap_or_else(|e| e.into_inner()).is_enabled();
                self.adblock.write().unwrap_or_else(|e| e.into_inner()).set_enabled(next);
                self.adblock_enabled_flag.store(next, Ordering::Relaxed);
                self.settings.adblock_enabled = next;
                let _ = self.storage.save_settings(&self.settings);
                self.sync_youtube_adblock_scripts();
                self.mark_shell_dirty();
                self.refresh_popup_if_open();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::ToggleAdblockSite { host } => {
                let currently = self
                    .adblock
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_host_whitelisted(&host);
                let next = !currently;
                self.adblock
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_whitelisted(&host, next);
                let _ = self.storage.set_whitelisted(&host, next);
                self.sync_youtube_adblock_scripts();
                self.sync_privacy_scripts();
                self.mark_shell_dirty();
                self.refresh_popup_if_open();
                self.refresh_open_internal_pages("adblock");
                self.reload_active_tab();
            }
            UiCommand::AddCustomFilter { rule } => {
                let _ = self.storage.add_custom_rule(&rule);
                self.reload_custom_rules_and_rebuild();
            }
            UiCommand::RemoveCustomFilter { id } => {
                let _ = self.storage.remove_custom_rule(id);
                self.reload_custom_rules_and_rebuild();
            }
            UiCommand::ToggleFilterList { id, enabled } => {
                let pref = self
                    .adblock
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_list_enabled_no_rebuild(&id, enabled);
                if let Some(p) = pref {
                    let _ = self.storage.save_filter_list_pref(&p);
                }
                if id == "easylist_cookie" {
                    self.settings.block_cookie_banners = enabled;
                    let _ = self.storage.save_settings(&self.settings);
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("settings");
                } else if id == "easyprivacy" {
                    self.settings.block_trackers = enabled;
                    let _ = self.storage.save_settings(&self.settings);
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("settings");
                }
                self.spawn_adblock_rebuild();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::UpdateFilterLists => {
                self.filter_update_manual = true;
                self.start_filter_list_update();
            }
            UiCommand::ClearBlockedLog => {
                self.adblock.write().unwrap_or_else(|e| e.into_inner()).clear_log();
                self.refresh_open_internal_pages("adblock");
            }
            _ => unreachable!(),
        }
    }

    fn cmd_popups_and_extensions(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::OpenPopup {
                kind,
                anchor_x,
                anchor_y,
                width,
                height,
                query,
            } => {
                let adj_y = anchor_y + self.window.top_inset_css();
                self.open_ui_popup_with_query(
                    &kind,
                    anchor_x,
                    adj_y,
                    width,
                    height,
                    query.as_deref(),
                );
            }
            UiCommand::ClosePopup => self.close_popup(),
            UiCommand::ResizePopup { width, height } => {
                if self.popup_kind.as_ref().is_some_and(|k| !k.is_extension()) {
                    let (w, h) = self.window.resize_popup(width, height);
                    if let Some(ctrl) = &self.popup_ctrl {
                        set_controller_bounds(ctrl, w, h);
                    }
                }
            }
            UiCommand::OmniboxInput { query } => {
                self.omnibox_last_query = query.clone();
                let (suggestions, completion) = self.build_omnibox_suggestions_with_completion(&query);
                self.omnibox_suggestions = suggestions.clone();
                self.omnibox_selected = None;
                if let Some(wv) = &self.popup_wv {
                    if let Ok(json) = serde_json::to_string(&HostEvent::OmniboxSuggestions {
                        items: suggestions,
                        selected: None,
                        query: query.clone(),
                        popup_width: Some(self.omnibox_popup_width),
                    }) {
                        post_json(wv, &json);
                    }
                }
                self.send_chrome_event(&HostEvent::OmniboxInlineHint {
                    query,
                    completion,
                    preview_url: None,
                });
            }
            UiCommand::OmniboxMove { delta } => {
                if !self.omnibox_suggestions.is_empty() {
                    let len = self.omnibox_suggestions.len() as isize;
                    let next = match self.omnibox_selected {
                        Some(cur) => ((cur as isize + delta as isize).rem_euclid(len)) as usize,
                        None => {
                            if delta >= 0 {
                                0
                            } else {
                                (len - 1) as usize
                            }
                        }
                    };
                    self.omnibox_selected = Some(next);
                    let preview_url = self
                        .omnibox_suggestions
                        .get(next)
                        .map(|item| item.url.clone());
                    if let Some(wv) = &self.popup_wv {
                        if let Ok(json) = serde_json::to_string(&HostEvent::OmniboxSuggestions {
                            items: self.omnibox_suggestions.clone(),
                            selected: self.omnibox_selected,
                            query: self.omnibox_last_query.clone(),
                            popup_width: Some(self.omnibox_popup_width),
                        }) {
                            post_json(wv, &json);
                        }
                    }
                    self.send_chrome_event(&HostEvent::OmniboxInlineHint {
                        query: self.omnibox_last_query.clone(),
                        completion: None,
                        preview_url,
                    });
                }
            }
            UiCommand::OmniboxSubmit { input } => {
                let selected_item = self
                    .omnibox_selected
                    .and_then(|idx| self.omnibox_suggestions.get(idx))
                    .cloned();
                self.close_popup();
                if let Some(item) = selected_item {
                    if let Some(tab_id) = item.tab_id {
                        self.switch_tab(tab_id);
                    } else {
                        let resolved = self.resolve_omnibox_input(&item.url);
                        self.navigate_active_tab(&resolved);
                    }
                } else {
                    let resolved = self.resolve_omnibox_input(&input);
                    self.navigate_active_tab(&resolved);
                }
            }
            UiCommand::OpenExtensionPopup {
                id,
                anchor_x,
                anchor_y,
            } => self.open_extension_popup(&id, anchor_x, anchor_y),
            UiCommand::InstallExtensionFolder => {
                self.close_popup();
                if let Some(folder) = self.window.pick_extension_folder() {
                    if !folder.join("manifest.json").exists() {
                        self.send_toast("Thư mục đã chọn không chứa manifest.json", "error");
                    } else if let Some(p7) = &self.profile7 {
                        add_browser_extension(p7, &folder, self.tx.clone());
                    }
                }
            }
            UiCommand::InstallExtensionPackage => {
                self.close_popup();
                if let Some(pkg) = self.window.pick_extension_package() {
                    let ext_root = self.data_dir.join("extensions");
                    match unpack_extension_package(&pkg, &ext_root) {
                        Ok(unpacked_dir) => {
                            if let Some(p7) = &self.profile7 {
                                add_browser_extension(p7, &unpacked_dir, self.tx.clone());
                            }
                        }
                        Err(err) => self.send_toast(&err, "error"),
                    }
                }
            }
            UiCommand::InstallExtensionFromWebstore { input } => {
                self.close_popup();
                let Some(ext_id) = parse_chrome_webstore_id(&input) else {
                    self.send_toast(
                        self.tr(
                            "URL hoặc ID Chrome Web Store không hợp lệ (cần link detail hoặc 32 ký tự a–p)",
                            "Invalid Chrome Web Store URL or extension ID",
                        ),
                        "error",
                    );
                    return;
                };
                self.send_toast(
                    self.tr(
                        "Đang tải extension từ Chrome Web Store...",
                        "Downloading extension from Chrome Web Store...",
                    ),
                    "info",
                );
                let ext_root = self.data_dir.join("extensions");
                let browser_ver = crate::webview::get_browser_version(&self.env);
                let tx = self.bg_tx.clone();
                std::thread::spawn(move || {
                    let res = download_and_unpack_webstore_crx(
                        &ext_id,
                        &ext_root,
                        browser_ver.as_deref(),
                    );
                    tx.emit(BgEvent::WebstoreExtensionDownloaded(res));
                });
            }
            UiCommand::ToggleExtension { id, enabled } => {
                if let Some(rt) = self.extensions_runtime.iter().find(|e| e.id == id) {
                    set_extension_enabled(&rt.com, enabled, self.tx.clone());
                }
            }
            UiCommand::RemoveExtension { id } => {
                if let Some(rt) = self.extensions_runtime.iter().find(|e| e.id == id) {
                    remove_extension(&rt.com, id, self.tx.clone());
                }
            }
            UiCommand::TogglePinExtension { id } => {
                if let Some(meta) = self.extensions_meta.get_mut(&id) {
                    meta.pinned = !meta.pinned;
                    let _ = self.storage.upsert_extension_meta(meta);
                } else {
                    let meta = ExtensionMeta {
                        id: id.clone(),
                        install_path: String::new(),
                        pinned: true,
                    };
                    let _ = self.storage.upsert_extension_meta(&meta);
                    self.extensions_meta.insert(id, meta);
                }
                self.refresh_extensions_cache();
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("extensions");
            }
            UiCommand::OpenExtensionOptions { id } => {
                self.close_popup();
                if let Some(info) = self.extensions_cache.iter().find(|e| e.id == id) {
                    if let Some(opt) = &info.options_path {
                        let url = format!("chrome-extension://{}/{}", id, opt);
                        self.create_tab(&url, false, true, false);
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_view_and_find(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::FindInPage {
                query,
                forward,
                match_case,
            } => {
                self.run_find_in_page(query, forward, match_case);
            }
            UiCommand::CloseFindBar => self.close_find_bar(),
            UiCommand::ZoomIn => self.adjust_zoom(0.1),
            UiCommand::ZoomOut => self.adjust_zoom(-0.1),
            UiCommand::ZoomReset => self.set_zoom(1.0),
            UiCommand::OpenDevTools => {
                self.close_popup();
                self.open_devtools();
            }
            UiCommand::PrintPage => {
                self.close_popup();
                self.print_active_tab();
            }
            UiCommand::ToggleFullscreen => {
                self.close_popup();
                self.toggle_fullscreen_mode();
            }
            _ => unreachable!(),
        }
    }

    fn cmd_downloads_and_history(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::PauseDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    download_pause(op);
                }
            }
            UiCommand::ResumeDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    download_resume(op);
                }
            }
            UiCommand::CancelDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    download_cancel(op);
                } else {
                    let is_priv = self.private_download_ids.contains(&id);
                    if let Some(item) = self.downloads.iter_mut().find(|d| d.id == id) {
                        item.state = "interrupted".to_string();
                        item.can_resume = false;
                        if !is_priv {
                            let _ = self.storage.upsert_download(item);
                        }
                    }
                    self.shell_dirty_downloads = true;
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("downloads");
                }
            }
            UiCommand::RemoveDownload { id } => {
                if let Some(op) = self.download_ops.remove(&id) {
                    download_cancel(&op);
                }
                self.private_download_ids.remove(&id);
                self.downloads.retain(|d| d.id != id);
                let _ = self.storage.delete_download(id);
                self.shell_dirty_downloads = true;
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("downloads");
            }
            UiCommand::RetryDownload { id } => {
                let target_url = self
                    .downloads
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.url.clone())
                    .unwrap_or_default();
                if is_http_url(&target_url) {
                    let is_priv = self.private_download_ids.contains(&id);
                    self.create_tab(&target_url, is_priv, false, false);
                    self.send_toast(
                        self.tr("Đang thử tải lại tệp...", "Retrying download..."),
                        "info",
                    );
                } else {
                    self.send_toast(
                        self.tr(
                            "Không thể tải lại liên kết này",
                            "Cannot retry this download URL",
                        ),
                        "error",
                    );
                }
            }
            UiCommand::OpenDownloadsFolder => {
                let custom = self.settings.download_dir.trim();
                let target = if !custom.is_empty() && std::path::Path::new(custom).is_dir() {
                    Some(std::path::PathBuf::from(custom))
                } else {
                    crate::window::default_downloads_dir()
                };
                if let Some(dir) = target {
                    open_shell_path(&dir.to_string_lossy());
                } else {
                    self.send_toast(
                        self.tr(
                            "Không tìm thấy thư mục tải xuống",
                            "Downloads folder not found",
                        ),
                        "error",
                    );
                }
            }
            UiCommand::SetAskWhereToSave { enabled } => {
                self.settings.ask_where_to_save = enabled;
                let _ = self.storage.save_settings(&self.settings);
                self.security_state
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .update_from_settings(&self.settings);
                self.shell_dirty_downloads = true;
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("downloads");
                self.refresh_open_internal_pages("settings");
            }
            UiCommand::OpenDownloadFile { id } => {
                let path = self
                    .downloads
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.save_path.clone());
                if let Some(p) = path {
                    if std::path::Path::new(&p).exists() {
                        open_shell_path(&p);
                    } else {
                        self.send_toast(
                            self.tr(
                                "Tệp không còn tồn tại trên ổ đĩa",
                                "File was moved or deleted from disk",
                            ),
                            "error",
                        );
                    }
                }
            }
            UiCommand::ShowDownloadInFolder { id } => {
                let path = self
                    .downloads
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.save_path.clone());
                if let Some(p) = path {
                    let fp = std::path::Path::new(&p);
                    if fp.exists() {
                        show_in_explorer(&p);
                    } else if let Some(parent) = fp.parent().filter(|d| d.is_dir()) {
                        open_shell_path(&parent.to_string_lossy());
                        self.send_toast(
                            self.tr(
                                "Tệp đã bị xóa — đã mở thư mục chứa",
                                "File not found — opened containing folder",
                            ),
                            "info",
                        );
                    } else {
                        self.send_toast(
                            self.tr(
                                "Không tìm thấy tệp hoặc thư mục",
                                "File or folder not found",
                            ),
                            "error",
                        );
                    }
                }
            }
            UiCommand::ClearDownloads => {
                self.clear_downloads_list();
                self.refresh_open_internal_pages("downloads");
            }
            UiCommand::DeleteHistoryItem { id } => {
                let _ = self.storage.delete_history_item(id);
                self.refresh_open_internal_pages("history");
                self.refresh_open_internal_pages("newtab");
                if self.popup_kind == Some(PopupKind::Omnibox) {
                    let q = self.omnibox_last_query.clone();
                    let (suggestions, _completion) =
                        self.build_omnibox_suggestions_with_completion(&q);
                    self.omnibox_selected = self
                        .omnibox_selected
                        .filter(|&idx| idx < suggestions.len());
                    self.omnibox_suggestions = suggestions.clone();
                    if let Some(wv) = &self.popup_wv {
                        if let Ok(json) = serde_json::to_string(&HostEvent::OmniboxSuggestions {
                            items: suggestions,
                            selected: self.omnibox_selected,
                            query: q,
                            popup_width: Some(self.omnibox_popup_width),
                        }) {
                            post_json(wv, &json);
                        }
                    }
                }
            }
            UiCommand::ClearHistory => {
                let _ = self.storage.clear_history();
                self.refresh_open_internal_pages("history");
                self.refresh_open_internal_pages("newtab");
                self.send_toast(
                    self.tr("Đã xóa toàn bộ lịch sử duyệt web", "Cleared all browsing history"),
                    "info",
                );
            }
            _ => unreachable!(),
        }
    }

    fn cmd_save_settings(&mut self, mut settings: BrowserSettings) {
        let prev_adblock = self.settings.adblock_enabled;
        let prev_block_trackers = self.settings.block_trackers;
        let prev_cosmetic = self.settings.cosmetic_filtering;
        let prev_cookie_banners = self.settings.block_cookie_banners;
        let prev_auto_hide = self.settings.auto_hide_top_bar;
        let prev_lang = self.settings.language.clone();
        let prev_theme = self.settings.theme.clone();
        let prev_accent = self.settings.accent_color.clone();
        let prev_wallpaper = self.settings.newtab_wallpaper.clone();
        let prev_doh_mode = self.settings.doh_mode.clone();
        let prev_doh_provider = self.settings.doh_provider.clone();
        let prev_doh_custom = self.settings.doh_custom_url.clone();
        let prev_webrtc = self.settings.webrtc_ip_protection;
        let prev_tp = self.settings.tracking_prevention.clone();
        let prev_gpc = self.settings.gpc_enabled;
        let prev_fp = self.settings.anti_fingerprint.clone();
        let prev_autofill = self.settings.autofill_enabled;
        let prev_pw_save = self.settings.password_autosave_enabled;
        let prev_auto_update_app = self.settings.auto_update_app;
        let prev_hover_pip = self.settings.hover_miniplayer_btn;
        let prev_popup_blocker = self.settings.popup_blocker_enabled;

        // Preserve persisted window geometry and runtime-managed state, and sanitize custom search template
        settings.window_x = self.settings.window_x;
        settings.window_y = self.settings.window_y;
        settings.window_w = self.settings.window_w;
        settings.window_h = self.settings.window_h;
        settings.window_maximized = self.settings.window_maximized;
        settings.sidebar_collapsed = self.settings.sidebar_collapsed;
        settings.active_workspace_id = self.settings.active_workspace_id.clone();
        settings.last_sync_at = self.settings.last_sync_at;
        settings.newtab_wallpaper_file = self.settings.newtab_wallpaper_file.clone();
        settings.newtab_wallpaper_rev = self.settings.newtab_wallpaper_rev;
        if settings.newtab_wallpaper == "custom" && settings.newtab_wallpaper_file.is_empty() {
            settings.newtab_wallpaper = "none".to_string();
        }
        if !settings.custom_search_url.trim().is_empty() {
            settings.custom_search_url =
                sanitize_custom_search_url(&settings.custom_search_url).unwrap_or_default();
        }
        self.settings = settings;
        let _ = self.storage.save_settings(&self.settings);

        {
            let mut sec = self.security_state.write().unwrap_or_else(|e| e.into_inner());
            sec.update_from_settings(&self.settings);
        }
        self.gpc_enabled_flag
            .store(self.settings.gpc_enabled, Ordering::Relaxed);

        let doh_changed = prev_doh_mode != self.settings.doh_mode
            || prev_doh_provider != self.settings.doh_provider
            || prev_doh_custom != self.settings.doh_custom_url;
        let tp_flag_changed = (prev_tp == "off") != (self.settings.tracking_prevention == "off");
        if doh_changed || prev_webrtc != self.settings.webrtc_ip_protection || tp_flag_changed {
            let _ = crate::security::apply_doh_to_local_state(
                &self.data_dir.join("profile"),
                &self.settings.doh_mode,
                &self.settings.doh_provider,
                &self.settings.doh_custom_url,
            );
            self.restart_required = true;
        }
        if prev_tp != self.settings.tracking_prevention {
            apply_tracking_prevention(&self.shell_wv, &self.settings.tracking_prevention);
        }
        if prev_gpc != self.settings.gpc_enabled || prev_fp != self.settings.anti_fingerprint {
            self.sync_privacy_scripts();
        }
        if prev_autofill != self.settings.autofill_enabled
            || prev_pw_save != self.settings.password_autosave_enabled
        {
            self.sync_tab_security_settings();
            self.sync_password_autofill_all_tabs();
        }
        if prev_hover_pip != self.settings.hover_miniplayer_btn {
            for t in &self.tabs {
                if let Some(wv) = &t.webview {
                    let js = build_hover_pip_toggle_script(
                        &t.internal_sym_key,
                        self.settings.hover_miniplayer_btn,
                    );
                    execute_script(wv, &js);
                }
            }
        }
        if prev_popup_blocker != self.settings.popup_blocker_enabled {
            let allowed_hosts = self
                .security_state
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .popup_allowed_hosts
                .clone();
            for t in &self.tabs {
                if let Some(wv) = &t.webview {
                    let host = extract_host(&t.url);
                    let enabled =
                        self.settings.popup_blocker_enabled && !allowed_hosts.contains(&host);
                    let msg = serde_json::json!({
                        "__feroxHostPopupGuard": true,
                        "ferox_host_token": t.host_msg_token.as_ref(),
                        "enabled": enabled,
                    });
                    if let Ok(json) = serde_json::to_string(&msg) {
                        post_json(wv, &json);
                    }
                }
            }
        }

        if prev_adblock != self.settings.adblock_enabled
            || prev_cosmetic != self.settings.cosmetic_filtering
        {
            self.adblock_enabled_flag
                .store(self.settings.adblock_enabled, Ordering::Relaxed);
            let mut ab = self.adblock.write().unwrap_or_else(|e| e.into_inner());
            ab.set_enabled(self.settings.adblock_enabled);
            ab.set_cosmetic_enabled(self.settings.cosmetic_filtering);
            drop(ab);
            self.sync_youtube_adblock_scripts();
        }

        let mut need_ab_rebuild = false;
        if prev_cookie_banners != self.settings.block_cookie_banners {
            let pref = self
                .adblock
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .set_list_enabled_no_rebuild("easylist_cookie", self.settings.block_cookie_banners);
            if let Some(p) = pref {
                let _ = self.storage.save_filter_list_pref(&p);
            }
            need_ab_rebuild = true;
        }
        if prev_block_trackers != self.settings.block_trackers {
            let pref = self
                .adblock
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .set_list_enabled_no_rebuild("easyprivacy", self.settings.block_trackers);
            if let Some(p) = pref {
                let _ = self.storage.save_filter_list_pref(&p);
            }
            need_ab_rebuild = true;
        }
        if need_ab_rebuild {
            self.spawn_adblock_rebuild();
        }

        if prev_auto_hide != self.settings.auto_hide_top_bar {
            self.hide_floating_top_chrome_immediately();
        }

        if self.settings.tab_sleep_minutes == 0 {
            for t in &self.tabs {
                t.set_low_memory_cached(false);
                if let Some(wv) = &t.webview {
                    ensure_webview_resumed(wv);
                }
            }
        }
        if self.settings.memory_limit_mb > 0 {
            self.enforce_memory_ceiling();
        }

        if prev_auto_update_app != self.settings.auto_update_app {
            if self.settings.auto_update_app {
                self.window.start_auto_update_timer(8_000);
            } else {
                self.window.stop_auto_update_timer();
            }
        }

        if prev_theme != self.settings.theme {
            self.window.set_window_theme(self.settings.theme == "light");
        }
        self.sync_auxiliary_theme();

        self.update_layout();
        self.mark_shell_dirty();
        if prev_lang != self.settings.language
            || prev_theme != self.settings.theme
            || prev_accent != self.settings.accent_color
        {
            if prev_lang != self.settings.language || prev_theme != self.settings.theme {
                self.sync_password_autofill_all_tabs();
            }
            for page in INTERNAL_PAGES.iter().filter(|p| p.in_omnibox).map(|p| p.slug) {
                self.refresh_open_internal_pages(page);
            }
            self.refresh_open_internal_pages("blocked");
            self.refresh_open_internal_pages("error");
        } else {
            if prev_wallpaper != self.settings.newtab_wallpaper {
                self.refresh_open_internal_pages("newtab");
            }
            self.refresh_open_internal_pages("settings");
        }
        self.send_toast(self.tr("Đã lưu cài đặt", "Settings saved"), "success");
    }

    fn cmd_workspaces_and_split(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::SwitchWorkspace { id } => {
                self.close_popup();
                self.switch_workspace(&id);
            }
            UiCommand::CreateWorkspace {
                name,
                icon,
                color,
                isolated,
            } => {
                self.create_workspace(&name, &icon, &color, isolated);
                self.refresh_popup_if_open();
            }
            UiCommand::DeleteWorkspace { id } => {
                self.delete_workspace(&id);
                self.refresh_popup_if_open();
            }
            UiCommand::MoveTabToWorkspace {
                tab_id,
                workspace_id,
            } => {
                self.close_popup();
                self.move_tab_to_workspace(tab_id, &workspace_id);
            }
            UiCommand::CopyCleanUrl { tab_id } => {
                self.close_popup();
                self.copy_clean_url(tab_id);
            }
            UiCommand::CopyMarkdownLink { tab_id } => {
                self.close_popup();
                self.copy_markdown_link(tab_id);
            }
            UiCommand::ToggleSplitView => {
                self.close_popup();
                self.toggle_split_view();
            }
            UiCommand::SplitWithTab { tab_id } => {
                self.close_popup();
                self.split_with_tab(tab_id);
            }
            UiCommand::SwapSplitPanes => {
                self.close_popup();
                self.swap_split_panes();
            }
            UiCommand::ResetSplitRatio => {
                self.close_popup();
                self.split_ratio = 0.5;
                if self.active_split_pair().is_some() {
                    self.update_layout();
                }
            }
            UiCommand::CloseSplitView => {
                self.close_popup();
                self.close_split_view();
            }
            UiCommand::OpenCommandPalette => self.open_command_palette(),
            UiCommand::PaletteAction { action } => {
                self.close_popup();
                self.handle_palette_action(&action);
            }
            _ => unreachable!(),
        }
    }

    fn cmd_privacy_and_security(&mut self, source_tag: &'static str, cmd: UiCommand) {
        match cmd {
            UiCommand::SetSitePermission {
                origin,
                kind,
                state,
            } => {
                let clean_origin = origin.trim().to_ascii_lowercase();
                let clean_kind = kind.trim().to_ascii_lowercase();
                let _ = self
                    .storage
                    .set_site_permission(&clean_origin, &clean_kind, &state);
                {
                    let mut guard = self
                        .site_permissions
                        .write()
                        .unwrap_or_else(|e| e.into_inner());
                    if state == "allow" || state == "deny" {
                        guard.insert((clean_origin, clean_kind), state);
                    } else {
                        guard.remove(&(clean_origin, clean_kind));
                    }
                }
                self.mark_shell_dirty();
                self.refresh_popup_if_open();
            }
            UiCommand::ClearBrowsingData {
                history,
                downloads,
                cookies,
                cache,
                site_data,
            } => {
                if history || site_data {
                    let _ = self.storage.clear_favicons();
                    self.favicon_cache.clear();
                    self.shell_dirty_favicons = true;
                }
                if history {
                    let _ = self.storage.clear_history();
                    self.refresh_open_internal_pages("history");
                }
                if downloads {
                    self.clear_downloads_list();
                    self.refresh_open_internal_pages("downloads");
                }
                if cookies || cache || site_data {
                    if let Some(p7) = &self.profile7 {
                        clear_browsing_data(p7, cookies, cache, site_data, self.tx.clone());
                    } else {
                        self.send_toast(
                            self.tr("Đã xóa dữ liệu đã chọn", "Cleared selected data"),
                            "success",
                        );
                    }
                } else {
                    self.send_toast(
                        self.tr("Đã xóa dữ liệu đã chọn", "Cleared selected data"),
                        "success",
                    );
                }
            }
            UiCommand::BypassSecurityWarning { kind, url, host } => {
                let trimmed_url = url.trim();
                let scheme_ok = if kind == "https" {
                    trimmed_url
                        .get(..7)
                        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
                } else {
                    is_http_url(trimmed_url)
                };
                if !scheme_ok {
                    return;
                }
                let target_host = extract_host(trimmed_url);
                if target_host.is_empty() {
                    return;
                }
                let _ = host;
                {
                    let mut sec = self.security_state.write().unwrap_or_else(|e| e.into_inner());
                    match kind.as_str() {
                        "https" => {
                            sec.https_exceptions.insert(target_host);
                        }
                        "cert" => {
                            sec.cert_bypass_hosts.insert(target_host);
                        }
                        _ => {
                            sec.threat_bypass_hosts.insert(target_host);
                        }
                    }
                }
                self.navigate_active_tab(trimmed_url);
            }
            UiCommand::ApproveDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    download_resume(op);
                }
                let is_priv = self.private_download_ids.contains(&id);
                if let Some(item) = self.downloads.iter_mut().find(|d| d.id == id) {
                    item.state = "in_progress".to_string();
                    item.can_resume = true;
                    if !is_priv {
                        let _ = self.storage.upsert_download(item);
                    }
                }
                self.shell_dirty_downloads = true;
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("downloads");
                self.refresh_popup_if_open();
            }
            UiCommand::OpenBlockedPopup { url, allow_host } => {
                if let Some(h) = allow_host {
                    let clean = h.trim().to_ascii_lowercase();
                    if !clean.is_empty() {
                        self.security_state
                            .write()
                            .unwrap_or_else(|e| e.into_inner())
                            .popup_allowed_hosts
                            .insert(clean.clone());
                        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                            if extract_host(&t.url) == clean {
                                if let Some(wv) = &t.webview {
                                    let msg = serde_json::json!({
                                        "__feroxHostPopupGuard": true,
                                        "ferox_host_token": t.host_msg_token.as_ref(),
                                        "enabled": false,
                                    });
                                    if let Ok(json) = serde_json::to_string(&msg) {
                                        post_json(wv, &json);
                                    }
                                }
                            }
                        }
                    }
                }
                let mut active_is_priv = false;
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
                    t.blocked_popups.retain(|u| u != &url);
                    active_is_priv = t.is_private;
                }
                self.close_popup();
                if !url.is_empty() {
                    self.create_tab(&url, active_is_priv, true, false);
                }
                self.mark_shell_dirty();
            }
            UiCommand::ToggleSiteJs { origin, enabled } => {
                let clean_origin = origin.trim().to_ascii_lowercase();
                if !clean_origin.is_empty() {
                    let state_str = if enabled { "allow" } else { "deny" };
                    let _ = self
                        .storage
                        .set_site_permission(&clean_origin, "javascript", state_str);
                    {
                        let mut guard = self
                            .site_permissions
                            .write()
                            .unwrap_or_else(|e| e.into_inner());
                        if enabled {
                            guard.remove(&(clean_origin.clone(), "javascript".to_string()));
                        } else {
                            guard.insert((clean_origin, "javascript".to_string()), "deny".to_string());
                        }
                    }
                    self.sync_tab_security_settings();
                    self.reload_active_tab();
                    self.mark_shell_dirty();
                    self.refresh_popup_if_open();
                }
            }
            UiCommand::ClearSiteData { origin, host } => {
                let clean_host = host.trim().to_ascii_lowercase();
                if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                    if let Some(wv) = &t.webview {
                        if !clean_host.is_empty() {
                            clear_site_cookies(wv, &clean_host, self.tx.clone());
                        }
                        if !origin.trim().is_empty() {
                            clear_origin_storage_cdp(wv, origin.trim());
                        }
                    }
                }
                self.send_toast(
                    self.tr(
                        "Đã xóa toàn bộ cookie & dữ liệu trang này",
                        "Cleared cookies & site storage",
                    ),
                    "success",
                );
            }
            UiCommand::BurnSession => {
                self.close_popup();
                self.burn_session();
            }
            UiCommand::SetPinLock {
                current_pin,
                new_pin,
            } => {
                let clean_new = new_pin.trim();
                let new_len = clean_new.chars().count();
                if !(4..=64).contains(&new_len) {
                    self.send_toast(
                        self.tr("Mã PIN phải từ 4 đến 64 ký tự", "PIN must be 4 to 64 characters"),
                        "error",
                    );
                } else if let Some(ref existing) = self.pin_hash.clone() {
                    if let Some(msg) = self.check_pin_lockout_message() {
                        self.send_toast(&msg, "error");
                        return;
                    }
                    let cur = current_pin.trim();
                    if !verify_pin(cur, existing) {
                        let msg = self.record_pin_failure();
                        self.send_toast(&msg, "error");
                    } else {
                        self.pin_failed_attempts = 0;
                        self.pin_locked_until = None;
                        match self.vault.prepare_change_pin(&self.storage, cur, clean_new) {
                            Ok((rec, created_tpm_key)) => {
                                self.commit_pin_and_vault(
                                    Some(clean_new),
                                    rec,
                                    created_tpm_key,
                                    "Đã đổi mã PIN khóa",
                                    "PIN updated",
                                );
                            }
                            Err(err) => self.send_toast(&err, "error"),
                        }
                    }
                } else if !self.vault.is_unlocked() {
                    self.send_toast(
                        self.tr(
                            "Kho mật khẩu đang khóa — không thể đặt mã PIN mới",
                            "Password vault is locked — cannot set a new PIN",
                        ),
                        "error",
                    );
                } else {
                    match self.vault.prepare_enable_pin(clean_new) {
                        Ok((rec, created_tpm_key)) => {
                            self.commit_pin_and_vault(
                                Some(clean_new),
                                rec,
                                created_tpm_key,
                                "Đã bật khóa PIN và mã hóa kho mật khẩu",
                                "PIN lock and encrypted vault protection enabled",
                            );
                        }
                        Err(err) => self.send_toast(&err, "error"),
                    }
                }
            }
            UiCommand::RemovePinLock { current_pin } => {
                if let Some(ref existing) = self.pin_hash.clone() {
                    if let Some(msg) = self.check_pin_lockout_message() {
                        self.send_toast(&msg, "error");
                        return;
                    }
                    let cur = current_pin.trim();
                    if !verify_pin(cur, existing) {
                        let msg = self.record_pin_failure();
                        self.send_toast(&msg, "error");
                    } else {
                        self.pin_failed_attempts = 0;
                        self.pin_locked_until = None;
                        match self.vault.prepare_remove_pin(&self.storage, cur) {
                            Ok((rec, created_tpm_key)) => {
                                if self.commit_pin_and_vault(
                                    None,
                                    rec,
                                    created_tpm_key,
                                    "Đã gỡ khóa PIN",
                                    "PIN lock removed",
                                ) {
                                    self.settings.pin_lock_on_startup = false;
                                    let _ = self.storage.save_settings(&self.settings);
                                    self.sync_password_autofill_all_tabs();
                                }
                            }
                            Err(err) => self.send_toast(&err, "error"),
                        }
                    }
                }
            }
            UiCommand::LockBrowser => {
                self.dismiss_all_pending_dialogs();
                self.close_popup();
                self.request_lock_browser();
            }
            UiCommand::LockVault => {
                self.lock_vault_only();
                self.send_toast(
                    self.tr("Đã khóa kho mật khẩu", "Password vault locked"),
                    "info",
                );
            }
            UiCommand::UnlockVault { pin } => {
                if let Some(msg) = self.check_pin_lockout_message() {
                    self.send_vault_unlock_result(false, msg);
                    return;
                }
                let clean_pin = pin.trim();
                let hash_ok = self
                    .pin_hash
                    .as_deref()
                    .map(|h| verify_pin(clean_pin, h))
                    .unwrap_or(true);
                if hash_ok {
                    if self.pin_hash.as_deref().is_some_and(pin_hash_needs_upgrade) {
                        let upgraded = hash_pin(clean_pin, &generate_salt());
                        if self.storage.set_pin_hash(Some(&upgraded)).is_ok() {
                            self.pin_hash = Some(upgraded);
                        }
                    }
                    match self.unlock_vault_with_pin(clean_pin) {
                        Ok(()) => {
                            self.pin_failed_attempts = 0;
                            self.pin_locked_until = None;
                            self.send_vault_unlock_result(true, String::new());
                            self.send_toast(
                                self.tr("Đã mở khóa kho mật khẩu", "Password vault unlocked"),
                                "success",
                            );
                        }
                        Err(err) => {
                            let lockout_msg = self.record_pin_failure();
                            let msg = if self.pin_locked_until.is_some() {
                                lockout_msg
                            } else {
                                err
                            };
                            self.send_vault_unlock_result(false, msg);
                        }
                    }
                } else {
                    let msg = self.record_pin_failure();
                    self.send_vault_unlock_result(false, msg);
                }
            }
            UiCommand::RespondPermissionPrompt {
                id,
                allow,
                remember,
            } => {
                let mut found_idx = None;
                for (i, p) in self.pending_permission_prompts.iter().enumerate() {
                    if p.id == id {
                        found_idx = Some(i);
                        break;
                    }
                }
                if let Some(idx) = found_idx {
                    if let Some(prompt) = self.pending_permission_prompts.remove(idx) {
                        if remember && !prompt.is_private && !prompt.origin.is_empty() {
                            let state_str = if allow { "allow" } else { "deny" };
                            let _ = self.storage.set_site_permission(
                                &prompt.origin,
                                &prompt.kind,
                                state_str,
                            );
                            self.site_permissions
                                .write()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert((prompt.origin, prompt.kind), state_str.to_string());
                        }
                        unsafe {
                            let _ = prompt.args.SetState(if allow {
                                COREWEBVIEW2_PERMISSION_STATE_ALLOW
                            } else {
                                COREWEBVIEW2_PERMISSION_STATE_DENY
                            });
                            let _ = prompt.deferral.Complete();
                        }
                    }
                }
                if self.popup_kind == Some(PopupKind::PermissionPrompt) {
                    self.close_popup_with_opts(false, true);
                } else {
                    self.show_next_pending_dialog();
                }
                self.mark_shell_dirty();
            }
            UiCommand::RespondScriptDialog {
                id,
                accepted,
                result_text,
            } => {
                let mut found_idx = None;
                for (i, d) in self.pending_script_dialogs.iter().enumerate() {
                    if d.id == id {
                        found_idx = Some(i);
                        break;
                    }
                }
                if let Some(idx) = found_idx {
                    if let Some(dlg) = self.pending_script_dialogs.remove(idx) {
                        unsafe {
                            if accepted {
                                if dlg.kind == "prompt" {
                                    let text_w = HSTRING::from(result_text);
                                    let _ = dlg.args.SetResultText(PCWSTR(text_w.as_ptr()));
                                }
                                let _ = dlg.args.Accept();
                            }
                            let _ = dlg.deferral.Complete();
                        }
                    }
                }
                if self.popup_kind == Some(PopupKind::ScriptDialog) {
                    self.close_popup_with_opts(false, true);
                } else {
                    self.show_next_pending_dialog();
                }
            }
            UiCommand::UnlockBrowser { pin } => {
                if let Some(msg) = self.check_pin_lockout_message() {
                    self.send_chrome_event(&HostEvent::UnlockResult { ok: false, message: msg });
                    return;
                }
                let ok = self
                    .pin_hash
                    .as_deref()
                    .map(|h| verify_pin(pin.trim(), h))
                    .unwrap_or(true);
                if ok {
                    if self
                        .pin_hash
                        .as_deref()
                        .is_some_and(pin_hash_needs_upgrade)
                    {
                        let upgraded = hash_pin(pin.trim(), &generate_salt());
                        if self.storage.set_pin_hash(Some(&upgraded)).is_ok() {
                            self.pin_hash = Some(upgraded);
                        }
                    }
                    if let Err(err) = self.unlock_vault_with_pin(pin.trim()) {
                        let msg = if self.is_en() {
                            format!("Browser unlocked, but password vault could not be unlocked: {}", err)
                        } else {
                            format!("Đã mở khóa trình duyệt, nhưng không giải mã được kho mật khẩu: {}", err)
                        };
                        self.send_toast(&msg, "error");
                    }
                    self.unlock_browser();
                    self.send_chrome_event(&HostEvent::UnlockResult {
                        ok: true,
                        message: String::new(),
                    });
                } else {
                    let msg = self.record_pin_failure();
                    self.send_chrome_event(&HostEvent::UnlockResult { ok: false, message: msg });
                }
            }
            UiCommand::SavePassword {
                origin,
                username,
                password,
            } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let Some(norm_origin) = normalize_password_origin(&origin) else {
                    self.send_toast(
                        self.tr("URL trang web không hợp lệ", "Invalid website URL"),
                        "error",
                    );
                    return;
                };
                if password.is_empty() {
                    self.send_toast(
                        self.tr("Mật khẩu không được để trống", "Password cannot be empty"),
                        "error",
                    );
                    return;
                }
                let clean_user = username.trim();
                match self
                    .vault
                    .encrypt_password(&norm_origin, clean_user, &password)
                    .and_then(|enc| {
                        self.storage
                            .upsert_saved_password(&norm_origin, clean_user, &enc)
                            .map_err(|e| e.to_string())
                    }) {
                    Ok(()) => {
                        self.refresh_saved_passwords_cache();
                        self.mark_shell_dirty();
                        self.sync_password_autofill_all_tabs();
                        self.refresh_open_internal_pages("passwords");
                        self.send_toast(self.tr("Đã lưu mật khẩu", "Password saved"), "success");
                    }
                    Err(_) => {
                        self.send_toast(
                            self.tr("Không thể mã hóa và lưu mật khẩu", "Failed to encrypt and save password"),
                            "error",
                        );
                    }
                }
            }
            UiCommand::UpdatePassword {
                id,
                origin,
                username,
                password,
            } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let Some(norm_origin) = normalize_password_origin(&origin) else {
                    self.send_toast(
                        self.tr("URL trang web không hợp lệ", "Invalid website URL"),
                        "error",
                    );
                    return;
                };
                if password.is_empty() {
                    self.send_toast(
                        self.tr("Mật khẩu không được để trống", "Password cannot be empty"),
                        "error",
                    );
                    return;
                }
                let clean_user = username.trim();
                match self
                    .vault
                    .encrypt_password(&norm_origin, clean_user, &password)
                    .and_then(|enc| {
                        self.storage
                            .update_saved_password(id, &norm_origin, clean_user, &enc)
                            .map_err(|e| e.to_string())
                    }) {
                    Ok(()) => {
                        self.refresh_saved_passwords_cache();
                        self.mark_shell_dirty();
                        self.sync_password_autofill_all_tabs();
                        self.refresh_open_internal_pages("passwords");
                        self.send_toast(self.tr("Đã cập nhật mật khẩu", "Password updated"), "success");
                    }
                    Err(_) => {
                        self.send_toast(
                            self.tr("Không thể cập nhật mật khẩu", "Failed to update password"),
                            "error",
                        );
                    }
                }
            }
            UiCommand::DeletePassword { id } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let _ = self.storage.delete_saved_password(id);
                self.refresh_saved_passwords_cache();
                self.mark_shell_dirty();
                self.sync_password_autofill_all_tabs();
                self.refresh_open_internal_pages("passwords");
                self.send_toast(self.tr("Đã xóa mật khẩu đã lưu", "Deleted saved password"), "info");
            }
            UiCommand::RevealSavedPassword { id, purpose } => {
                if source_tag != "tab" || !self.require_vault_unlocked() {
                    return;
                }
                if let Some(item) = self.storage.get_saved_password_by_id(id) {
                    if let Ok(pw) =
                        self.vault
                            .decrypt_password(&item.origin, &item.username, &item.password_enc)
                    {
                        let ev = HostEvent::PasswordRevealed {
                            id,
                            password: pw,
                            purpose,
                        };
                        if let Ok(json) = serde_json::to_string(&ev) {
                            for tab in &self.tabs {
                                if internal_page_name(&tab.url).as_deref() == Some("passwords") {
                                    if let Some(wv) = &tab.webview {
                                        post_json(wv, &json);
                                    }
                                }
                            }
                        }
                    } else {
                        self.send_toast(
                            self.tr("Không thể giải mã mật khẩu", "Failed to decrypt password"),
                            "error",
                        );
                    }
                }
            }
            UiCommand::CopySavedPassword { id } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                if let Some(item) = self.storage.get_saved_password_by_id(id) {
                    if let Ok(pw) =
                        self.vault
                            .decrypt_password(&item.origin, &item.username, &item.password_enc)
                    {
                        if copy_text_to_clipboard(self.window.hwnd_main, &pw) {
                            self.clipboard_clear_seq = self.clipboard_clear_seq.wrapping_add(1);
                            let seq = self.clipboard_clear_seq;
                            self.clipboard_clear_secret = Some((seq, pw));
                            let tx = self.bg_tx.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_secs(30));
                                tx.emit(BgEvent::ClearPasswordClipboard(seq));
                            });
                            self.send_toast(
                                self.tr(
                                    "Đã chép mật khẩu vào bộ nhớ tạm (tự xóa sau 30 giây)",
                                    "Copied password to clipboard (auto-clears in 30s)",
                                ),
                                "success",
                            );
                        }
                    } else {
                        self.send_toast(
                            self.tr("Không thể giải mã mật khẩu", "Failed to decrypt password"),
                            "error",
                        );
                    }
                }
            }
            UiCommand::FillSavedPassword { id } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let Some(item) = self.storage.get_saved_password_by_id(id) else {
                    return;
                };
                let Ok(pw) =
                    self.vault
                        .decrypt_password(&item.origin, &item.username, &item.password_enc)
                else {
                    self.send_toast(
                        self.tr("Không thể giải mã mật khẩu", "Failed to decrypt password"),
                        "error",
                    );
                    return;
                };
                let mut filled = false;
                if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                    if let Some(wv) = tab.webview.as_ref().filter(|_| !tab.is_private) {
                        // Check the document on screen, not `tab.url`, which can be pending.
                        let tab_origin = url_origin(&get_source_url(wv));
                        if crate::security::can_autofill_origin(&tab_origin, &item.origin) {
                            let script = build_fill_password_script(
                                &tab.internal_sym_key,
                                &tab_origin,
                                &item.username,
                                &pw,
                                false,
                            );
                            execute_script(wv, &script);
                            filled = true;
                        }
                    }
                }
                self.close_popup();
                if filled {
                    self.send_toast(
                        self.tr("Đã điền thông tin đăng nhập", "Filled login credentials"),
                        "success",
                    );
                } else {
                    self.send_toast(
                        self.tr(
                            "Không khớp tên miền trang hiện tại để tự động điền",
                            "Current site origin does not match saved credential",
                        ),
                        "error",
                    );
                }
            }
            UiCommand::ConfirmPendingPasswordSave { save } => {
                let pending = self.pending_password_save.take();
                self.close_popup();
                if save {
                    if !self.require_vault_unlocked() {
                        return;
                    }
                    if let Some(p) = pending {
                        match self
                            .vault
                            .encrypt_password(&p.origin, &p.username, &p.password)
                            .and_then(|enc| {
                                self.storage
                                    .upsert_saved_password(&p.origin, &p.username, &enc)
                                    .map_err(|e| e.to_string())
                            }) {
                            Ok(()) => {
                                self.refresh_saved_passwords_cache();
                                self.sync_password_autofill_all_tabs();
                                self.refresh_open_internal_pages("passwords");
                                self.send_toast(
                                    if p.is_update {
                                        self.tr("Đã cập nhật mật khẩu đã lưu", "Updated saved password")
                                    } else {
                                        self.tr("Đã lưu mật khẩu cho trang web này", "Saved password for this site")
                                    },
                                    "success",
                                );
                            }
                            Err(_) => {
                                self.send_toast(
                                    self.tr("Không thể mã hóa và lưu mật khẩu", "Failed to encrypt password"),
                                    "error",
                                );
                            }
                        }
                    }
                }
                self.mark_shell_dirty();
            }
            UiCommand::ExportPasswordsEncrypted { passphrase } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                if passphrase.chars().count() < 6 {
                    self.send_toast(
                        self.tr(
                            "Mật khẩu bảo vệ phải có ít nhất 6 ký tự",
                            "Vault passphrase must be at least 6 characters",
                        ),
                        "error",
                    );
                    return;
                }
                let records: Vec<PortablePasswordRecord> = self
                    .storage
                    .list_saved_passwords()
                    .into_iter()
                    .filter_map(|p| {
                        let password = self
                            .vault
                            .decrypt_password(&p.origin, &p.username, &p.password_enc)
                            .ok()?;
                        Some(PortablePasswordRecord {
                            origin: p.origin,
                            username: p.username,
                            password,
                            updated_at: p.updated_at,
                        })
                    })
                    .collect();
                let Some(dest) = self.window.pick_password_vault_save() else {
                    return;
                };
                let count = records.len();
                match serde_json::to_vec(&records)
                    .map_err(|e| e.to_string())
                    .and_then(|json| encrypt_vault_payload(&json, &passphrase))
                    .and_then(|enc| write_atomic(&dest, enc.as_bytes()).map_err(|e| e.to_string()))
                {
                    Ok(()) => {
                        show_in_explorer(&dest.to_string_lossy());
                        let msg = if self.is_en() {
                            format!("Exported encrypted vault ({} password(s))", count)
                        } else {
                            format!("Đã sao lưu mã hóa {} mật khẩu", count)
                        };
                        self.send_toast(&msg, "success");
                    }
                    Err(err) => self.send_toast(&err, "error"),
                }
            }
            UiCommand::ImportPasswordsEncrypted { passphrase } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                if passphrase.is_empty() {
                    self.send_toast(
                        self.tr("Hãy nhập mật khẩu giải mã tệp sao lưu", "Enter backup passphrase"),
                        "error",
                    );
                    return;
                }
                let Some(src) = self.window.pick_password_vault_open() else {
                    return;
                };
                let Ok(raw) = std::fs::read_to_string(&src) else {
                    self.send_toast(
                        self.tr("Không đọc được tệp sao lưu", "Failed to read backup file"),
                        "error",
                    );
                    return;
                };
                let records: Vec<PortablePasswordRecord> = match decrypt_vault_payload(&raw, &passphrase)
                    .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
                {
                    Ok(v) => v,
                    Err(err) => {
                        self.send_toast(&err, "error");
                        return;
                    }
                };
                let mut imported = 0usize;
                for rec in records {
                    let Some(origin) = normalize_password_origin(&rec.origin) else {
                        continue;
                    };
                    if rec.password.is_empty() {
                        continue;
                    }
                    let clean_user = rec.username.trim();
                    if let Ok(enc) = self
                        .vault
                        .encrypt_password(&origin, clean_user, &rec.password)
                    {
                        if self
                            .storage
                            .upsert_saved_password_with_timestamp(
                                &origin,
                                clean_user,
                                &enc,
                                rec.updated_at,
                            )
                            .is_ok()
                        {
                            imported += 1;
                        }
                    }
                }
                self.refresh_saved_passwords_cache();
                self.mark_shell_dirty();
                self.sync_password_autofill_all_tabs();
                self.refresh_open_internal_pages("passwords");
                let msg = if self.is_en() {
                    format!("Restored {} password(s) from encrypted vault", imported)
                } else {
                    format!("Đã khôi phục {} mật khẩu từ bản sao lưu", imported)
                };
                self.send_toast(&msg, "success");
            }
            UiCommand::ImportPasswordsCsv => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let Some(src) = self.window.pick_passwords_csv_open() else {
                    return;
                };
                let Ok(raw) = std::fs::read_to_string(&src) else {
                    self.send_toast(
                        self.tr("Không đọc được tệp mật khẩu đã chọn", "Failed to read selected password file"),
                        "error",
                    );
                    return;
                };
                let parsed = parse_passwords_universal(&raw);
                if parsed.is_empty() {
                    self.send_toast(
                        self.tr(
                            "Không tìm thấy mật khẩu hợp lệ trong tệp CSV/JSON",
                            "No valid password entries found in CSV/JSON export",
                        ),
                        "error",
                    );
                    return;
                }
                let mut imported = 0usize;
                for rec in parsed {
                    let clean_user = rec.username.trim();
                    if let Ok(enc) = self
                        .vault
                        .encrypt_password(&rec.origin, clean_user, &rec.password)
                    {
                        let ok = if rec.updated_at > 0 {
                            self.storage
                                .upsert_saved_password_with_timestamp(
                                    &rec.origin,
                                    clean_user,
                                    &enc,
                                    rec.updated_at,
                                )
                                .is_ok()
                        } else {
                            self.storage
                                .upsert_saved_password(&rec.origin, clean_user, &enc)
                                .is_ok()
                        };
                        if ok {
                            imported += 1;
                        }
                    }
                }
                self.refresh_saved_passwords_cache();
                self.mark_shell_dirty();
                self.sync_password_autofill_all_tabs();
                self.refresh_open_internal_pages("passwords");
                let msg = if self.is_en() {
                    format!("Imported {} password(s) from browser export", imported)
                } else {
                    format!("Đã nhập {} mật khẩu từ tệp trình duyệt", imported)
                };
                self.send_toast(&msg, "success");
            }
            UiCommand::ExportPasswordsCsv => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let records: Vec<PortablePasswordRecord> = self
                    .storage
                    .list_saved_passwords()
                    .into_iter()
                    .filter_map(|p| {
                        let password = self
                            .vault
                            .decrypt_password(&p.origin, &p.username, &p.password_enc)
                            .ok()?;
                        Some(PortablePasswordRecord {
                            origin: p.origin,
                            username: p.username,
                            password,
                            updated_at: p.updated_at,
                        })
                    })
                    .collect();
                let Some(dest) = self.window.pick_passwords_csv_save() else {
                    return;
                };
                let count = records.len();
                let csv = format_passwords_csv(&records);
                match write_atomic(&dest, csv.as_bytes()) {
                    Ok(()) => {
                        show_in_explorer(&dest.to_string_lossy());
                        let msg = if self.is_en() {
                            format!("Exported {} password(s) to CSV", count)
                        } else {
                            format!("Đã xuất {} mật khẩu ra CSV", count)
                        };
                        self.send_toast(&msg, "success");
                    }
                    Err(err) => self.send_toast(&err.to_string(), "error"),
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_media_panels_and_import(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::ImportBrowserData {
                browser_id,
                bookmarks,
                history,
                permission_granted,
            } => self.import_browser_data(&browser_id, bookmarks, history, permission_granted),
            UiCommand::RescanBrowsers => {
                let count = self.rescan_detected_browsers().len();
                for page in ["settings", "bookmarks", "history"] {
                    self.refresh_open_internal_pages(page);
                }
                let msg = if self.is_en() {
                    format!("Detected {} browser profile(s) on this PC", count)
                } else {
                    format!("Đã quét thấy {} hồ sơ trình duyệt trên máy", count)
                };
                self.send_toast(&msg, "info");
            }
            UiCommand::ImportBookmarksHtml => {
                if let Some(path) = self.window.pick_bookmarks_html_file() {
                    match std::fs::read_to_string(&path) {
                        Ok(raw) => {
                            let items = parse_netscape_bookmarks_html(&raw);
                            let total_found = items.len();
                            let added = self.storage.import_bookmarks_batch(&items).unwrap_or(0);
                            self.refresh_bookmarks_cache();
                            self.mark_shell_dirty();
                            self.refresh_open_internal_pages("bookmarks");
                            let msg = if self.is_en() {
                                format!(
                                    "Imported {} new bookmark(s) from HTML ({} total)",
                                    added, total_found
                                )
                            } else {
                                format!(
                                    "Đã nhập {} dấu trang mới từ HTML (tổng {})",
                                    added, total_found
                                )
                            };
                            self.send_toast(&msg, "success");
                        }
                        Err(err) => {
                            let msg = if self.is_en() {
                                format!("Could not read HTML file: {}", err)
                            } else {
                                format!("Không đọc được tệp HTML: {}", err)
                            };
                            self.send_toast(&msg, "error");
                        }
                    }
                }
            }
            UiCommand::ExportBookmarksHtml => {
                let html = export_netscape_bookmarks_html(&self.bookmarks_cache);
                let dest = default_export_path();
                match std::fs::write(&dest, html) {
                    Ok(()) => {
                        show_in_explorer(&dest.to_string_lossy());
                        let msg = if self.is_en() {
                            format!(
                                "Exported {} bookmark(s) to {}",
                                self.bookmarks_cache.len(),
                                dest.display()
                            )
                        } else {
                            format!(
                                "Đã xuất {} dấu trang ra {}",
                                self.bookmarks_cache.len(),
                                dest.display()
                            )
                        };
                        self.send_toast(&msg, "success");
                    }
                    Err(err) => {
                        let msg = if self.is_en() {
                            format!("Bookmark export failed: {}", err)
                        } else {
                            format!("Xuất dấu trang thất bại: {}", err)
                        };
                        self.send_toast(&msg, "error");
                    }
                }
            }
            UiCommand::RegisterDefaultBrowser => match register_default_browser() {
                Ok(()) => {
                    open_default_apps_settings();
                    self.refresh_open_internal_pages("settings");
                    self.send_toast(
                        self.tr(
                            "Đã đăng ký Ferox Browser — chọn Ferox trong Cài đặt Windows vừa mở",
                            "Registered Ferox Browser — select Ferox in the Windows Settings page that just opened",
                        ),
                        "success",
                    );
                }
                Err(err) => self.send_toast(&err, "error"),
            },
            UiCommand::MediaControl {
                tab_id,
                action,
                value,
            } => self.handle_media_control(tab_id, &action, value),
            UiCommand::CloseMiniplayer { pause, focus_tab } => {
                self.close_popup();
                self.exit_miniplayer(pause, focus_tab);
            }
            UiCommand::ToggleMiniplayer { tab_id } => {
                self.close_popup();
                self.toggle_miniplayer(tab_id);
            }
            UiCommand::ToggleReaderMode => {
                self.close_popup();
                self.toggle_reader_mode();
            }
            UiCommand::CaptureScreenshot { full_page } => {
                self.close_popup();
                self.capture_screenshot(full_page);
            }
            UiCommand::OpenScreenshotsFolder => {
                self.close_popup();
                let dir = self.screenshots_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_shell_path(&dir.to_string_lossy());
            }
            UiCommand::ToggleSidePanel => {
                self.close_popup();
                self.toggle_side_panel();
            }
            UiCommand::OpenSidePanelUrl { url, title } => {
                self.close_popup();
                self.open_side_panel_url(&url, title.as_deref());
            }
            UiCommand::AddWebPanel { title, url } => self.add_web_panel(&title, &url),
            UiCommand::RemoveWebPanel { id, url } => {
                self.remove_web_panel(id.as_deref(), url.as_deref());
            }
            UiCommand::CheckForUpdates => self.start_update_check(false),
            UiCommand::DownloadAndInstallUpdate => self.start_update_download(false),
            UiCommand::ApplyPendingUpdate => self.apply_pending_update(true),
            UiCommand::PickDownloadFolder => {
                if let Some(dir) = self.window.pick_download_folder() {
                    self.settings.download_dir = dir.to_string_lossy().to_string();
                    let _ = self.storage.save_settings(&self.settings);
                    self.security_state
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .update_from_settings(&self.settings);
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("settings");
                    self.send_toast(
                        self.tr("Đã chọn thư mục tải xuống", "Selected download folder"),
                        "success",
                    );
                }
            }
            UiCommand::PickSyncFolder => {
                if let Some(dir) = self.window.pick_sync_folder() {
                    self.settings.sync_folder_path = dir.to_string_lossy().to_string();
                    let _ = self.storage.save_settings(&self.settings);
                    self.mark_shell_dirty();
                    self.refresh_open_internal_pages("settings");
                    self.send_toast(
                        self.tr("Đã chọn thư mục đồng bộ", "Selected sync folder"),
                        "success",
                    );
                }
            }
            UiCommand::SetSyncPassphrase { passphrase } => {
                if !self.require_vault_unlocked() {
                    return;
                }
                let clean = passphrase.trim();
                if clean.chars().count() < 6 {
                    self.send_toast(
                        self.tr(
                            "Mật khẩu đồng bộ phải có ít nhất 6 ký tự",
                            "Sync passphrase must be at least 6 characters",
                        ),
                        "error",
                    );
                    return;
                }
                match self
                    .vault
                    .encrypt_sync_passphrase(clean)
                    .and_then(|enc| {
                        self.storage
                            .set_sync_passphrase_enc(&enc)
                            .map_err(|e| e.to_string())
                    }) {
                    Ok(()) => {
                        self.has_sync_passphrase = true;
                        self.mark_shell_dirty();
                        self.refresh_open_internal_pages("settings");
                        self.send_toast(
                            self.tr("Đã lưu mật khẩu đồng bộ", "Saved sync passphrase"),
                            "success",
                        );
                    }
                    Err(err) => self.send_toast(&err, "error"),
                }
            }
            UiCommand::ClearSyncPassphrase => {
                let _ = self.storage.clear_sync_passphrase_enc();
                self.has_sync_passphrase = false;
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("settings");
                self.send_toast(
                    self.tr("Đã xóa mật khẩu đồng bộ", "Cleared sync passphrase"),
                    "info",
                );
            }
            UiCommand::SyncNow => {
                self.close_popup();
                self.run_sync_now(false);
            }
            UiCommand::SleepAllBackgroundTabs => {
                let count = self.sleep_all_background_tabs();
                self.memory_snapshot = measure_browser_memory(&self.env);
                self.mark_shell_dirty();
                if count > 0 {
                    let msg = if self.is_en() {
                        format!("Put {} background tab(s) to sleep", count)
                    } else {
                        format!("Đã cho {} tab nền ngủ", count)
                    };
                    self.send_toast(&msg, "success");
                } else {
                    self.send_toast(
                        self.tr("Không có tab nền nào để ngủ", "No background tabs to sleep"),
                        "info",
                    );
                }
            }
            UiCommand::RefreshMemoryStats => {
                self.memory_snapshot = measure_browser_memory(&self.env);
                self.mark_shell_dirty();
            }
            UiCommand::PickNewTabWallpaper => {
                if let Some(src) = self.window.pick_wallpaper_image() {
                    match crate::ui_assets::install_custom_wallpaper(&src, &self.data_dir, &self.ui_dir) {
                        Ok(file_name) => {
                            self.settings.newtab_wallpaper = "custom".to_string();
                            self.settings.newtab_wallpaper_file = file_name;
                            self.settings.newtab_wallpaper_rev =
                                self.settings.newtab_wallpaper_rev.wrapping_add(1);
                            let _ = self.storage.save_settings(&self.settings);
                            self.mark_shell_dirty();
                            self.refresh_open_internal_pages("newtab");
                            self.refresh_open_internal_pages("settings");
                            self.send_toast(
                                self.tr(
                                    "Đã cập nhật hình nền Tab mới",
                                    "New Tab wallpaper updated",
                                ),
                                "success",
                            );
                        }
                        Err(err) => self.send_toast(&err, "error"),
                    }
                }
            }
            UiCommand::ClearNewTabWallpaper => {
                self.settings.newtab_wallpaper = "none".to_string();
                self.settings.newtab_wallpaper_file.clear();
                let _ = self.storage.save_settings(&self.settings);
                self.mark_shell_dirty();
                self.refresh_open_internal_pages("newtab");
                self.refresh_open_internal_pages("settings");
                self.send_toast(
                    self.tr("Đã đặt lại hình nền Tab mới", "New Tab wallpaper reset"),
                    "info",
                );
            }
            _ => unreachable!(),
        }
    }

    fn reload_custom_rules_and_rebuild(&mut self) {
        let rules = self.storage.list_custom_rules();
        self.adblock
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .set_custom_rules_no_rebuild(rules);
        self.spawn_adblock_rebuild();
        self.refresh_open_internal_pages("adblock");
    }

    fn require_vault_unlocked(&mut self) -> bool {
        if self.vault.is_unlocked() {
            return true;
        }
        self.send_toast(
            self.tr(
                "Kho mật khẩu đang khóa — hãy mở khóa bằng mã PIN trước",
                "Password vault is locked — unlock with your PIN first",
            ),
            "error",
        );
        false
    }

    fn check_pin_lockout_message(&mut self) -> Option<String> {
        let until = self.pin_locked_until?;
        let now = std::time::Instant::now();
        if now < until {
            let secs = (until - now).as_secs().max(1);
            let msg = if self.is_en() {
                format!("Too many failed attempts. Try again in {}s", secs)
            } else {
                format!("Nhập sai quá nhiều lần. Vui lòng thử lại sau {} giây", secs)
            };
            return Some(msg);
        }
        self.pin_locked_until = None;
        None
    }

    fn record_pin_failure(&mut self) -> String {
        self.pin_failed_attempts = self.pin_failed_attempts.saturating_add(1);
        let lockout_secs = match self.pin_failed_attempts {
            0..=4 => 0,
            5 => 5,
            6 => 15,
            7 => 30,
            _ => 60,
        };
        if lockout_secs > 0 {
            self.pin_locked_until =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(lockout_secs));
        }
        if lockout_secs > 0 {
            if self.is_en() {
                format!("Incorrect PIN. Wait {}s before trying again.", lockout_secs)
            } else {
                format!("Mã PIN không đúng. Chờ {} giây trước khi thử lại.", lockout_secs)
            }
        } else {
            self.tr("Mã PIN không đúng", "Incorrect PIN").to_string()
        }
    }

    fn send_vault_unlock_result(&self, ok: bool, message: String) {
        let ev = HostEvent::VaultUnlockResult { ok, message };
        if let Ok(json) = serde_json::to_string(&ev) {
            for tab in &self.tabs {
                if internal_page_name(&tab.url).as_deref() == Some("passwords") {
                    if let Some(wv) = &tab.webview {
                        post_json(wv, &json);
                    }
                }
            }
            if matches!(&self.popup_kind, Some(PopupKind::Custom(k)) if k == "passwords") {
                if let Some(wv) = &self.popup_wv {
                    post_json(wv, &json);
                }
            }
        }
    }

    fn commit_pin_and_vault(
        &mut self,
        new_pin: Option<&str>,
        rec: crate::vault::VaultKeyRecord,
        created_tpm_key: Option<String>,
        msg_vi: &str,
        msg_en: &str,
    ) -> bool {
        let Ok(vault_json) = serde_json::to_string(&rec) else {
            if let Some(k) = created_tpm_key {
                crate::vault::tpm_delete_key(&k);
            }
            self.send_toast(
                self.tr("Lỗi tuần tự hóa khóa kho mật khẩu", "Failed to serialize vault key"),
                "error",
            );
            return false;
        };
        let hash = new_pin.map(|p| hash_pin(p, &generate_salt()));
        if self
            .storage
            .set_pin_and_vault_atomically(hash.as_deref(), &vault_json)
            .is_err()
        {
            if let Some(k) = created_tpm_key {
                crate::vault::tpm_delete_key(&k);
            }
            self.send_toast(
                self.tr(
                    "Không thể lưu thay đổi khóa PIN và kho mật khẩu vào cơ sở dữ liệu",
                    "Failed to save PIN and vault key update to database",
                ),
                "error",
            );
            return false;
        }
        self.vault.commit_record(rec);
        self.pin_hash = hash;
        if self.vault.migrate_legacy_records(&self.storage) > 0 {
            self.refresh_saved_passwords_cache();
        }
        self.mark_shell_dirty();
        self.refresh_open_internal_pages("settings");
        self.refresh_open_internal_pages("passwords");
        self.send_toast(self.tr(msg_vi, msg_en), "success");
        true
    }
}
