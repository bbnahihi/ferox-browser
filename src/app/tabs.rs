use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2Controller};

use crate::events::AppEvent;
use crate::media_bridge::{build_media_bridge_script, RawMediaSnapshot};
use crate::security::{
    build_password_bridge_script, build_popup_guard_script, build_privacy_shield_script,
    build_webview_cloak_script, check_homograph_host, generate_bridge_token,
};
use crate::storage::StoredSessionTab;
use crate::urls::{to_display_url, to_real_url};
use crate::webview::{
    add_document_created_script, add_document_created_script_fire_and_forget,
    allow_tab_internal_nav, apply_browser_identity, close_controller, configure_virtual_host,
    create_controller_async, create_controller_sync, ensure_webview_resumed, execute_script,
    move_focus_programmatic, navigate, set_controller_bounds, set_controller_bounds_rect,
    set_controller_parent, set_controller_visible, set_memory_target_low, set_muted,
    set_zoom_factor, wire_tab_events, TabEventContext, TabScriptKind,
};
use crate::youtube_adblock::YOUTUBE_ADBLOCK_SCRIPT;

use super::BrowserApp;

pub(super) struct TabState {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub favicon_url: String,
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub is_playing_audio: bool,
    pub is_sleeping: bool,
    pub is_private: bool,
    pub zoom_factor: f64,
    pub last_zoom_host: String,
    pub workspace_id: String,
    pub group_name: String,
    pub group_color: String,
    pub yt_adblock_script_id: Option<String>,
    pub privacy_script_id: Option<String>,
    pub cert_error: Option<String>,
    pub blocked_popups: Vec<String>,
    pub spoof_warning: Option<(String, String)>,
    pub pending_nav_url: Option<String>,
    /// URL the user asked for in browser UI, until its navigation starts.
    pub user_nav_url: Option<String>,
    /// The current WebView has committed a web page at least once.
    pub web_content_seen: bool,
    pub error_original_url: Option<String>,
    pub media_snapshot: Option<RawMediaSnapshot>,
    pub reader_mode_active: bool,
    pub bridge_token: Arc<str>,
    pub host_msg_token: Arc<str>,
    pub reader_token: Arc<str>,
    pub internal_sym_key: Arc<str>,
    pub controller_gen: u64,
    pub last_active: Instant,
    pub controller_pending: bool,
    pub is_visible: Cell<bool>,
    pub is_low_memory: Cell<bool>,
    pub in_miniplayer_bg: Cell<bool>,
    pub last_bounds: Cell<(i32, i32, i32, i32)>,
    pub controller: Option<ICoreWebView2Controller>,
    pub webview: Option<ICoreWebView2>,
}

impl TabState {
    pub fn set_visible_cached(&self, visible: bool) {
        if self.is_visible.get() != visible {
            if let Some(ctrl) = &self.controller {
                set_controller_visible(ctrl, visible);
                self.is_visible.set(visible);
            }
        }
    }

    pub fn set_bounds_rect_cached(&self, left: i32, top: i32, right: i32, bottom: i32) {
        let rect = (left, top, right, bottom);
        if self.last_bounds.get() != rect {
            if let Some(ctrl) = &self.controller {
                set_controller_bounds_rect(ctrl, left, top, right, bottom);
                self.last_bounds.set(rect);
            }
        }
    }

    pub fn set_low_memory_cached(&self, low: bool) {
        if self.is_low_memory.get() != low {
            if let Some(wv) = &self.webview {
                set_memory_target_low(wv, low);
                self.is_low_memory.set(low);
            }
        }
    }

    pub fn reset_controller_cache(&self) {
        self.is_visible.set(false);
        self.is_low_memory.set(false);
        self.in_miniplayer_bg.set(false);
        self.last_bounds.set((0, 0, 0, 0));
    }

    pub fn move_to_miniplayer_bg(&self, window: &crate::window::BrowserWindow) {
        if let Some(ctrl) = &self.controller {
            if !self.in_miniplayer_bg.get() {
                set_controller_parent(ctrl, window.hwnd_miniplayer_bg);
                self.in_miniplayer_bg.set(true);
                self.last_bounds.set((0, 0, 0, 0));
                let (cw, ch) = window.miniplayer_content_size();
                set_controller_bounds(ctrl, cw, ch);
            }
        }
    }

    pub fn restore_from_miniplayer_bg(&self, window: &crate::window::BrowserWindow) {
        if self.in_miniplayer_bg.get() {
            self.reparent_to_main_content(window);
        }
    }

    pub fn reparent_to_main_content(&self, window: &crate::window::BrowserWindow) {
        if let Some(ctrl) = &self.controller {
            set_controller_parent(ctrl, window.hwnd_content);
            self.in_miniplayer_bg.set(false);
            self.last_bounds.set((0, 0, 0, 0));
        }
    }

