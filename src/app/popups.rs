use std::collections::HashSet;

use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PERMISSION_STATE_DENY;

use crate::ipc::{HostEvent, OmniboxSuggestion, PopupPromptPayload};
use crate::urls::{
    build_search_url_with_custom, looks_like_url, map_browser_internal_scheme,
    resolve_keyword_search, search_engine_label, INTERNAL_PAGES,
};
use crate::util::VIRTUAL_HOST;
use crate::webview::{
    attach_accelerator_handler, attach_internal_message_handler, configure_chrome_webview_settings,
    configure_virtual_host, create_controller_sync, ensure_webview_resumed, navigate, post_json,
    set_controller_bounds, set_controller_visible, set_memory_target_low,
};

use super::BrowserApp;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum PopupKind {
    Omnibox,
    Media,
    Memory,
    Palette,
    Workspaces,
    PermissionPrompt,
    ScriptDialog,
    TabContext(String),
    BookmarkContext(String),
    BookmarkFolder(String),
    BookmarkBarContext,
    OmniboxContext,
    ReloadContext,
    ToolbarContext,
    SidebarContext,
    TabGroupContext(String),
    ExtensionContext(String),
    Extension(String),
    Custom(String),
}

impl PopupKind {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "omnibox" => Self::Omnibox,
            "media" => Self::Media,
            "memory" => Self::Memory,
            "palette" => Self::Palette,
            "workspaces" => Self::Workspaces,
            "perm_prompt" => Self::PermissionPrompt,
            "script_dialog" => Self::ScriptDialog,
            "bmbarctx" => Self::BookmarkBarContext,
            "omnictx" => Self::OmniboxContext,
            "reloadctx" => Self::ReloadContext,
            "toolbarctx" => Self::ToolbarContext,
            "sidebarctx" => Self::SidebarContext,
            _ if raw.starts_with("tabctx:") => Self::TabContext(raw.to_string()),
            _ if raw.starts_with("bmctx:") => Self::BookmarkContext(raw.to_string()),
            _ if raw.starts_with("bmfolder:") => Self::BookmarkFolder(raw.to_string()),
            _ if raw.starts_with("groupctx:") => Self::TabGroupContext(raw.to_string()),
            _ if raw.starts_with("extctx:") => Self::ExtensionContext(raw.to_string()),
            _ if raw.starts_with("ext:") => Self::Extension(raw[4..].to_string()),
            _ => Self::Custom(raw.to_string()),
        }
    }

    pub fn as_wire_str(&self) -> String {
        match self {
            Self::Omnibox => "omnibox".to_string(),
            Self::Media => "media".to_string(),
            Self::Memory => "memory".to_string(),
            Self::Palette => "palette".to_string(),
            Self::Workspaces => "workspaces".to_string(),
            Self::PermissionPrompt => "perm_prompt".to_string(),
            Self::ScriptDialog => "script_dialog".to_string(),
            Self::BookmarkBarContext => "bmbarctx".to_string(),
            Self::OmniboxContext => "omnictx".to_string(),
            Self::ReloadContext => "reloadctx".to_string(),
            Self::ToolbarContext => "toolbarctx".to_string(),
            Self::SidebarContext => "sidebarctx".to_string(),
            Self::TabContext(s)
            | Self::BookmarkContext(s)
            | Self::BookmarkFolder(s)
            | Self::TabGroupContext(s)
            | Self::ExtensionContext(s)
            | Self::Custom(s) => s.clone(),
            Self::Extension(id) => format!("ext:{}", id),
        }
    }

    pub fn is_extension(&self) -> bool {
        matches!(self, Self::Extension(_))
    }

    pub fn is_context_menu(&self) -> bool {
        matches!(
            self,
            Self::TabContext(_)
                | Self::BookmarkContext(_)
                | Self::BookmarkFolder(_)
                | Self::BookmarkBarContext
                | Self::OmniboxContext
                | Self::ReloadContext
                | Self::ToolbarContext
                | Self::SidebarContext
                | Self::TabGroupContext(_)
                | Self::ExtensionContext(_)
        )
    }

    pub fn keeps_sidebar_hover_open(&self) -> bool {
        matches!(
            self,
            Self::TabContext(_) | Self::SidebarContext | Self::TabGroupContext(_) | Self::Workspaces
        )
    }

    pub fn receives_state_updates(&self) -> bool {
        !matches!(
            self,
            Self::Extension(_)
                | Self::Palette
                | Self::Workspaces
                | Self::Omnibox
                | Self::PermissionPrompt
                | Self::ScriptDialog
                | Self::TabContext(_)
                | Self::BookmarkContext(_)
                | Self::BookmarkFolder(_)
                | Self::BookmarkBarContext
                | Self::OmniboxContext
                | Self::ReloadContext
                | Self::ToolbarContext
                | Self::SidebarContext
                | Self::TabGroupContext(_)
                | Self::ExtensionContext(_)
        )
    }
}

