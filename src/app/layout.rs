use crate::webview::{set_controller_bounds, set_controller_visible};

use super::BrowserApp;

impl BrowserApp {
    pub(super) fn full_chrome_height_css(&self) -> f64 {
        let mut h = 44.0;
        if self.settings.show_bookmarks_bar {
            h += 30.0;
        }
        if self.find_bar_open {
            h += 40.0;
        }
        h
    }

    pub(super) fn top_offset_for_content_css(&self) -> f64 {
        if self.window.is_fullscreen() {
            0.0
        } else if self.settings.auto_hide_top_bar {
            5.0
        } else {
            self.full_chrome_height_css()
        }
    }

    pub(super) fn visible_chrome_height_css(&self) -> f64 {
        if self.window.is_fullscreen() {
            0.0
        } else if !self.settings.auto_hide_top_bar || self.top_chrome_overlay.is_floating_or_animating() {
            self.full_chrome_height_css()
        } else {
            0.0
        }
    }

    pub(super) fn docked_chrome_height_css(&self) -> f64 {
        if self.window.is_fullscreen() || self.settings.auto_hide_top_bar {
            0.0
        } else {
            self.full_chrome_height_css()
        }
    }

    pub(super) fn docked_sidebar_width_css(&self) -> f64 {
        if self.window.is_fullscreen()
            || self.settings.sidebar_collapsed
            || self.sidebar_overlay.is_docked_opening()
        {
            0.0
        } else {
            232.0
        }
    }

    fn visual_shell_overlay_px(&self) -> (i32, i32, bool, bool) {
        if self.window.is_fullscreen() {
            return (0, 0, false, false);
        }
        let scale = self.window.dpi_scale();
        let (w, h) = self.window.client_size();
        let top_inset_px = (self.window.top_inset_css() * scale).round() as i32;
        let max_shell_h = (h - top_inset_px).max(1);
        let max_sidebar_w = (w - 200).max(0);

        let full_h = ((self.full_chrome_height_css() * scale).round() as i32).min(max_shell_h);
        let chrome_vis_px = if !self.settings.auto_hide_top_bar {
            full_h
        } else {
            ((full_h as f64) * self.top_chrome_overlay.progress.clamp(0.0, 1.0)).round() as i32
        };

        let full_w = ((232.0 * scale).round() as i32).min(max_sidebar_w);
        let sidebar_vis_px =
            if !self.settings.sidebar_collapsed && !self.sidebar_overlay.is_docked_opening() {
                full_w
            } else {
                ((full_w as f64) * self.sidebar_overlay.progress.clamp(0.0, 1.0)).round() as i32
            };

        let show_top_edge = self.settings.auto_hide_top_bar
            && !self.top_chrome_overlay.is_floating_or_animating()
            && chrome_vis_px <= 0;
        let show_edge_trigger = self.settings.sidebar_collapsed
            && !self.sidebar_overlay.is_floating_or_animating()
            && sidebar_vis_px <= 0;
        (chrome_vis_px, sidebar_vis_px, show_top_edge, show_edge_trigger)
    }

    pub(super) fn update_shell_overlay(&self) {
        if self.is_locked {
            self.window.set_lock_screen(true);
            return;
        }
        let (chrome_vis_px, sidebar_vis_px, show_top_edge, show_edge_trigger) =
            self.visual_shell_overlay_px();
        self.window.apply_shell_overlay(
            self.docked_chrome_height_css(),
            self.docked_sidebar_width_css(),
            chrome_vis_px,
            sidebar_vis_px,
            show_top_edge,
            show_edge_trigger,
        );
    }

    pub(super) fn active_split_pair(&self) -> Option<(u64, u64)> {
        let (l, r) = self.split_pair?;
        if l == r || (self.active_tab_id != l && self.active_tab_id != r) {
            return None;
        }
        if self.tabs.iter().any(|t| t.id == l) && self.tabs.iter().any(|t| t.id == r) {
            Some((l, r))
        } else {
            None
        }
    }

    pub(super) fn tab_matches_visible(
        tab_id: u64,
        active_tab_id: u64,
        split_pair: Option<(u64, u64)>,
    ) -> bool {
        match split_pair {
            Some((l, r)) => tab_id == l || tab_id == r,
            None => tab_id == active_tab_id,
        }
    }

    pub(super) fn is_tab_visible_in_main(&self, tab_id: u64) -> bool {
        Self::tab_matches_visible(tab_id, self.active_tab_id, self.active_split_pair())
    }

