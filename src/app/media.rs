use std::time::Instant;

use crate::ipc::MediaSessionInfo;
use crate::media_bridge::{
    build_enter_miniplayer_script, build_media_action_script, build_media_exit_miniplayer_script,
    build_media_snapshot_script,
};
use crate::util::extract_host;
use crate::webview::{
    close_controller, ensure_webview_resumed, execute_media_exit_script_and_close,
    execute_media_script, execute_script, set_controller_bounds, set_controller_visible,
    set_memory_target_low, set_muted,
};

use super::popups::PopupKind;
use super::BrowserApp;

impl BrowserApp {
    pub(super) fn sync_miniplayer_tab_hosting(&self) {
        if self.miniplayer_reparented {
            return;
        }
        let Some(mp_id) = self.miniplayer_tab_id else {
            return;
        };
        let main_visible = !self.window.is_minimized() && self.is_tab_visible_in_main(mp_id);
        if let Some(tab) = self.tabs.iter().find(|t| t.id == mp_id) {
            if tab.controller.is_some() {
                if main_visible {
                    tab.restore_from_miniplayer_bg(&self.window);
                } else {
                    tab.move_to_miniplayer_bg(&self.window);
                }
                tab.set_visible_cached(true);
            }
        }
    }

    pub(super) fn collect_media_sessions(&self) -> Vec<MediaSessionInfo> {
        let mut sessions = Vec::new();
        for t in &self.tabs {
            let in_mp = self.miniplayer_tab_id == Some(t.id);
            if let Some(ref snap) = t.media_snapshot {
                sessions.push(MediaSessionInfo {
                    tab_id: t.id,
                    tab_title: t.title.clone(),
                    host: extract_host(&t.url),
                    favicon_url: t.favicon_url.clone(),
                    title: if snap.title.is_empty() {
                        t.title.clone()
                    } else {
                        snap.title.clone()
                    },
                    artist: snap.artist.clone(),
                    has_video: snap.has_video,
                    is_playing: snap.is_playing,
                    is_muted: t.is_muted || snap.is_muted,
                    volume: snap.volume,
                    playback_rate: snap.playback_rate,
                    current_time: snap.current_time,
                    duration: snap.duration,
                    is_live: snap.is_live,
                    in_miniplayer: in_mp,
                });
            } else if t.is_playing_audio || in_mp {
                sessions.push(MediaSessionInfo {
                    tab_id: t.id,
                    tab_title: t.title.clone(),
                    host: extract_host(&t.url),
                    favicon_url: t.favicon_url.clone(),
                    title: t.title.clone(),
                    artist: String::new(),
                    has_video: false,
                    is_playing: t.is_playing_audio,
                    is_muted: t.is_muted,
                    volume: 1.0,
                    playback_rate: 1.0,
                    current_time: 0.0,
                    duration: 0.0,
                    is_live: false,
                    in_miniplayer: in_mp,
                });
            }
        }
        sessions.sort_by(|a, b| {
            b.in_miniplayer
                .cmp(&a.in_miniplayer)
                .then_with(|| b.is_playing.cmp(&a.is_playing))
                .then_with(|| (b.tab_id == self.active_tab_id).cmp(&(a.tab_id == self.active_tab_id)))
        });
        sessions
    }