impl BrowserApp {
    fn ensure_popup_webview(&mut self) -> bool {
        if self.popup_ctrl.is_some() && self.popup_wv.is_some() {
            return true;
        }
        let Ok((ctrl, wv)) = create_controller_sync(&self.env, self.window.hwnd_popup, false, None) else {
            return false;
        };
        configure_virtual_host(&wv, &self.ui_dir);
        attach_accelerator_handler(&ctrl, self.tx.clone(), None);
        attach_internal_message_handler(&wv, self.tx.clone(), "popup");
        set_memory_target_low(&wv, true);
        configure_chrome_webview_settings(&wv);
        navigate(&wv, &format!("https://{}/popup.html", VIRTUAL_HOST));
        self.popup_ctrl = Some(ctrl);
        self.popup_wv = Some(wv);
        true
    }

    pub(super) fn open_ui_popup(
        &mut self,
        kind_raw: &str,
        anchor_x: f64,
        anchor_y: f64,
        width: f64,
        height: f64,
    ) {
        self.open_ui_popup_with_query(kind_raw, anchor_x, anchor_y, width, height, None);
    }

    pub(super) fn open_ui_popup_with_query(
        &mut self,
        kind_raw: &str,
        anchor_x: f64,
        anchor_y: f64,
        width: f64,
        height: f64,
        initial_query: Option<&str>,
    ) {
        let parsed = PopupKind::parse(kind_raw);
        if self.popup_kind.as_ref() == Some(&parsed)
            && parsed != PopupKind::Omnibox
            && !parsed.is_context_menu()
        {
            self.close_popup();
            return;
        }
        self.open_popup_parsed(parsed, anchor_x, anchor_y, width, height, initial_query);
    }

    fn open_popup_parsed(
        &mut self,
        parsed: PopupKind,
        anchor_x: f64,
        anchor_y: f64,
        width: f64,
        height: f64,
        initial_query: Option<&str>,
    ) {
        if !matches!(
            parsed,
            PopupKind::PermissionPrompt | PopupKind::ScriptDialog
        ) {
            self.dismiss_active_dialog_on_popup_close();
        }
        if !self.ensure_popup_webview() {
            return;
        }
        if let Some(ctrl) = &self.ext_popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.popup_wv {
            ensure_webview_resumed(wv);
        }
        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_visible(ctrl, true);
        }