    pub(super) fn layout_content_panes(&self, content_w: i32, content_h: i32) {
        self.sync_miniplayer_tab_hosting();
        let light = self.settings.theme == "light";
        let accent = self.active_workspace_color();
        let mp_lang_en = self.is_en();
        if let Some((l, r)) = self.active_split_pair() {
            let scale = self.window.dpi_scale();
            let top_bar = (2.0 * scale).round().max(2.0) as i32;
            let splitter_w = (6.0 * scale).round().max(5.0) as i32;
            let avail_w = (content_w - splitter_w).max(200);
            let min_pane = 180.min(avail_w / 2);
            let split_x = ((avail_w as f64) * self.split_ratio)
                .round()
                .clamp(min_pane as f64, (avail_w - min_pane) as f64) as i32;
            let right_x = split_x + splitter_w;

            if let Some(left_tab) = self.tabs.iter().find(|t| t.id == l) {
                if !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(l)) {
                    left_tab.set_bounds_rect_cached(0, top_bar, split_x, content_h.max(top_bar + 1));
                    left_tab.set_visible_cached(true);
                }
            }
            if let Some(right_tab) = self.tabs.iter().find(|t| t.id == r) {
                if !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(r)) {
                    right_tab.set_bounds_rect_cached(
                        right_x,
                        top_bar,
                        content_w.max(right_x + 1),
                        content_h.max(top_bar + 1),
                    );
                    right_tab.set_visible_cached(true);
                }
            }
            self.window.update_split_chrome(
                true,
                split_x,
                splitter_w,
                content_h,
                self.active_tab_id == l,
                accent,
                light,
                false,
                mp_lang_en,
            );
        } else {
            let show_mp_placeholder =
                self.miniplayer_reparented && self.miniplayer_tab_id == Some(self.active_tab_id);
            self.window.update_split_chrome(
                false,
                0,
                0,
                content_h,
                true,
                accent,
                light,
                show_mp_placeholder,
                mp_lang_en,
            );
            if !show_mp_placeholder {
                if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                    tab.set_bounds_rect_cached(0, 0, content_w.max(1), content_h.max(1));
                }
            }
        }
    }

    fn panel_width_css(&self) -> f64 {
        if self.side_panel_open {
            360.0
        } else {
            0.0
        }
    }

    pub(super) fn compute_layout_metrics(&self) -> (i32, i32, i32, i32, i32) {
        self.window.layout_panes(
            self.docked_chrome_height_css(),
            self.docked_sidebar_width_css(),
            self.settings.auto_hide_top_bar,
            self.settings.sidebar_collapsed,
            self.panel_width_css(),
        )
    }

    pub(super) fn update_layout(&self) {
        let (w, shell_h, _, content_w, content_h) = self.compute_layout_metrics();
        let shell_bounds = (w, shell_h.max(1));
        if self.last_shell_bounds.get() != shell_bounds {
            set_controller_bounds(&self.shell_ctrl, shell_bounds.0, shell_bounds.1);
            self.last_shell_bounds.set(shell_bounds);
        }
        if self.is_locked {
            set_controller_visible(&self.shell_ctrl, true);
            for t in &self.tabs {
                t.set_visible_cached(false);
            }
            if let Some(ctrl) = &self.side_panel_ctrl {
                set_controller_visible(ctrl, false);
            }
            self.window.set_lock_screen(true);
            return;
        }
        set_controller_visible(&self.shell_ctrl, !self.window.is_fullscreen());
        self.layout_content_panes(content_w, content_h);
        self.update_shell_overlay();
        if self.side_panel_open {
            if let Some(ctrl) = &self.side_panel_ctrl {
                let (pw, ph) = self.window.panel_content_size();
                set_controller_bounds(ctrl, pw, ph);
                set_controller_visible(ctrl, true);
            }
        }
    }

    pub(super) fn dismiss_floating_overlays(&mut self) {
        if self.sidebar_overlay.is_floating_or_animating() {
            self.hide_floating_sidebar_immediately();
        }
        if self.top_chrome_overlay.is_floating_or_animating() {
            self.hide_floating_top_chrome_immediately();
        }
    }

    pub(super) fn dismiss_overlays_and_reposition_glance(&mut self) {
        self.dismiss_floating_overlays();
        if let Some((gw, gh)) = self.window.reposition_glance_if_visible() {
            if let Some(ctrl) = &self.glance_ctrl {
                set_controller_bounds(ctrl, gw, gh);
            }
        }
    }

    pub fn handle_live_resize(&mut self, force_push_state: bool) {
        self.dismiss_floating_overlays();
        self.update_layout();
        if let Some((gw, gh)) = self.window.reposition_glance_if_visible() {
            if let Some(ctrl) = &self.glance_ctrl {
                set_controller_bounds(ctrl, gw, gh);
            }
        }
        let is_max = self.window.is_maximized();
        if force_push_state || is_max != self.last_maximized {
            self.last_maximized = is_max;
            self.mark_shell_dirty();
            self.flush_ui_updates();
        }
    }
}
