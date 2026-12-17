use std::time::Instant;

use super::BrowserApp;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayAnimPhase {
    FloatingOpen,
    FloatingClose,
    DockedOpen,
    DockedClose,
}

#[derive(Clone, Copy)]
struct OverlayAnim {
    phase: OverlayAnimPhase,
    started_at: Instant,
    duration_ms: f64,
    from_progress: f64,
    to_progress: f64,
}

#[derive(Clone, Copy)]
struct OverlayTiming {
    open_ms: f64,
    open_min_ms: f64,
    close_ms: f64,
    close_min_ms: f64,
    leave_grace_ms: u128,
}

const SIDEBAR_TIMING: OverlayTiming = OverlayTiming {
    open_ms: 180.0,
    open_min_ms: 70.0,
    close_ms: 140.0,
    close_min_ms: 60.0,
    leave_grace_ms: 140,
};

const TOP_CHROME_TIMING: OverlayTiming = OverlayTiming {
    open_ms: 160.0,
    open_min_ms: 65.0,
    close_ms: 130.0,
    close_min_ms: 55.0,
    leave_grace_ms: 180,
};

pub(super) struct FloatingOverlayState {
    pub hover_open: bool,
    pub leave_since: Option<Instant>,
    pub progress: f64,
    anim: Option<OverlayAnim>,
}

impl FloatingOverlayState {
    pub fn new(initial_visible: bool) -> Self {
        Self {
            hover_open: false,
            leave_since: None,
            progress: if initial_visible { 1.0 } else { 0.0 },
            anim: None,
        }
    }

    pub fn is_docked_opening(&self) -> bool {
        matches!(
            self.anim.map(|a| a.phase),
            Some(OverlayAnimPhase::DockedOpen)
        )
    }

    pub fn is_floating_or_animating(&self) -> bool {
        self.hover_open || self.anim.is_some()
    }

    fn begin_floating_open(&mut self, timing: OverlayTiming) -> bool {
        self.leave_since = None;
        if let Some(anim) = self.anim {
            if anim.phase == OverlayAnimPhase::FloatingOpen {
                return false;
            }
        } else if self.hover_open && self.progress >= 0.999 {
            return false;
        }
        let from = self.progress.clamp(0.0, 1.0);
        let duration_ms = (timing.open_ms * (1.0 - from)).max(timing.open_min_ms);
        self.hover_open = true;
        self.anim = Some(OverlayAnim {
            phase: OverlayAnimPhase::FloatingOpen,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 1.0,
        });
        true
    }

    fn begin_floating_close(&mut self, timing: OverlayTiming) -> bool {
        if let Some(anim) = self.anim {
            if anim.phase == OverlayAnimPhase::FloatingClose {
                return false;
            }
        } else if !self.hover_open {
            return false;
        }
        let from = self.progress.clamp(0.0, 1.0);
        let duration_ms = (timing.close_ms * from).max(timing.close_min_ms);
        self.anim = Some(OverlayAnim {
            phase: OverlayAnimPhase::FloatingClose,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 0.0,
        });
        true
    }

    fn reset_immediate(&mut self, collapsed: bool) {
        self.anim = None;
        self.hover_open = false;
        self.leave_since = None;
        self.progress = if collapsed { 0.0 } else { 1.0 };
    }

    /// Advances active animation by one frame; returns `Some(finished_phase)` when done.
    fn advance(&mut self) -> Option<OverlayAnimPhase> {
        let anim = self.anim?;
        let raw_t =
            (anim.started_at.elapsed().as_secs_f64() * 1000.0 / anim.duration_ms).clamp(0.0, 1.0);
        let eased = match anim.phase {
            OverlayAnimPhase::FloatingOpen | OverlayAnimPhase::DockedOpen => {
                1.0 - (1.0 - raw_t).powi(4)
            }
            OverlayAnimPhase::FloatingClose | OverlayAnimPhase::DockedClose => {
                1.0 - (1.0 - raw_t).powi(3)
            }
        };
        self.progress =
            (anim.from_progress + (anim.to_progress - anim.from_progress) * eased).clamp(0.0, 1.0);
        if raw_t >= 1.0 {
            self.anim = None;
            Some(anim.phase)
        } else {
            None
        }
    }
}