        let focus_popup = parsed != PopupKind::Omnibox;
        let (w, h) = self
            .window
            .show_popup(anchor_x, anchor_y, width, height, focus_popup);
        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_bounds(ctrl, w, h);
        }

        let is_media = parsed == PopupKind::Media;
        let is_memory = parsed == PopupKind::Memory;
        let is_omnibox = parsed == PopupKind::Omnibox;
        self.popup_kind = Some(parsed.clone());
        self.sync_esc_intercept();

        if is_media {
            self.poll_media_states();
            self.sync_media_poll_timer();
        }
        if is_memory {
            self.memory_snapshot = crate::webview::measure_browser_memory(&self.env);
        }

        let suggestions = if is_omnibox {
            self.omnibox_popup_width = width.clamp(380.0, 960.0);
            let q = initial_query.unwrap_or("");
            self.omnibox_last_query = q.to_string();
            let (list, _completion) = self.build_omnibox_suggestions_with_completion(q);
            self.omnibox_suggestions = list.clone();
            self.omnibox_selected = None;
            list
        } else {
            Vec::new()
        };
        self.send_popup_mode(&parsed, suggestions);
    }

    pub(super) fn open_extension_popup(&mut self, ext_id: &str, mut anchor_x: f64, mut anchor_y: f64) {
        if anchor_x <= 0.0 || anchor_y <= 0.0 {
            let (cw, _) = self.window.client_size();
            let scale = self.window.dpi_scale();
            anchor_x = ((cw as f64) / scale - 392.0).max(8.0);
            anchor_y = self.window.top_inset_css() + self.full_chrome_height_css() + 2.0;
        } else {
            anchor_y += self.window.top_inset_css();
        }
        let Some(info) = self.extensions_cache.iter().find(|e| e.id == ext_id).cloned() else {
            return;
        };
        let Some(popup_rel) = info.popup_path else {
            if let Some(opt) = info.options_path {
                self.create_tab(&format!("chrome-extension://{}/{}", ext_id, opt), false, true, false);
            } else {
                self.send_toast(&format!("{} không có popup giao diện", info.name), "info");
            }
            return;
        };

        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if self.ext_popup_ctrl.is_none() {
            if let Ok((ctrl, wv)) = create_controller_sync(&self.env, self.window.hwnd_popup, false, None) {
                attach_accelerator_handler(&ctrl, self.tx.clone(), None);
                set_memory_target_low(&wv, true);
                self.ext_popup_ctrl = Some(ctrl);
                self.ext_popup_wv = Some(wv);
            }
        }

        let (w, h) = self.window.show_popup(anchor_x, anchor_y, 380.0, 440.0, true);
        if let (Some(ctrl), Some(wv)) = (&self.ext_popup_ctrl, &self.ext_popup_wv) {
            ensure_webview_resumed(wv);
            set_controller_bounds(ctrl, w, h);
            set_controller_visible(ctrl, true);
            let ext_url = format!("chrome-extension://{}/{}", ext_id, popup_rel);
            navigate(wv, &ext_url);
        }
        self.popup_kind = Some(PopupKind::Extension(ext_id.to_string()));
        self.sync_esc_intercept();
    }

    pub(super) fn dismiss_active_dialog_on_popup_close(&mut self) {
        match self.popup_kind {
            Some(PopupKind::PermissionPrompt) => {
                if let Some(p) = self.pending_permission_prompts.pop_front() {
                    unsafe {
                        let _ = p.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                        let _ = p.deferral.Complete();
                    }
                }
            }
            Some(PopupKind::ScriptDialog) => {
                if let Some(d) = self.pending_script_dialogs.pop_front() {
                    unsafe {
                        if d.kind == "alert" {
                            let _ = d.args.Accept();
                        }
                        let _ = d.deferral.Complete();
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn dismiss_pending_dialogs_for_tab(&mut self, tab_id: u64) {
        let mut active_removed = false;
        if self.popup_kind == Some(PopupKind::PermissionPrompt)
            && self
                .pending_permission_prompts
                .front()
                .is_some_and(|p| p.tab_id == tab_id)
        {
            active_removed = true;
        }
        if self.popup_kind == Some(PopupKind::ScriptDialog)
            && self
                .pending_script_dialogs
                .front()
                .is_some_and(|d| d.tab_id == tab_id)
        {
            active_removed = true;
        }

        let mut remaining_perms = std::collections::VecDeque::new();
        while let Some(p) = self.pending_permission_prompts.pop_front() {
            if p.tab_id == tab_id {
                unsafe {
                    let _ = p.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                    let _ = p.deferral.Complete();
                }
            } else {
                remaining_perms.push_back(p);
            }
        }
        self.pending_permission_prompts = remaining_perms;

        let mut remaining_dialogs = std::collections::VecDeque::new();
        while let Some(d) = self.pending_script_dialogs.pop_front() {
            if d.tab_id == tab_id {
                unsafe {
                    if d.kind == "alert" {
                        let _ = d.args.Accept();
                    }
                    let _ = d.deferral.Complete();
                }
            } else {
                remaining_dialogs.push_back(d);
            }
        }
        self.pending_script_dialogs = remaining_dialogs;

        if active_removed {
            self.close_popup_with_opts(false, true);
        }
    }

    pub(super) fn dismiss_all_pending_dialogs(&mut self) {
        while let Some(p) = self.pending_permission_prompts.pop_front() {
            unsafe {
                let _ = p.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                let _ = p.deferral.Complete();
            }
        }
        while let Some(d) = self.pending_script_dialogs.pop_front() {
            unsafe {
                if d.kind == "alert" {
                    let _ = d.args.Accept();
                }
                let _ = d.deferral.Complete();
            }
        }
        if matches!(
            self.popup_kind,
            Some(PopupKind::PermissionPrompt) | Some(PopupKind::ScriptDialog)
        ) {
            self.close_popup_with_opts(false, false);
        }
    }

    pub(super) fn show_next_pending_dialog(&mut self) {
        if self.is_locked {
            self.dismiss_all_pending_dialogs();
            return;
        }
        let scale = self.window.dpi_scale();
        let (cw, _) = self.window.client_size();
        let cw_css = (cw as f64) / scale;
        let top_y = self.window.top_inset_css() + self.full_chrome_height_css() + 8.0;

        if !self.pending_script_dialogs.is_empty() {
            let w = 420.0;
            let anchor_x = ((cw_css - w) / 2.0).max(16.0);
            self.open_popup_parsed(PopupKind::ScriptDialog, anchor_x, top_y, w, 220.0, None);
        } else if !self.pending_permission_prompts.is_empty() {
            let anchor_x = (self.docked_sidebar_width_css() + 16.0).max(16.0);
            self.open_popup_parsed(PopupKind::PermissionPrompt, anchor_x, top_y, 360.0, 196.0, None);
        }
    }

    pub(super) fn clear_popup_state_opts(&mut self, dismiss_active: bool, show_next: bool) {
        if dismiss_active {
            self.dismiss_active_dialog_on_popup_close();
        }
        self.popup_kind = None;
        self.sync_esc_intercept();
        self.omnibox_suggestions.clear();
        self.omnibox_selected = None;
        self.omnibox_last_query.clear();
        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(ctrl) = &self.ext_popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.ext_popup_wv {
            set_memory_target_low(wv, true);
        }
        self.sync_media_poll_timer();
        if show_next {
            self.show_next_pending_dialog();
        }
    }

    pub(super) fn clear_popup_state(&mut self) {
        self.clear_popup_state_opts(true, true);
    }

    pub(super) fn close_popup_with_opts(&mut self, dismiss_active: bool, show_next: bool) {
        if self.popup_kind.is_some() {
            self.window.hide_popup();
            self.clear_popup_state_opts(dismiss_active, show_next);
        } else if show_next {
            self.show_next_pending_dialog();
        }
    }

    pub(super) fn close_popup(&mut self) {
        self.close_popup_with_opts(true, true);
    }

    pub(super) fn push_popup_state_update(&self) {
        if let Some(kind) = &self.popup_kind {
            if kind.receives_state_updates() {
                if let Some(wv) = &self.popup_wv {
                    let force_all = *kind != PopupKind::Media;
                    let ev = HostEvent::StateUpdate(self.build_state_snapshot(force_all));
                    if let Ok(json) = serde_json::to_string(&ev) {
                        post_json(wv, &json);
                    }
                }
            }
        }
    }

    pub(super) fn refresh_popup_if_open(&self) {
        if let Some(kind) = &self.popup_kind {
            if !kind.is_extension() {
                self.send_popup_mode(kind, Vec::new());
            }
        }
    }

    pub(super) fn send_popup_mode(&self, kind: &PopupKind, suggestions: Vec<OmniboxSuggestion>) {
        let Some(wv) = &self.popup_wv else { return };
        let state = self.build_state_snapshot(true);
        let active_host = state
            .tabs
            .iter()
            .find(|t| t.id == state.active_tab_id)
            .map(|t| t.host.as_str())
            .unwrap_or("");
        let adblock = self
            .adblock
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot(state.active_tab_id, active_host);
        let is_omnibox = *kind == PopupKind::Omnibox;
        let prompt = match kind {
            PopupKind::PermissionPrompt => {
                self.pending_permission_prompts.front().map(|p| PopupPromptPayload {
                    id: p.id,
                    kind: p.kind.clone(),
                    origin: p.origin.clone(),
                    host: p.host.clone(),
                    message: String::new(),
                    default_text: String::new(),
                    is_private: p.is_private,
                })
            }
            PopupKind::ScriptDialog => {
                self.pending_script_dialogs.front().map(|d| PopupPromptPayload {
                    id: d.id,
                    kind: d.kind.clone(),
                    origin: d.origin.clone(),
                    host: d.host.clone(),
                    message: d.message.clone(),
                    default_text: d.default_text.clone(),
                    is_private: false,
                })
            }
            _ => None,
        };
        if let Ok(json) = serde_json::to_string(&HostEvent::PopupMode {
            kind: kind.as_wire_str(),
            state: Box::new(state),
            adblock: Box::new(adblock),
            suggestions,
            popup_width: is_omnibox.then_some(self.omnibox_popup_width),
            query: if is_omnibox {
                self.omnibox_last_query.clone()
            } else {
                String::new()
            },
            prompt,
        }) {
            post_json(wv, &json);
        }
    }

    pub(super) fn build_omnibox_suggestions_with_completion(
        &self,
        query: &str,
    ) -> (Vec<OmniboxSuggestion>, Option<String>) {
        let q = query.trim();
        let ql = q.to_ascii_lowercase();
        let now_ts = chrono::Utc::now().timestamp();

        let kw_match = resolve_keyword_search(q, &self.settings.language);
        let has_kw = kw_match.is_some();
        let mut ranked_candidates = collect_ranked_site_candidates(
            q,
            if q.is_empty() {
                &self.bookmarks_cache
            } else {
                &[]
            },
            &if q.is_empty() {
                Vec::new()
            } else {
                self.storage.search_bookmarks(q, 20).unwrap_or_default()
            },
            &self.storage.list_omnibox_history_candidates(q, 40),
            now_ts,
        );

        let allow_inline = !q.is_empty() && !q.contains(' ') && !has_kw;
        let top_completion_idx = if allow_inline {
            ranked_candidates
                .iter()
                .position(|c| c.autocomplete.as_ref().is_some_and(|a| a.len() > q.len()))
        } else {
            None
        };
        let inline_completion = top_completion_idx
            .and_then(|idx| ranked_candidates[idx].autocomplete.clone());

        let mut out = Vec::new();
        let mut seen = HashSet::new();

        if let Some((kw_label, kw_query, _)) = kw_match {
            let title = if self.is_en() {
                format!("Search \"{}\" on {}", kw_query, kw_label)
            } else {
                format!("Tìm \"{}\" trên {}", kw_query, kw_label)
            };
            out.push(OmniboxSuggestion {
                kind: "search".into(),
                title,
                url: q.to_string(),
                tab_id: None,
                workspace_name: None,
                history_id: None,
                visit_count: None,
                autocomplete: None,
            });
        }

        if let Some(idx) = top_completion_idx {
            let top = ranked_candidates.remove(idx);
            let norm = normalize_dedup_url(&top.url);
            if seen.insert(norm) {
                out.push(OmniboxSuggestion {
                    kind: if top.is_bookmark { "bookmark" } else { "history" }.into(),
                    title: top.title,
                    url: top.url,
                    tab_id: None,
                    workspace_name: None,
                    history_id: top.history_id,
                    visit_count: (top.visit_count > 0).then_some(top.visit_count),
                    autocomplete: top.autocomplete,
                });
            }
        }

        if !q.is_empty() {
            let mut tab_count = 0usize;
            for t in &self.tabs {
                if t.id == self.active_tab_id {
                    continue;
                }
                if t.title.to_ascii_lowercase().contains(&ql)
                    || t.url.to_ascii_lowercase().contains(&ql)
                {
                    let norm = normalize_dedup_url(&t.url);
                    if seen.contains(&norm) {
                        continue;
                    }
                    seen.insert(norm);
                    let ws_name = self
                        .workspaces
                        .iter()
                        .find(|w| w.id == t.workspace_id)
                        .map(|w| w.name.clone());
                    out.push(OmniboxSuggestion {
                        kind: "tab".into(),
                        title: t.title.clone(),
                        url: t.url.clone(),
                        tab_id: Some(t.id),
                        workspace_name: ws_name,
                        history_id: None,
                        visit_count: None,
                        autocomplete: None,
                    });
                    tab_count += 1;
                    if tab_count >= 2 || out.len() >= 8 {
                        break;
                    }
                }
            }
        }

        if ql.starts_with("ferox") {
            let en = self.is_en();
            for p in INTERNAL_PAGES.iter().filter(|p| p.in_omnibox) {
                let url = format!("ferox://{}", p.slug);
                let title = if en { p.title_en } else { p.title_vi };
                if (url.contains(&ql) || title.to_ascii_lowercase().contains(&ql))
                    && seen.insert(normalize_dedup_url(&url))
                {
                    out.push(OmniboxSuggestion {
                        kind: "internal".into(),
                        title: title.into(),
                        url,
                        tab_id: None,
                        workspace_name: None,
                        history_id: None,
                        visit_count: None,
                        autocomplete: None,
                    });
                    if out.len() >= 8 {
                        break;
                    }
                }
            }
        }

        for item in ranked_candidates {
            if out.len() >= 8 {
                break;
            }
            let norm = normalize_dedup_url(&item.url);
            if seen.insert(norm) {
                out.push(OmniboxSuggestion {
                    kind: if item.is_bookmark { "bookmark" } else { "history" }.into(),
                    title: item.title,
                    url: item.url,
                    tab_id: None,
                    workspace_name: None,
                    history_id: item.history_id,
                    visit_count: (item.visit_count > 0).then_some(item.visit_count),
                    autocomplete: None,
                });
            }
        }

        if !q.is_empty() && !looks_like_url(q) && !has_kw {
            let label = search_engine_label(&self.settings.search_engine);
            let title = if self.is_en() {
                format!("Search \"{}\" on {}", q, label)
            } else {
                format!("Tìm kiếm \"{}\" trên {}", q, label)
            };
            out.push(OmniboxSuggestion {
                kind: "search".into(),
                title,
                url: q.to_string(),
                tab_id: None,
                workspace_name: None,
                history_id: None,
                visit_count: None,
                autocomplete: None,
            });
        }

        (out, inline_completion)
    }

    pub(super) fn resolve_omnibox_input(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return self.settings.home_url.clone();
        }
        if let Some(mapped) = map_browser_internal_scheme(trimmed) {
            return mapped;
        }
        if trimmed.starts_with("ferox://")
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("chrome-extension://")
            || trimmed.starts_with("file://")
            || trimmed.starts_with("about:")
        {
            return trimmed.to_string();
        }
        if let Some((_, _, url)) = resolve_keyword_search(trimmed, &self.settings.language) {
            return url;
        }
        if looks_like_url(trimmed) {
            let host = crate::util::extract_host(&format!("http://{}", trimmed));
            if crate::security::is_local_or_private_host(&host)
                || crate::security::is_captive_portal_or_connectivity_host(&host)
            {
                return format!("http://{}", trimmed);
            }
            return format!("https://{}", trimmed);
        }
        build_search_url_with_custom(
            &self.settings.search_engine,
            &self.settings.custom_search_url,
            trimmed,
        )
    }
}

struct RankedSiteCandidate {
    title: String,
    url: String,
    is_bookmark: bool,
    history_id: Option<i64>,
    visit_count: i64,
    score: f64,
    autocomplete: Option<String>,
}

struct MergedSiteEntry {
    title: String,
    url: String,
    is_bookmark: bool,
    history_id: Option<i64>,
    visit_count: i64,
    visited_at: i64,
}

fn normalize_dedup_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(parsed) = url::Url::parse(trimmed) {
        let scheme = parsed.scheme();
        if scheme == "http" || scheme == "https" {
            let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
            let mut out = format!("{}://{}", scheme, host);
            if let Some(port) = parsed.port() {
                out.push_str(&format!(":{}", port));
            }
            let path = parsed.path();
            if path != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
                out.push_str(path);
            }
            if let Some(q) = parsed.query() {
                out.push('?');
                out.push_str(q);
            }
            if let Some(f) = parsed.fragment() {
                out.push('#');
                out.push_str(f);
            }
            return out;
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.len() > 1 {
        lower.trim_end_matches('/').to_string()
    } else {
        lower
    }
}

fn strip_url_prefixes(url: &str) -> (&str, &str) {
    let no_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let no_www = no_scheme.strip_prefix("www.").unwrap_or(no_scheme);
    (no_scheme, no_www)
}

fn compute_frecency(visit_count: i64, visited_at: i64, now_ts: i64) -> f64 {
    let visits_score = ((visit_count.max(1) as f64) + 1.0).ln() * 26.0;
    let age_hours = ((now_ts - visited_at).max(0) as f64) / 3600.0;
    let recency_score = if visited_at <= 0 {
        4.0
    } else if age_hours <= 1.0 {
        48.0
    } else if age_hours <= 24.0 {
        36.0
    } else if age_hours <= 168.0 {
        22.0
    } else if age_hours <= 720.0 {
        10.0
    } else {
        3.0
    };
    visits_score + recency_score
}

fn clean_inline_completion(candidate: &str, raw_query: &str, is_root: bool) -> Option<String> {
    let cleaned = if is_root && !raw_query.ends_with('/') {
        candidate.trim_end_matches('/')
    } else {
        candidate
    };
    if cleaned.len() > raw_query.len() {
        Some(cleaned.to_string())
    } else {
        None
    }
}

fn score_omnibox_candidate(
    query: &str,
    url: &str,
    title: &str,
    visit_count: i64,
    visited_at: i64,
    is_bookmark: bool,
    now_ts: i64,
) -> Option<(f64, Option<String>)> {
    let q = query.trim();
    let frecency = compute_frecency(visit_count, visited_at, now_ts);
    let bm_bonus = if is_bookmark { 28.0 } else { 0.0 };
    if q.is_empty() {
        return Some((frecency + bm_bonus, None));
    }

    let ql = q.to_ascii_lowercase();
    let url_l = url.to_ascii_lowercase();
    let title_l = title.to_ascii_lowercase();
    let (no_scheme_l, no_www_l) = strip_url_prefixes(&url_l);
    let (no_scheme_orig, no_www_orig) = strip_url_prefixes(url);
    let after_host = no_www_l.split_once('/').map(|(_, p)| p).unwrap_or("");
    let is_root = after_host.is_empty();
    let root_bonus = if is_root { 14.0 } else { 0.0 };

    let tokens: Vec<&str> = ql.split_whitespace().collect();
    if tokens.len() > 1 {
        if !tokens
            .iter()
            .all(|tok| url_l.contains(tok) || title_l.contains(tok))
        {
            return None;
        }
        return Some((58.0 + frecency + bm_bonus + root_bonus, None));
    }

    if !url_l.contains(&ql) && !title_l.contains(&ql) {
        return None;
    }

    let (match_score, completion) = if url_l.starts_with(&ql) {
        (135.0, clean_inline_completion(url, q, is_root))
    } else if no_scheme_l.starts_with(&ql) {
        (
            if is_root { 155.0 } else { 125.0 },
            clean_inline_completion(no_scheme_orig, q, is_root),
        )
    } else if no_www_l.starts_with(&ql) {
        (
            if is_root { 160.0 } else { 128.0 },
            clean_inline_completion(no_www_orig, q, is_root),
        )
    } else if no_www_l.split('.').any(|seg| seg.starts_with(&ql)) {
        (if is_root { 105.0 } else { 85.0 }, None)
    } else if title_l.split_whitespace().any(|w| w.starts_with(&ql)) {
        (88.0, None)
    } else if no_www_l.contains(&ql) {
        (if is_root { 78.0 } else { 62.0 }, None)
    } else {
        (54.0, None)
    };

    Some((match_score + frecency + bm_bonus + root_bonus, completion))
}

fn collect_ranked_site_candidates(
    query: &str,
    cached_bookmarks: &[crate::ipc::BookmarkItem],
    searched_bookmarks: &[crate::ipc::BookmarkItem],
    history_items: &[crate::ipc::HistoryItem],
    now_ts: i64,
) -> Vec<RankedSiteCandidate> {
    let mut merged: std::collections::HashMap<String, MergedSiteEntry> =
        std::collections::HashMap::new();

    for bm in cached_bookmarks.iter().chain(searched_bookmarks.iter()) {
        let key = normalize_dedup_url(&bm.url);
        merged
            .entry(key)
            .and_modify(|e| {
                e.is_bookmark = true;
                if !bm.title.trim().is_empty() {
                    e.title = bm.title.clone();
                }
            })
            .or_insert_with(|| MergedSiteEntry {
                title: bm.title.clone(),
                url: bm.url.clone(),
                is_bookmark: true,
                history_id: None,
                visit_count: 1,
                visited_at: bm.created_at,
            });
    }

    for h in history_items {
        let key = normalize_dedup_url(&h.url);
        merged
            .entry(key)
            .and_modify(|e| {
                e.history_id = Some(h.id);
                e.visit_count = e.visit_count.max(h.visit_count);
                e.visited_at = e.visited_at.max(h.visited_at);
                if e.title.trim().is_empty() && !h.title.trim().is_empty() {
                    e.title = h.title.clone();
                }
            })
            .or_insert_with(|| MergedSiteEntry {
                title: h.title.clone(),
                url: h.url.clone(),
                is_bookmark: false,
                history_id: Some(h.id),
                visit_count: h.visit_count,
                visited_at: h.visited_at,
            });
    }

    let mut ranked: Vec<RankedSiteCandidate> = merged
        .into_values()
        .filter_map(|entry| {
            let (score, autocomplete) = score_omnibox_candidate(
                query,
                &entry.url,
                &entry.title,
                entry.visit_count,
                entry.visited_at,
                entry.is_bookmark,
                now_ts,
            )?;
            Some(RankedSiteCandidate {
                title: entry.title,
                url: entry.url,
                is_bookmark: entry.is_bookmark,
                history_id: entry.history_id,
                visit_count: entry.visit_count,
                score,
                autocomplete,
            })
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.visit_count.cmp(&a.visit_count))
            .then_with(|| a.url.len().cmp(&b.url.len()))
    });
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{BookmarkItem, HistoryItem};

    #[test]
    fn omnibox_frecency_and_inline_completion_ranking() {
        let now = 1_750_000_000i64;
        let history = vec![
            HistoryItem {
                id: 1,
                title: "GitHub Issue #123".into(),
                url: "https://github.com/rust-lang/rust/issues/123".into(),
                visit_count: 1,
                visited_at: now - 86_400 * 10,
            },
            HistoryItem {
                id: 2,
                title: "GitHub".into(),
                url: "https://github.com/".into(),
                visit_count: 25,
                visited_at: now - 300,
            },
            HistoryItem {
                id: 3,
                title: "YouTube".into(),
                url: "https://www.youtube.com/".into(),
                visit_count: 40,
                visited_at: now - 120,
            },
        ];
        let bookmarks = vec![BookmarkItem {
            id: 10,
            title: "GitHub Bookmarked".into(),
            url: "https://github.com".into(),
            folder: "Dev".into(),
            created_at: now - 10_000,
        }];

        let ranked_git = collect_ranked_site_candidates("git", &[], &bookmarks, &history, now);
        assert_eq!(ranked_git.len(), 2);
        // Trailing-slash dedup merges bookmark + history on github.com and ranks root above deep path
        assert!(ranked_git[0].is_bookmark);
        assert_eq!(ranked_git[0].visit_count, 25);
        assert_eq!(ranked_git[0].autocomplete.as_deref(), Some("github.com"));

        // Mid-word substring matches youtube.com without invalid prefix completion
        let ranked_tube = collect_ranked_site_candidates("tube", &[], &[], &history, now);
        assert_eq!(ranked_tube.len(), 1);
        assert_eq!(ranked_tube[0].url, "https://www.youtube.com/");
        assert!(ranked_tube[0].autocomplete.is_none());
    }

    #[test]
    fn context_menu_popup_kinds_parse_and_classify() {
        let cases = [
            ("bmctx:42", true, false, false),
            ("bmfolder:Dev", true, false, false),
            ("bmbarctx", true, false, false),
            ("omnictx", true, false, false),
            ("reloadctx", true, false, false),
            ("toolbarctx", true, false, false),
            ("sidebarctx", true, true, false),
            ("groupctx:Work", true, true, false),
            ("extctx:abc123", true, false, false),
            ("tabctx:7", true, true, false),
            ("menu", false, false, true),
        ];
        for (raw, is_ctx, keeps_sb, recv_upd) in cases {
            let k = PopupKind::parse(raw);
            assert_eq!(k.as_wire_str(), raw);
            assert_eq!(k.is_context_menu(), is_ctx, "is_context_menu for {}", raw);
            assert_eq!(
                k.keeps_sidebar_hover_open(),
                keeps_sb,
                "keeps_sidebar_hover_open for {}",
                raw
            );
            assert_eq!(
                k.receives_state_updates(),
                recv_upd,
                "receives_state_updates for {}",
                raw
            );
        }
    }
}