    pub(super) fn query_tab_media(&self, tab_id: u64) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
            if t.is_sleeping || t.url.starts_with("ferox://") {
                return;
            }
            if let Some(wv) = &t.webview {
                let script = build_media_snapshot_script(&t.internal_sym_key);
                execute_media_script(wv, &script, tab_id, self.tx.clone());
            }
        }
    }

    pub(super) fn poll_media_states(&self) {
        let popup_open = self.popup_kind == Some(PopupKind::Media);
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.is_sleeping
                    && !t.url.starts_with("ferox://")
                    && (popup_open
                        || t.is_playing_audio
                        || t.media_snapshot.is_some()
                        || self.miniplayer_tab_id == Some(t.id))
            })
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.query_tab_media(id);
        }
    }

    pub(super) fn sync_media_poll_timer(&self) {
        let any_playing = self.tabs.iter().any(|t| {
            !t.is_sleeping
                && (t.is_playing_audio || t.media_snapshot.as_ref().is_some_and(|s| s.is_playing))
        });
        if self.miniplayer_tab_id.is_some()
            || self.popup_kind == Some(PopupKind::Media)
            || any_playing
        {
            self.window.start_media_poll_timer();
        } else {
            self.window.stop_media_poll_timer();
        }
    }

    pub(super) fn open_media_controls_popup(&mut self) {
        let (cw, _) = self.window.client_size();
        let scale = self.window.dpi_scale();
        let client_w_css = (cw as f64) / scale;
        let anchor_x = (client_w_css - 420.0).max(12.0);
        let anchor_y = self.window.top_inset_css() + self.full_chrome_height_css() + 2.0;
        self.open_ui_popup("media", anchor_x, anchor_y, 380.0, 280.0);
    }

    pub(super) fn handle_media_control(&mut self, tab_id: u64, action: &str, value: f64) {
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        if action == "toggle_mute" {
            let dom_muted = self.tabs[pos]
                .media_snapshot
                .as_ref()
                .is_some_and(|s| s.is_muted);
            let effective_muted = self.tabs[pos].is_muted || dom_muted;
            let next_muted = !effective_muted;
            self.tabs[pos].is_muted = next_muted;
            if let Some(wv) = &self.tabs[pos].webview {
                set_muted(wv, next_muted);
                if !next_muted && dom_muted {
                    let script = build_media_action_script(
                        &self.tabs[pos].internal_sym_key,
                        "set_muted",
                        0.0,
                    );
                    execute_media_script(wv, &script, tab_id, self.tx.clone());
                }
            }
            self.sync_media_poll_timer();
            self.mark_shell_dirty();
            return;
        }
        if action == "set_volume" {
            let next_muted = value <= 0.001;
            self.tabs[pos].is_muted = next_muted;
            if let Some(wv) = &self.tabs[pos].webview {
                set_muted(wv, next_muted);
            }
        }
        if let Some(wv) = &self.tabs[pos].webview {
            let script =
                build_media_action_script(&self.tabs[pos].internal_sym_key, action, value);
            execute_media_script(wv, &script, tab_id, self.tx.clone());
        }
        self.sync_media_poll_timer();
        self.mark_shell_dirty();
    }

    pub(super) fn enter_miniplayer(&mut self, tab_id: u64) {
        if let Some(prev_id) = self.miniplayer_tab_id {
            if prev_id == tab_id {
                self.window.raise_miniplayer();
                return;
            }
            self.exit_miniplayer(false, false);
        }

        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        if self.tabs[pos].url.starts_with("ferox://") {
            let msg = self.tr(
                "Miniplayer chỉ hỗ trợ tab web có video",
                "Miniplayer works on web tabs with video",
            );
            self.send_toast(msg, "info");
            return;
        }
        if self.tabs[pos].is_sleeping || self.tabs[pos].controller.is_none() {
            self.wake_tab_sync(tab_id);
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        tab.last_active = Instant::now();
        if let Some(wv) = &tab.webview {
            ensure_webview_resumed(wv);
            set_memory_target_low(wv, false);
        }

        if let Some(prev) = self.miniplayer_popup_ctrl.take() {
            close_controller(prev);
        }
        self.miniplayer_reparented = false;

        let nonce = crate::security::generate_nonce_u64();
        self.miniplayer_nonce = nonce;
        *self
            .miniplayer_pending
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((tab_id, nonce));

        let (_cw, _ch, is_pinned) = self.window.show_miniplayer();
        let lang_en = self.is_en();

        self.miniplayer_tab_id = Some(tab_id);
        self.sync_miniplayer_tab_hosting();

        if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
            if let Some(wv) = &tab.webview {
                let script =
                    build_enter_miniplayer_script(&tab.internal_sym_key, nonce, is_pinned, lang_en);
                execute_media_script(wv, &script, tab_id, self.tx.clone());
            }
        }

        self.update_layout();
        self.sync_media_poll_timer();
        self.mark_shell_dirty();
        self.push_popup_state_update();
    }

    pub(super) fn exit_miniplayer(&mut self, pause: bool, focus_tab: bool) {
        let Some(tab_id) = self.miniplayer_tab_id.take() else {
            return;
        };
        self.miniplayer_nonce = 0;
        *self.miniplayer_pending.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.miniplayer_reparented = false;
        self.miniplayer_auto_opened = false;
        let popup_ctrl = self.miniplayer_popup_ctrl.take();

        self.window.hide_miniplayer();

        let visible = self.is_tab_visible_in_main(tab_id);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.reparent_to_main_content(&self.window);
            if let Some(ctrl) = &tab.controller {
                set_controller_visible(ctrl, visible);
                tab.is_visible.set(visible);
            }
            if let Some(wv) = &tab.webview {
                if pause {
                    let pause_script =
                        build_media_action_script(&tab.internal_sym_key, "pause", 0.0);
                    execute_script(wv, &pause_script);
                    tab.is_playing_audio = false;
                    if let Some(snap) = tab.media_snapshot.as_mut() {
                        snap.is_playing = false;
                    }
                }
                let exit_script = build_media_exit_miniplayer_script(&tab.internal_sym_key);
                execute_media_exit_script_and_close(
                    wv,
                    &exit_script,
                    tab_id,
                    self.tx.clone(),
                    popup_ctrl,
                );
            } else if let Some(ctrl) = popup_ctrl {
                close_controller(ctrl);
            }
        } else if let Some(ctrl) = popup_ctrl {
            close_controller(ctrl);
        }
        if focus_tab {
            self.window.restore_and_focus_main();
            if self.tabs.iter().any(|t| t.id == tab_id) {
                self.switch_tab(tab_id);
            }
        } else {
            self.update_layout();
        }
        self.sync_media_poll_timer();
        self.mark_shell_dirty();
        self.push_popup_state_update();
    }

    pub(super) fn toggle_miniplayer(&mut self, explicit_tab_id: Option<u64>) {
        self.miniplayer_auto_opened = false;
        if let Some(current_mp) = self.miniplayer_tab_id {
            if explicit_tab_id.is_none() || explicit_tab_id == Some(current_mp) {
                self.exit_miniplayer(false, true);
                return;
            }
        }
        let target = explicit_tab_id
            .or_else(|| {
                self.tabs
                    .iter()
                    .find(|t| {
                        t.id == self.active_tab_id
                            && !t.url.starts_with("ferox://")
                            && (t.media_snapshot.as_ref().is_some_and(|s| s.has_video)
                                || t.is_playing_audio)
                    })
                    .map(|t| t.id)
            })
            .or_else(|| {
                self.tabs
                    .iter()
                    .find(|t| {
                        !t.is_sleeping
                            && !t.url.starts_with("ferox://")
                            && t.media_snapshot
                                .as_ref()
                                .is_some_and(|s| s.has_video && s.is_playing)
                    })
                    .map(|t| t.id)
            })
            .or_else(|| {
                self.tabs
                    .iter()
                    .find(|t| {
                        !t.is_sleeping
                            && !t.url.starts_with("ferox://")
                            && (t.media_snapshot.as_ref().is_some_and(|s| s.has_video)
                                || t.is_playing_audio)
                    })
                    .map(|t| t.id)
            });

        if let Some(tid) = target {
            self.enter_miniplayer(tid);
        } else {
            let msg = self.tr(
                "Không có tab video nào để mở Miniplayer",
                "No video tab found for Miniplayer",
            );
            self.send_toast(msg, "info");
        }
    }

    pub fn handle_miniplayer_resize(&mut self, content_w: i32, content_h: i32) {
        if let Some(mp_ctrl) = &self.miniplayer_popup_ctrl {
            set_controller_bounds(mp_ctrl, content_w, content_h);
            return;
        }
        if !self.miniplayer_reparented {
            return;
        }
        let Some(tid) = self.miniplayer_tab_id else {
            return;
        };
        if let Some(tab) = self.tabs.iter().find(|t| t.id == tid) {
            if let Some(ctrl) = &tab.controller {
                set_controller_bounds(ctrl, content_w, content_h);
            }
        }
    }
}