impl BrowserApp {
    pub(super) fn open_floating_sidebar(&mut self) {
        if !self.settings.sidebar_collapsed || self.window.is_fullscreen() {
            return;
        }
        if !self.sidebar_overlay.begin_floating_open(SIDEBAR_TIMING) {
            return;
        }
        self.window.start_sidebar_hover_timer();
        self.window.start_sidebar_anim_timer();
        self.mark_shell_dirty();
        self.flush_ui_updates();
        self.step_sidebar_animation();
    }

    fn start_closing_floating_sidebar(&mut self) {
        if !self.sidebar_overlay.begin_floating_close(SIDEBAR_TIMING) {
            return;
        }
        self.window.start_sidebar_anim_timer();
        self.step_sidebar_animation();
    }

    pub(super) fn hide_floating_sidebar_immediately(&mut self) {
        self.window.stop_sidebar_anim_timer();
        self.window.stop_sidebar_hover_timer();
        self.sidebar_overlay
            .reset_immediate(self.settings.sidebar_collapsed);
        self.update_shell_overlay();
        self.mark_shell_dirty();
    }

    pub(super) fn poll_floating_sidebar_hover(&mut self) {
        if !self.sidebar_overlay.hover_open {
            self.window.stop_sidebar_hover_timer();
            return;
        }
        let ctx_open = self
            .popup_kind
            .as_ref()
            .is_some_and(|k| k.keeps_sidebar_hover_open());
        let top_css = self.window.top_inset_css() + self.docked_chrome_height_css();
        let in_target = ctx_open || self.window.is_cursor_in_sidebar_area(top_css, 232.0, 16);
        if in_target {
            self.sidebar_overlay.leave_since = None;
            if matches!(
                self.sidebar_overlay.anim.map(|a| a.phase),
                Some(OverlayAnimPhase::FloatingClose)
            ) {
                self.open_floating_sidebar();
            }
            return;
        }
        match self.sidebar_overlay.leave_since {
            None => self.sidebar_overlay.leave_since = Some(Instant::now()),
            Some(since) if since.elapsed().as_millis() >= SIDEBAR_TIMING.leave_grace_ms => {
                self.start_closing_floating_sidebar();
            }
            _ => {}
        }
    }

    pub(super) fn step_sidebar_animation(&mut self) {
        if self.sidebar_overlay.anim.is_none() {
            self.window.stop_sidebar_anim_timer();
            return;
        }
        let finished = self.sidebar_overlay.advance();
        self.update_shell_overlay();

        if let Some(phase) = finished {
            self.window.stop_sidebar_anim_timer();
            match phase {
                OverlayAnimPhase::FloatingClose | OverlayAnimPhase::DockedClose => {
                    self.window.stop_sidebar_hover_timer();
                    self.sidebar_overlay.reset_immediate(true);
                    self.update_shell_overlay();
                    self.mark_shell_dirty();
                }
                OverlayAnimPhase::DockedOpen => {
                    self.sidebar_overlay.progress = 1.0;
                    self.update_layout();
                    self.mark_shell_dirty();
                }
                OverlayAnimPhase::FloatingOpen => {
                    self.sidebar_overlay.progress = 1.0;
                    self.update_shell_overlay();
                }
            }
        }
    }

    pub(super) fn toggle_sidebar(&mut self) {
        self.window.stop_sidebar_anim_timer();
        self.window.stop_sidebar_hover_timer();
        self.sidebar_overlay.anim = None;
        self.sidebar_overlay.leave_since = None;

        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        let _ = self.storage.save_settings(&self.settings);

        if self.settings.sidebar_collapsed {
            self.sidebar_overlay.hover_open = true;
            self.sidebar_overlay.progress = 1.0;
            self.sidebar_overlay.anim = Some(OverlayAnim {
                phase: OverlayAnimPhase::DockedClose,
                started_at: Instant::now(),
                duration_ms: SIDEBAR_TIMING.close_ms,
                from_progress: 1.0,
                to_progress: 0.0,
            });
            self.update_layout();
            self.window.start_sidebar_anim_timer();
            self.mark_shell_dirty();
            self.flush_ui_updates();
            self.step_sidebar_animation();
        } else {
            let was_floating_open =
                self.sidebar_overlay.hover_open && self.sidebar_overlay.progress >= 0.85;
            self.sidebar_overlay.hover_open = false;
            if was_floating_open {
                self.sidebar_overlay.progress = 1.0;
                self.update_layout();
                self.mark_shell_dirty();
                self.flush_ui_updates();
            } else {
                let from = self.sidebar_overlay.progress.clamp(0.0, 1.0);
                self.sidebar_overlay.anim = Some(OverlayAnim {
                    phase: OverlayAnimPhase::DockedOpen,
                    started_at: Instant::now(),
                    duration_ms: (SIDEBAR_TIMING.open_ms * (1.0 - from))
                        .max(SIDEBAR_TIMING.open_min_ms),
                    from_progress: from,
                    to_progress: 1.0,
                });
                self.window.start_sidebar_anim_timer();
                self.mark_shell_dirty();
                self.flush_ui_updates();
                self.step_sidebar_animation();
            }
        }
    }