    pub fn reset_for_sleep(&mut self) {
        if let Some(ctrl) = self.controller.take() {
            close_controller(ctrl);
        }
        self.webview = None;
        self.yt_adblock_script_id = None;
        self.privacy_script_id = None;
        self.cert_error = None;
        self.blocked_popups.clear();
        self.pending_nav_url = None;
        self.user_nav_url = None;
        self.error_original_url = None;
        self.media_snapshot = None;
        self.reader_mode_active = false;
        self.can_go_back = false;
        self.can_go_forward = false;
        self.is_playing_audio = false;
        self.controller_pending = false;
        self.controller_gen = self.controller_gen.wrapping_add(1);
        self.is_sleeping = true;
        self.is_loading = false;
        self.last_zoom_host.clear();
        self.reset_controller_cache();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u64,
        title: String,
        url: String,
        is_pinned: bool,
        is_sleeping: bool,
        is_private: bool,
        workspace_id: String,
        is_loading: bool,
        controller_pending: bool,
        is_low_memory: bool,
        controller: Option<ICoreWebView2Controller>,
        webview: Option<ICoreWebView2>,
    ) -> Self {
        let spoof_warning = check_homograph_host(&url).map(|s| (s.unicode_host, s.punycode_host));
        Self {
            id,
            title,
            url,
            favicon_url: String::new(),
            is_loading,
            can_go_back: false,
            can_go_forward: false,
            is_pinned,
            is_muted: false,
            is_playing_audio: false,
            is_sleeping,
            is_private,
            zoom_factor: 1.0,
            last_zoom_host: String::new(),
            workspace_id,
            group_name: String::new(),
            group_color: String::new(),
            yt_adblock_script_id: None,
            privacy_script_id: None,
            cert_error: None,
            blocked_popups: Vec::new(),
            spoof_warning,
            pending_nav_url: None,
            user_nav_url: None,
            web_content_seen: false,
            error_original_url: None,
            media_snapshot: None,
            reader_mode_active: false,
            bridge_token: Arc::from(generate_bridge_token()),
            host_msg_token: Arc::from(generate_bridge_token()),
            reader_token: Arc::from(generate_bridge_token()),
            internal_sym_key: Arc::from(generate_bridge_token()),
            controller_gen: 0,
            last_active: Instant::now(),
            controller_pending,
            is_visible: Cell::new(false),
            is_low_memory: Cell::new(is_low_memory),
            in_miniplayer_bg: Cell::new(false),
            last_bounds: Cell::new((0, 0, 0, 0)),
            controller,
            webview,
        }
    }

    pub fn attach_controller_pair(&mut self, ctrl: ICoreWebView2Controller, wv: ICoreWebView2) {
        if let Some(old_ctrl) = self.controller.replace(ctrl) {
            close_controller(old_ctrl);
        }
        self.webview = Some(wv);
        self.web_content_seen = false;
        self.controller_pending = false;
        self.is_sleeping = false;
        self.is_loading = true;
        self.yt_adblock_script_id = None;
        self.privacy_script_id = None;
        self.cert_error = None;
        self.blocked_popups.clear();
        self.reset_controller_cache();
        self.last_active = Instant::now();
    }
}

impl BrowserApp {
    pub(super) fn restore_or_open_initial_tabs(&mut self, startup_urls: &[String]) {
        if !self.is_secondary_window
            && (self.storage.take_crash_restore() || self.settings.restore_session)
        {
            let saved = self.storage.load_session_tabs();
            if !saved.is_empty() {
                let mut active_id = None;
                for st in saved {
                    let id = self.next_tab_id;
                    self.next_tab_id += 1;
                    let display = to_display_url(&st.url);
                    let title = if st.title.is_empty() {
                        if display.starts_with("ferox://newtab") {
                            self.tr("Tab mới", "New Tab").to_string()
                        } else {
                            display.clone()
                        }
                    } else {
                        st.title
                    };
                    let ws_id = if self.workspaces.iter().any(|w| w.id == st.workspace_id) {
                        st.workspace_id
                    } else {
                        self.active_workspace_id.clone()
                    };
                    let mut tab = TabState::new(
                        id,
                        title,
                        display,
                        st.is_pinned,
                        true,
                        false,
                        ws_id,
                        false,
                        false,
                        false,
                        None,
                        None,
                    );
                    tab.group_name = st.group_name;
                    tab.group_color = st.group_color;
                    self.insert_tab_ordered(tab);
                    if st.is_active {
                        active_id = Some(id);
                    }
                }
                let target = active_id
                    .or_else(|| {
                        self.tabs
                            .iter()
                            .find(|t| t.workspace_id == self.active_workspace_id)
                            .map(|t| t.id)
                    })
                    .unwrap_or_else(|| self.tabs[0].id);
                self.switch_tab(target);
                for url in startup_urls {
                    self.create_tab(url, false, true, false);
                }
                return;
            }
        }
        if !startup_urls.is_empty() {
            for url in startup_urls {
                self.create_tab(url, false, true, false);
            }
        } else {
            let home = self.settings.home_url.clone();
            self.create_tab(&home, false, true, false);
        }
    }

