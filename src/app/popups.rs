use std::collections::HashSet;

use crate::ipc::{HostEvent, OmniboxSuggestion};
use crate::urls::{
    build_search_url, looks_like_url, resolve_keyword_search, search_engine_label, INTERNAL_PAGES,
};
use crate::util::VIRTUAL_HOST;
use crate::webview::{
    attach_accelerator_handler, attach_internal_message_handler, configure_chrome_webview_settings,
    configure_virtual_host, create_controller_sync, navigate, post_json, resume_webview,
    set_controller_bounds, set_controller_visible, set_memory_target_low, try_suspend_webview,
};

use super::BrowserApp;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum PopupKind {
    Omnibox,
    Media,
    Palette,
    Workspaces,
    TabContext(String),
    Extension(String),
    Custom(String),
}

impl PopupKind {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "omnibox" => Self::Omnibox,
            "media" => Self::Media,
            "palette" => Self::Palette,
            "workspaces" => Self::Workspaces,
            _ if raw.starts_with("tabctx:") => Self::TabContext(raw.to_string()),
            _ if raw.starts_with("ext:") => Self::Extension(raw[4..].to_string()),
            _ => Self::Custom(raw.to_string()),
        }
    }

    pub fn as_wire_str(&self) -> String {
        match self {
            Self::Omnibox => "omnibox".to_string(),
            Self::Media => "media".to_string(),
            Self::Palette => "palette".to_string(),
            Self::Workspaces => "workspaces".to_string(),
            Self::TabContext(s) | Self::Custom(s) => s.clone(),
            Self::Extension(id) => format!("ext:{}", id),
        }
    }

    pub fn is_extension(&self) -> bool {
        matches!(self, Self::Extension(_))
    }

    pub fn keeps_sidebar_hover_open(&self) -> bool {
        matches!(self, Self::TabContext(_) | Self::Workspaces)
    }

    pub fn receives_state_updates(&self) -> bool {
        !matches!(
            self,
            Self::Extension(_) | Self::Palette | Self::Workspaces | Self::Omnibox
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
        let parsed = PopupKind::parse(kind_raw);
        if self.popup_kind.as_ref() == Some(&parsed) && parsed != PopupKind::Omnibox {
            self.close_popup();
            return;
        }
        if !self.ensure_popup_webview() {
            return;
        }
        if let Some(ctrl) = &self.ext_popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.popup_wv {
            resume_webview(wv);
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
        let is_omnibox = parsed == PopupKind::Omnibox;
        self.popup_kind = Some(parsed.clone());
        self.sync_esc_intercept();

        if is_media {
            self.poll_media_states();
            self.sync_media_poll_timer();
        }

        let suggestions = if is_omnibox {
            let list = self.build_omnibox_suggestions("");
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
            resume_webview(wv);
            set_controller_bounds(ctrl, w, h);
            set_controller_visible(ctrl, true);
            let ext_url = format!("chrome-extension://{}/{}", ext_id, popup_rel);
            navigate(wv, &ext_url);
        }
        self.popup_kind = Some(PopupKind::Extension(ext_id.to_string()));
        self.sync_esc_intercept();
    }

    pub(super) fn clear_popup_state(&mut self) {
        self.popup_kind = None;
        self.sync_esc_intercept();
        self.omnibox_suggestions.clear();
        self.omnibox_selected = None;
        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.popup_wv {
            try_suspend_webview(wv);
        }
        if let Some(ctrl) = &self.ext_popup_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.ext_popup_wv {
            try_suspend_webview(wv);
        }
        self.sync_media_poll_timer();
    }

    pub(super) fn close_popup(&mut self) {
        if self.popup_kind.is_some() {
            self.window.hide_popup();
            self.clear_popup_state();
        }
    }

    pub(super) fn push_popup_state_update(&self) {
        if let Some(kind) = &self.popup_kind {
            if kind.receives_state_updates() {
                if let Some(wv) = &self.popup_wv {
                    let ev = HostEvent::StateUpdate(self.build_state_snapshot(true));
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
        let adblock = self.adblock.read().unwrap().snapshot(state.active_tab_id, active_host);
        if let Ok(json) = serde_json::to_string(&HostEvent::PopupMode {
            kind: kind.as_wire_str(),
            state,
            adblock,
            suggestions,
        }) {
            post_json(wv, &json);
        }
    }

    pub(super) fn build_omnibox_suggestions(&self, query: &str) -> Vec<OmniboxSuggestion> {
        let q = query.trim();
        let ql = q.to_ascii_lowercase();
        let mut out = Vec::new();
        let mut seen = HashSet::new();

        if let Some((kw_label, kw_query, _)) = resolve_keyword_search(q, &self.settings.language) {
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
            });
        }

        if !q.is_empty() {
            for t in &self.tabs {
                if t.id == self.active_tab_id {
                    continue;
                }
                if t.title.to_ascii_lowercase().contains(&ql)
                    || t.url.to_ascii_lowercase().contains(&ql)
                {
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
                    });
                    if out.len() >= 3 {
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
                    && seen.insert(url.clone())
                {
                    out.push(OmniboxSuggestion {
                        kind: "internal".into(),
                        title: title.into(),
                        url,
                        tab_id: None,
                        workspace_name: None,
                    });
                }
            }
        }

        if q.is_empty() {
            for b in &self.bookmarks_cache {
                if seen.insert(b.url.clone()) {
                    out.push(OmniboxSuggestion {
                        kind: "bookmark".into(),
                        title: b.title.clone(),
                        url: b.url.clone(),
                        tab_id: None,
                        workspace_name: None,
                    });
                }
                if out.len() >= 6 {
                    break;
                }
            }
        } else {
            for b in self.storage.search_bookmarks(q, 6).unwrap_or_default() {
                if seen.insert(b.url.clone()) {
                    out.push(OmniboxSuggestion {
                        kind: "bookmark".into(),
                        title: b.title,
                        url: b.url,
                        tab_id: None,
                        workspace_name: None,
                    });
                }
                if out.len() >= 6 {
                    break;
                }
            }
        }

        let hist = if q.is_empty() {
            self.storage.list_history(6)
        } else {
            self.storage.search_history(q, 6)
        };
        for h in hist {
            if seen.insert(h.url.clone()) {
                out.push(OmniboxSuggestion {
                    kind: "history".into(),
                    title: h.title,
                    url: h.url,
                    tab_id: None,
                    workspace_name: None,
                });
            }
            if out.len() >= 9 {
                break;
            }
        }

        if !q.is_empty() && !looks_like_url(q) && resolve_keyword_search(q, &self.settings.language).is_none() {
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
            });
        }

        out
    }

    pub(super) fn resolve_omnibox_input(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return self.settings.home_url.clone();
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
            return format!("https://{}", trimmed);
        }
        build_search_url(&self.settings.search_engine, trimmed)
    }
}