    pub(super) fn open_floating_top_chrome(&mut self) {
        if !self.settings.auto_hide_top_bar || self.window.is_fullscreen() {
            return;
        }
        if !self.top_chrome_overlay.begin_floating_open(TOP_CHROME_TIMING) {
            return;
        }
        self.window.start_top_chrome_hover_timer();
        self.window.start_top_chrome_anim_timer();
        self.mark_shell_dirty();
        self.flush_ui_updates();
        self.step_top_chrome_animation();
    }

    fn start_closing_floating_top_chrome(&mut self) {
        if !self.top_chrome_overlay.begin_floating_close(TOP_CHROME_TIMING) {
            return;
        }
        self.window.start_top_chrome_anim_timer();
        self.step_top_chrome_animation();
    }

    pub(super) fn hide_floating_top_chrome_immediately(&mut self) {
        self.window.stop_top_chrome_anim_timer();
        self.window.stop_top_chrome_hover_timer();
        self.top_chrome_overlay
            .reset_immediate(self.settings.auto_hide_top_bar);
        self.chrome_input_focused = false;
        self.update_shell_overlay();
        self.mark_shell_dirty();
    }

    pub(super) fn poll_floating_top_chrome_hover(&mut self) {
        if !self.top_chrome_overlay.hover_open {
            self.window.stop_top_chrome_hover_timer();
            return;
        }
        let keep_open = self.chrome_input_focused
            || self.find_bar_open
            || self.popup_kind.is_some()
            || self
                .window
                .is_cursor_in_top_chrome_area(self.full_chrome_height_css(), 16);
        if keep_open {
            self.top_chrome_overlay.leave_since = None;
            if matches!(
                self.top_chrome_overlay.anim.map(|a| a.phase),
                Some(OverlayAnimPhase::FloatingClose)
            ) {
                self.open_floating_top_chrome();
            }
            return;
        }
        match self.top_chrome_overlay.leave_since {
            None => self.top_chrome_overlay.leave_since = Some(Instant::now()),
            Some(since) if since.elapsed().as_millis() >= TOP_CHROME_TIMING.leave_grace_ms => {
                self.start_closing_floating_top_chrome();
            }
            _ => {}
        }
    }

    pub(super) fn step_top_chrome_animation(&mut self) {
        if self.top_chrome_overlay.anim.is_none() {
            self.window.stop_top_chrome_anim_timer();
            return;
        }
        let finished = self.top_chrome_overlay.advance();
        self.update_shell_overlay();

        if let Some(phase) = finished {
            self.window.stop_top_chrome_anim_timer();
            match phase {
                OverlayAnimPhase::FloatingClose | OverlayAnimPhase::DockedClose => {
                    self.window.stop_top_chrome_hover_timer();
                    self.top_chrome_overlay.reset_immediate(true);
                    self.update_shell_overlay();
                    self.mark_shell_dirty();
                }
                OverlayAnimPhase::FloatingOpen | OverlayAnimPhase::DockedOpen => {
                    self.top_chrome_overlay.progress = 1.0;
                    self.update_shell_overlay();
                }
            }
        }
    }

    pub(super) fn toggle_auto_hide_top_bar(&mut self) {
        self.window.stop_top_chrome_anim_timer();
        self.window.stop_top_chrome_hover_timer();
        self.settings.auto_hide_top_bar = !self.settings.auto_hide_top_bar;
        let _ = self.storage.save_settings(&self.settings);
        self.top_chrome_overlay
            .reset_immediate(self.settings.auto_hide_top_bar);
        self.chrome_input_focused = false;

        self.update_layout();
        self.mark_shell_dirty();
        self.flush_ui_updates();
        self.refresh_open_internal_pages("settings");
    }
}