    pub(super) fn create_tab(
        &mut self,
        url: &str,
        private: bool,
        activate: bool,
        pinned: bool,
    ) -> u64 {
        let ws = self.active_workspace_id.clone();
        self.create_tab_in_workspace(url, private, activate, pinned, &ws)
    }

    fn warm_newtab_pool(&mut self) {
        if self.prewarm_newtab.is_some() || self.prewarm_in_flight {
            return;
        }
        self.prewarm_in_flight = true;
        let tx = self.tx.clone();
        create_controller_async(
            &self.env,
            self.window.hwnd_content,
            false,
            None,
            move |res| {
                tx.emit(AppEvent::PrewarmReady(res));
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn attach_controller_to_tab(
        &self,
        tab_id: u64,
        ctrl: &ICoreWebView2Controller,
        wv: &ICoreWebView2,
        private: bool,
        profile_name: Option<String>,
        zoom: f64,
        muted: bool,
        tab_bridge_token: &Arc<str>,
        tab_host_msg_token: &Arc<str>,
        tab_reader_token: &Arc<str>,
        tab_internal_key: &Arc<str>,
    ) {
        configure_virtual_host(wv, &self.ui_dir);
        apply_browser_identity(wv, &self.browser_identity);
        wire_tab_events(
            wv,
            ctrl,
            &self.env,
            TabEventContext {
                tab_id,
                is_private: private,
                profile_name,
                hwnd_main: self.window.hwnd_main,
                hwnd_miniplayer_content: self.window.hwnd_miniplayer_content,
                miniplayer_pending: Arc::clone(&self.miniplayer_pending),
                browser_identity: self.browser_identity.clone(),
                internal_sym_key: Arc::clone(tab_internal_key),
                adblock: self.adblock_event_refs(),
                security_state: self.security_state.clone(),
                bridge_token: Arc::clone(tab_bridge_token),
                reader_token: Arc::clone(tab_reader_token),
                site_permissions: self.site_permissions.clone(),
                esc_intercept_active: Arc::clone(&self.esc_intercept_active),
                tx: self.tx.clone(),
            },
        );
        if (zoom - 1.0).abs() > f64::EPSILON {
            set_zoom_factor(ctrl, zoom);
        }
        if muted {
            set_muted(wv, true);
        }
        let media_script = build_media_bridge_script(
            tab_bridge_token,
            tab_internal_key,
            self.settings.hover_miniplayer_btn,
            !private,
        );
        add_document_created_script_fire_and_forget(wv, &media_script);
        let popup_guard_script =
            build_popup_guard_script(tab_bridge_token, tab_host_msg_token, tab_internal_key);
        add_document_created_script_fire_and_forget(wv, &popup_guard_script);
        if !private {
            let pw_script =
                build_password_bridge_script(tab_bridge_token, tab_host_msg_token, tab_internal_key);
            add_document_created_script_fire_and_forget(wv, &pw_script);
        }
        let cloak_script = build_webview_cloak_script(tab_internal_key);
        add_document_created_script_fire_and_forget(wv, &cloak_script);
        if self.should_enable_youtube_adblock() {
            add_document_created_script(
                wv,
                YOUTUBE_ADBLOCK_SCRIPT,
                tab_id,
                TabScriptKind::Feature,
                self.tx.clone(),
            );
        }
        if self.should_enable_privacy_script() {
            let wl = self
                .adblock
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .list_whitelist();
            let script = build_privacy_shield_script(
                &self.settings.anti_fingerprint,
                self.privacy_seed,
                tab_internal_key,
                &wl,
            );
            add_document_created_script(
                wv,
                &script,
                tab_id,
                TabScriptKind::Privacy,
                self.tx.clone(),
            );
        }
    }

    fn spawn_tab_controller_async(
        &self,
        tab_id: u64,
        gen: u64,
        private: bool,
        profile_name: Option<&str>,
    ) {
        let tx = self.tx.clone();
        create_controller_async(
            &self.env,
            self.window.hwnd_content,
            private,
            profile_name,
            move |result| {
                tx.emit(AppEvent::TabControllerReady {
                    tab_id,
                    gen,
                    result,
                });
            },
        );
    }

    pub(super) fn finish_tab_controller_ready(
        &mut self,
        tab_id: u64,
        gen: u64,
        result: Result<(ICoreWebView2Controller, ICoreWebView2), String>,
    ) {
        let Some((
            url,
            private,
            zoom,
            muted,
            pinned,
            ws_id,
            bridge_token,
            host_msg_token,
            reader_token,
            internal_sym_key,
            valid,
        )) = self.tabs.iter().find(|t| t.id == tab_id).map(|t| {
            (
                t.url.clone(),
                t.is_private,
                t.zoom_factor,
                t.is_muted,
                t.is_pinned,
                t.workspace_id.clone(),
                Arc::clone(&t.bridge_token),
                Arc::clone(&t.host_msg_token),
                Arc::clone(&t.reader_token),
                Arc::clone(&t.internal_sym_key),
                t.controller_pending && !t.is_sleeping && t.controller_gen == gen,
            )
        }) else {
            if let Ok((ctrl, _wv)) = result {
                close_controller(ctrl);
            }
            return;
        };

        if !valid {
            if let Ok((ctrl, _wv)) = result {
                close_controller(ctrl);
            }
            return;
        }

        let (ctrl, wv) = match result {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    t.controller_pending = false;
                    t.is_loading = false;
                    t.is_sleeping = true;
                }
                self.send_toast(&err, "error");
                self.mark_shell_dirty();
                return;
            }
        };

        let profile_name = self.effective_profile_name(private, pinned, &ws_id);
        self.attach_controller_to_tab(
            tab_id,
            &ctrl,
            &wv,
            private,
            profile_name,
            zoom,
            muted,
            &bridge_token,
            &host_msg_token,
            &reader_token,
            &internal_sym_key,
        );
        set_controller_visible(&ctrl, false);
        let real_url = to_real_url(&url);
        allow_tab_internal_nav(&self.security_state, tab_id, &real_url);
        navigate(&wv, &real_url);

        let is_visible = self.is_tab_visible_in_main(tab_id) && !self.is_locked;
        let mut focus_ctrl = None;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.attach_controller_pair(ctrl, wv);
            if is_visible && !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(tab_id))
            {
                t.set_visible_cached(true);
                if tab_id == self.active_tab_id {
                    focus_ctrl = t.controller.clone();
                }
            }
        }
        if is_visible {
            self.update_layout();
            if let Some(c) = focus_ctrl {
                move_focus_programmatic(&c);
            }
        } else if self.is_locked {
            self.window.set_lock_screen(true);
        }
        self.mark_shell_dirty();
    }

    pub(super) fn create_tab_in_workspace(
        &mut self,
        url: &str,
        private: bool,
        activate: bool,
        pinned: bool,
        workspace_id: &str,
    ) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let cleaned_input = self.maybe_clean_url(url);
        let display = to_display_url(&cleaned_input);
        let profile_name = self.effective_profile_name(private, pinned, workspace_id);

        let mut used_prewarm = false;
        let prewarm_pair =
            if display == "ferox://newtab" && !private && !pinned && profile_name.is_none() {
                self.prewarm_newtab.take()
            } else {
                None
            };

        let async_pending = prewarm_pair.is_none();
        let mut tab = TabState::new(
            id,
            if display.starts_with("ferox://newtab") {
                self.tr("Tab mới", "New Tab").to_string()
            } else {
                display.clone()
            },
            display,
            pinned,
            false,
            private,
            workspace_id.to_string(),
            async_pending,
            async_pending,
            !async_pending,
            None,
            None,
        );
        let tab_gen = tab.controller_gen;
        if let Some((ctrl, wv)) = prewarm_pair {
            used_prewarm = true;
            let bt = Arc::clone(&tab.bridge_token);
            let ht = Arc::clone(&tab.host_msg_token);
            let rt = Arc::clone(&tab.reader_token);
            let ik = Arc::clone(&tab.internal_sym_key);
            self.attach_controller_to_tab(
                id,
                &ctrl,
                &wv,
                private,
                profile_name.clone(),
                1.0,
                false,
                &bt,
                &ht,
                &rt,
                &ik,
            );
            set_controller_visible(&ctrl, false);
            tab.controller = Some(ctrl);
            tab.webview = Some(wv);
            tab.is_loading = false;
        }
        self.insert_tab_ordered(tab);

        if used_prewarm {
            self.push_internal_page_data(id, "newtab");
        } else {
            self.spawn_tab_controller_async(id, tab_gen, private, profile_name.as_deref());
        }
        self.session_dirty = true;

        if activate || self.active_tab_id == 0 {
            self.switch_tab(id);
        } else {
            self.mark_shell_dirty();
        }
        if used_prewarm || self.tabs.len() >= 2 {
            self.warm_newtab_pool();
        }
        id
    }

    pub(super) fn switch_tab(&mut self, tab_id: u64) {
        let Some((target_pinned, target_ws)) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.is_pinned, t.workspace_id.clone()))
        else {
            return;
        };

        let prev_tab_id = self.active_tab_id;
        let mut exited_html_fullscreen = false;
        if prev_tab_id != tab_id {
            if self.html_fullscreen {
                if let Some(wv) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == prev_tab_id)
                    .and_then(|t| t.webview.as_ref())
                {
                    execute_script(
                        wv,
                        "if (document.fullscreenElement) document.exitFullscreen().catch(()=>{});",
                    );
                }
                self.html_fullscreen = false;
                if self.window.is_fullscreen() {
                    self.window.set_fullscreen(false);
                }
                exited_html_fullscreen = true;
                self.sync_esc_intercept();
            }
            let staying_visible_in_split = self
                .split_pair
                .is_some_and(|(l, r)| (l == prev_tab_id && r == tab_id) || (r == prev_tab_id && l == tab_id));
            if self.miniplayer_tab_id == Some(tab_id) && self.miniplayer_auto_opened {
                self.exit_miniplayer(false, false);
            } else if self.settings.auto_pip_on_tab_switch
                && self.miniplayer_tab_id.is_none()
                && !staying_visible_in_split
            {
                let should_auto_pip = self.tabs.iter().any(|t| {
                    t.id == prev_tab_id
                        && !t.is_sleeping
                        && !t.url.starts_with("ferox://")
                        && t.media_snapshot
                            .as_ref()
                            .is_some_and(|s| s.has_video && s.is_playing)
                });
                if should_auto_pip {
                    self.miniplayer_auto_opened = true;
                    self.enter_miniplayer(prev_tab_id);
                }
            }
        }

        if !target_pinned
            && target_ws != self.active_workspace_id
            && self.workspaces.iter().any(|w| w.id == target_ws)
        {
            self.active_workspace_id = target_ws.clone();
            self.settings.active_workspace_id = target_ws;
            let _ = self.storage.save_settings(&self.settings);
        }

        self.active_tab_id = tab_id;
        self.workspace_last_tab
            .insert(self.active_workspace_id.clone(), tab_id);
        self.session_dirty = true;

        let visible_pair = self.active_split_pair();

        let now = Instant::now();
        for t in &mut self.tabs {
            if !Self::tab_matches_visible(t.id, tab_id, visible_pair) {
                if t.is_visible.get() || t.id == prev_tab_id {
                    t.last_active = now;
                }
                if self.miniplayer_tab_id == Some(t.id) {
                    if !self.miniplayer_reparented {
                        t.move_to_miniplayer_bg(&self.window);
                        t.set_visible_cached(true);
                    }
                    continue;
                }
                t.set_visible_cached(false);
            }
        }

        let wake_ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| {
                Self::tab_matches_visible(t.id, tab_id, visible_pair)
                    && (t.is_sleeping || (t.controller.is_none() && !t.controller_pending))
            })
            .map(|t| t.id)
            .collect();
        for wid in wake_ids {
            self.wake_tab(wid);
        }

        let (_, _, _, content_w, content_h) = self.compute_layout_metrics();

        for t in &mut self.tabs {
            if Self::tab_matches_visible(t.id, tab_id, visible_pair) {
                if self.miniplayer_tab_id == Some(t.id) {
                    if self.miniplayer_reparented {
                        continue;
                    }
                    t.restore_from_miniplayer_bg(&self.window);
                }
                t.last_active = now;
                t.set_low_memory_cached(false);
                t.set_visible_cached(true);
                if let Some(wv) = &t.webview {
                    ensure_webview_resumed(wv);
                }
            }
        }

        self.layout_content_panes(content_w, content_h);
        if exited_html_fullscreen {
            self.update_layout();
        }
        if !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(tab_id)) {
            if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                if let Some(ctrl) = &t.controller {
                    move_focus_programmatic(ctrl);
                }
            }
        }

        self.mark_shell_dirty();
    }

    pub(super) fn wake_tab(&mut self, tab_id: u64) {
        let Some((private, pinned, ws_id, skip)) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| {
                (
                    t.is_private,
                    t.is_pinned,
                    t.workspace_id.clone(),
                    t.controller.is_some() || t.controller_pending,
                )
            })
        else {
            return;
        };
        if skip {
            return;
        }
        let profile_name = self.effective_profile_name(private, pinned, &ws_id);
        let mut next_gen = 0;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.controller_gen = t.controller_gen.wrapping_add(1);
            next_gen = t.controller_gen;
            t.controller_pending = true;
            t.is_sleeping = false;
            t.is_loading = true;
        }
        self.spawn_tab_controller_async(tab_id, next_gen, private, profile_name.as_deref());
    }

    pub(super) fn wake_tab_sync(&mut self, tab_id: u64) {
        let Some((
            url,
            private,
            zoom,
            muted,
            pinned,
            ws_id,
            bridge_token,
            host_msg_token,
            reader_token,
            internal_sym_key,
        )) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == tab_id)
            .map(|t| {
                // Invalidate any in-flight async controller creation for this tab
                t.controller_gen = t.controller_gen.wrapping_add(1);
                t.controller_pending = false;
                (
                    t.url.clone(),
                    t.is_private,
                    t.zoom_factor,
                    t.is_muted,
                    t.is_pinned,
                    t.workspace_id.clone(),
                    Arc::clone(&t.bridge_token),
                    Arc::clone(&t.host_msg_token),
                    Arc::clone(&t.reader_token),
                    Arc::clone(&t.internal_sym_key),
                )
            })
        else {
            return;
        };

        let profile_name = self.effective_profile_name(private, pinned, &ws_id);
        let Ok((ctrl, wv)) = create_controller_sync(
            &self.env,
            self.window.hwnd_content,
            private,
            profile_name.as_deref(),
        ) else {
            return;
        };
        self.attach_controller_to_tab(
            tab_id,
            &ctrl,
            &wv,
            private,
            profile_name,
            zoom,
            muted,
            &bridge_token,
            &host_msg_token,
            &reader_token,
            &internal_sym_key,
        );
        let real_url = to_real_url(&url);
        allow_tab_internal_nav(&self.security_state, tab_id, &real_url);
        navigate(&wv, &real_url);

        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.attach_controller_pair(ctrl, wv);
        }
    }

    pub(super) fn sleep_tab_by_id(&mut self, tab_id: u64) {
        if tab_id == self.active_tab_id
            || self.is_tab_in_active_split(tab_id)
            || self.miniplayer_tab_id == Some(tab_id)
        {
            return;
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if t.is_sleeping || t.is_pinned || t.is_playing_audio {
                return;
            }
            t.reset_for_sleep();
        }
        self.mark_shell_dirty();
    }

    pub(super) fn reset_tab_for_profile_change(&mut self, tab_id: u64) {
        if self.miniplayer_tab_id == Some(tab_id) {
            self.exit_miniplayer(false, false);
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.reset_for_sleep();
        }
        if self.is_tab_visible_in_main(tab_id) {
            self.wake_tab(tab_id);
        }
    }

    pub(super) fn sleep_idle_tabs(&mut self) {
        let mins = self.settings.tab_sleep_minutes;
        if mins == 0 {
            return;
        }

        let split = self.active_split_pair();
        let mp_id = self.miniplayer_tab_id;
        let is_protected = |id: u64| -> bool {
            id == self.active_tab_id
                || mp_id == Some(id)
                || split.is_some_and(|(l, r)| id == l || id == r)
        };

        // Tier 1: Gently hint low memory target for idle non-pinned background tabs
        // (avoids WebView2 TrySuspend which can permanently hang tabs on resume)
        for t in &mut self.tabs {
            if !is_protected(t.id)
                && !t.is_pinned
                && !t.is_sleeping
                && !t.is_playing_audio
                && t.last_active.elapsed().as_secs() >= 30
            {
                t.set_low_memory_cached(true);
            }
        }

        // Tier 2: Full controller close after configured tab_sleep_minutes
        let threshold_secs = (mins as u64) * 60;
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| {
                !is_protected(t.id)
                    && !t.is_pinned
                    && !t.is_sleeping
                    && !t.is_playing_audio
                    && !t.url.starts_with("ferox://")
                    && t.last_active.elapsed().as_secs() >= threshold_secs
            })
            .map(|t| t.id)
            .collect();

        for id in ids {
            self.sleep_tab_by_id(id);
        }
    }

    pub(super) fn sleep_all_background_tabs(&mut self) -> usize {
        let split = self.active_split_pair();
        let mp_id = self.miniplayer_tab_id;
        let mut candidates: Vec<(u64, std::time::Instant)> = self
            .tabs
            .iter()
            .filter(|t| {
                t.id != self.active_tab_id
                    && mp_id != Some(t.id)
                    && !split.is_some_and(|(l, r)| t.id == l || t.id == r)
                    && !t.is_pinned
                    && !t.is_sleeping
                    && !t.is_playing_audio
                    && !t.url.starts_with("ferox://")
            })
            .map(|t| (t.id, t.last_active))
            .collect();
        candidates.sort_by_key(|&(_, last_active)| last_active);
        let count = candidates.len();
        for (id, _) in candidates {
            self.sleep_tab_by_id(id);
        }
        count
    }

    pub(super) fn enforce_memory_ceiling(&mut self) {
        let limit_mb = self.settings.memory_limit_mb as u64;
        if limit_mb == 0 {
            return;
        }
        let used_mb = self.memory_snapshot.total_bytes / (1024 * 1024);
        if used_mb < limit_mb {
            return;
        }
        if self
            .last_mem_ceiling_sleep_at
            .is_some_and(|t| t.elapsed().as_secs() < 20)
        {
            return;
        }
        let count = self.sleep_all_background_tabs();
        if count > 0 {
            self.last_mem_ceiling_sleep_at = Some(Instant::now());
            let msg = if self.is_en() {
                format!(
                    "Memory limit ({} MB) reached — put {} background tab(s) to sleep",
                    limit_mb, count
                )
            } else {
                format!(
                    "Đạt ngưỡng RAM ({} MB) — đã cho {} tab nền ngủ",
                    limit_mb, count
                )
            };
            self.send_toast(&msg, "info");
        }
    }

    pub(super) fn close_tab(&mut self, tab_id: u64) {
        self.dismiss_pending_dialogs_for_tab(tab_id);
        if self.miniplayer_tab_id == Some(tab_id) {
            self.exit_miniplayer(true, false);
        }
        if self.pending_password_save.as_ref().is_some_and(|p| p.tab_id == tab_id) {
            self.pending_password_save = None;
        }
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        self.session_dirty = true;
        let was_split_member = self
            .split_pair
            .is_some_and(|(l, r)| l == tab_id || r == tab_id);
        if was_split_member {
            self.split_pair = None;
        }

        let mut removed = self.tabs.remove(pos);
        self.sync_media_poll_timer();
        if let Some(ctrl) = removed.controller.take() {
            close_controller(ctrl);
        }
        self.adblock
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove_tab_count(tab_id);
        {
            let mut sec = self
                .security_state
                .write()
                .unwrap_or_else(|e| e.into_inner());
            sec.pending_https_upgrades.remove(&tab_id);
            sec.allowed_internal_nav.remove(&tab_id);
            sec.last_top_nav_url.remove(&tab_id);
        }

        if !removed.is_private && !removed.url.is_empty() && removed.url != "ferox://newtab" {
            let _ = self.storage.push_closed_tab(&crate::storage::StoredClosedTab {
                id: 0,
                url: removed.url,
                title: removed.title,
                is_pinned: removed.is_pinned,
                workspace_id: removed.workspace_id.clone(),
                group_name: removed.group_name,
                group_color: removed.group_color,
                closed_at: chrono::Utc::now().timestamp(),
            });
            self.refresh_open_internal_pages("history");
        }

        let active_ws_has_tabs = self
            .tabs
            .iter()
            .any(|t| t.is_pinned || t.workspace_id == self.active_workspace_id);
        if !active_ws_has_tabs {
            let home = self.settings.home_url.clone();
            self.create_tab(&home, self.start_private, true, false);
            return;
        }

        if self.active_tab_id == tab_id {
            let next_id = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.is_pinned || t.workspace_id == self.active_workspace_id)
                .min_by_key(|(idx, _)| idx.abs_diff(pos))
                .map(|(_, t)| t.id)
                .unwrap_or(self.tabs[0].id);
            self.switch_tab(next_id);
        } else {
            if was_split_member {
                self.update_layout();
            }
            self.mark_shell_dirty();
        }
    }

    fn reopen_stored_closed_tab(&mut self, entry: crate::storage::StoredClosedTab) {
        let ws = if self.workspaces.iter().any(|w| w.id == entry.workspace_id) {
            entry.workspace_id
        } else {
            self.active_workspace_id.clone()
        };
        let id = self.create_tab_in_workspace(&entry.url, false, true, entry.is_pinned, &ws);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            t.title = entry.title;
            if !entry.is_pinned {
                t.group_name = entry.group_name;
                t.group_color = entry.group_color;
            }
        }
        self.mark_shell_dirty();
        self.refresh_open_internal_pages("history");
    }

    pub(super) fn reopen_closed_tab(&mut self) {
        if let Some(entry) = self.storage.pop_closed_tab() {
            self.reopen_stored_closed_tab(entry);
        }
    }

    pub(super) fn reopen_closed_tab_by_id(&mut self, id: i64) {
        if let Some(entry) = self.storage.take_closed_tab(id) {
            self.reopen_stored_closed_tab(entry);
        }
    }

    pub(super) fn clear_closed_tabs(&mut self) {
        let _ = self.storage.clear_closed_tabs();
        self.refresh_open_internal_pages("history");
    }

    fn visible_tab_ids(&self) -> Vec<u64> {
        self.tabs
            .iter()
            .filter(|t| t.is_pinned || t.workspace_id == self.active_workspace_id)
            .map(|t| t.id)
            .collect()
    }

    fn insert_tab_ordered(&mut self, tab: TabState) {
        if tab.is_pinned {
            let insert_at = self.tabs.iter().filter(|t| t.is_pinned).count();
            self.tabs.insert(insert_at, tab);
        } else {
            self.tabs.push(tab);
        }
    }

    pub(super) fn cycle_tab(&mut self, delta: isize) {
        let visible = self.visible_tab_ids();
        if visible.len() <= 1 {
            return;
        }
        let Some(idx) = visible.iter().position(|&id| id == self.active_tab_id) else {
            self.switch_tab(visible[0]);
            return;
        };
        let len = visible.len() as isize;
        let next = ((idx as isize + delta).rem_euclid(len)) as usize;
        self.switch_tab(visible[next]);
    }

    pub(super) fn switch_tab_by_index(&mut self, index: usize) {
        let visible = self.visible_tab_ids();
        if visible.is_empty() {
            return;
        }
        let target = if index == 8 {
            visible[visible.len() - 1]
        } else if let Some(&id) = visible.get(index) {
            id
        } else {
            return;
        };
        self.switch_tab(target);
    }

    pub(super) fn close_other_tabs(&mut self, keep_tab_id: u64) {
        let Some((is_pinned, tab_ws)) = self
            .tabs
            .iter()
            .find(|t| t.id == keep_tab_id)
            .map(|t| (t.is_pinned, t.workspace_id.clone()))
        else {
            return;
        };
        let ws_id = if is_pinned {
            self.active_workspace_id.clone()
        } else {
            tab_ws
        };
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| t.id != keep_tab_id && !t.is_pinned && t.workspace_id == ws_id)
            .map(|t| t.id)
            .collect();
        let count = ids.len();
        if count == 0 {
            self.send_toast(
                self.tr("Không có tab nào khác để đóng", "No other tabs to close"),
                "info",
            );
            return;
        }
        self.switch_tab(keep_tab_id);
        for id in ids {
            self.close_tab(id);
        }
        let msg = if self.is_en() {
            format!("Closed {} other tab(s)", count)
        } else {
            format!("Đã đóng {} tab khác", count)
        };
        self.send_toast(&msg, "info");
    }

    pub(super) fn close_tabs_below(&mut self, from_tab_id: u64) {
        let Some((pos, is_pinned, tab_ws)) = self
            .tabs
            .iter()
            .enumerate()
            .find(|(_, t)| t.id == from_tab_id)
            .map(|(i, t)| (i, t.is_pinned, t.workspace_id.clone()))
        else {
            return;
        };
        let ws_id = if is_pinned {
            self.active_workspace_id.clone()
        } else {
            tab_ws
        };
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .skip(pos + 1)
            .filter(|t| !t.is_pinned && t.workspace_id == ws_id)
            .map(|t| t.id)
            .collect();
        let count = ids.len();
        if count == 0 {
            self.send_toast(
                self.tr("Không có tab nào bên dưới để đóng", "No tabs below to close"),
                "info",
            );
            return;
        }
        for id in ids {
            self.close_tab(id);
        }
        let msg = if self.is_en() {
            format!("Closed {} tab(s) below", count)
        } else {
            format!("Đã đóng {} tab bên dưới", count)
        };
        self.send_toast(&msg, "info");
    }

    pub(super) fn close_duplicate_tabs(&mut self) {
        let ws_id = self.active_workspace_id.clone();
        let mut seen = std::collections::HashSet::new();
        if let Some(active) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if !active.url.starts_with("ferox://newtab") && !active.url.is_empty() {
                let norm = active.url.trim_end_matches('/').to_string();
                seen.insert(norm);
            }
        }
        let mut dup_ids = Vec::new();
        for t in &self.tabs {
            if t.id == self.active_tab_id {
                continue;
            }
            if !t.is_pinned && t.workspace_id != ws_id {
                continue;
            }
            if t.url.starts_with("ferox://newtab") || t.url.is_empty() {
                continue;
            }
            let norm = t.url.trim_end_matches('/').to_string();
            if !seen.insert(norm) && !t.is_pinned {
                dup_ids.push(t.id);
            }
        }
        let count = dup_ids.len();
        if count == 0 {
            self.send_toast(
                self.tr("Không tìm thấy tab trùng lặp", "No duplicate tabs found"),
                "info",
            );
            return;
        }
        for id in dup_ids {
            self.close_tab(id);
        }
        let msg = if self.is_en() {
            format!("Closed {} duplicate tab(s)", count)
        } else {
            format!("Đã đóng {} tab trùng lặp", count)
        };
        self.send_toast(&msg, "success");
    }

    pub(super) fn save_session(&mut self) {
        self.session_dirty = false;
        if self.is_secondary_window {
            return;
        }
        let session: Vec<StoredSessionTab> = self
            .tabs
            .iter()
            .filter(|t| !t.is_private)
            .map(|t| StoredSessionTab {
                title: t.title.clone(),
                url: t.url.clone(),
                is_pinned: t.is_pinned,
                is_active: t.id == self.active_tab_id,
                workspace_id: t.workspace_id.clone(),
                group_name: t.group_name.clone(),
                group_color: t.group_color.clone(),
            })
            .collect();
        let _ = self.storage.save_session_tabs(&session);
    }
}
