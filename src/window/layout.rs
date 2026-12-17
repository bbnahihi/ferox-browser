pub(super) type LayoutKey = (i32, i32, i32, i32, i32, i32, i32, i32, i32, i32);
pub(super) type OverlayKey = (i32, i32, i32, i32, i32, i32, bool, bool, bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DockedLayoutMetrics {
    pub shell_h: i32,
    pub docked_chrome_h: i32,
    pub docked_sidebar_w: i32,
    pub content_x: i32,
    pub content_y: i32,
    pub content_w: i32,
    pub content_h: i32,
    pub panel_w: i32,
    pub panel_x: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct OverlayState {
    pub is_overlay: bool,
    pub chrome_vis: i32,
    pub sidebar_vis: i32,
    pub top_edge_h: i32,
    pub edge_w: i32,
    pub edge_y: i32,
    pub edge_h: i32,
}

#[inline]
fn hover_strip_px(scale: f64) -> i32 {
    (5.0 * scale).round().max(4.0) as i32
}

#[inline]
fn docked_chrome_px(shell_h: i32, scale: f64, is_fullscreen: bool, height_css: f64) -> i32 {
    if is_fullscreen || height_css <= 0.0 {
        0
    } else {
        ((height_css * scale).round() as i32).min(shell_h)
    }
}

#[inline]
fn docked_sidebar_px(w: i32, scale: f64, is_fullscreen: bool, width_css: f64) -> i32 {
    if is_fullscreen || width_css <= 0.0 {
        0
    } else {
        ((width_css * scale).round() as i32).min((w - 200).max(0))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_docked_layout(
    w: i32,
    h: i32,
    scale: f64,
    top_inset_px: i32,
    is_fullscreen: bool,
    docked_chrome_height_css: f64,
    docked_sidebar_width_css: f64,
    auto_hide_top_bar: bool,
    sidebar_collapsed: bool,
    panel_width_css: f64,
) -> DockedLayoutMetrics {
    let shell_h = (h - top_inset_px).max(1);
    let docked_chrome_h = docked_chrome_px(shell_h, scale, is_fullscreen, docked_chrome_height_css);
    let top_slot_h = if !is_fullscreen && docked_chrome_h == 0 && auto_hide_top_bar {
        hover_strip_px(scale)
    } else {
        0
    };
    let content_y = top_inset_px + if docked_chrome_h > 0 { docked_chrome_h } else { top_slot_h };
    let content_h = (h - content_y).max(1);

    let docked_sidebar_w = docked_sidebar_px(w, scale, is_fullscreen, docked_sidebar_width_css);
    let left_slot_w = if !is_fullscreen && docked_sidebar_w == 0 && sidebar_collapsed {
        hover_strip_px(scale)
    } else {
        0
    };
    let content_x = if docked_sidebar_w > 0 {
        docked_sidebar_w
    } else {
        left_slot_w
    };
    let panel_w = if is_fullscreen || panel_width_css <= 0.0 {
        0
    } else {
        ((panel_width_css * scale).round() as i32).min((w - content_x - 260).max(0))
    };
    let content_w = (w - content_x - panel_w).max(1);
    let panel_x = content_x + content_w;

    DockedLayoutMetrics {
        shell_h,
        docked_chrome_h,
        docked_sidebar_w,
        content_x,
        content_y,
        content_w,
        content_h,
        panel_w,
        panel_x,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_overlay_state(
    w: i32,
    h: i32,
    scale: f64,
    top_inset_px: i32,
    is_fullscreen: bool,
    docked_chrome_height_css: f64,
    docked_sidebar_width_css: f64,
    chrome_vis_px: i32,
    sidebar_vis_px: i32,
    show_top_edge: bool,
    show_edge_trigger: bool,
) -> OverlayState {
    let shell_h = (h - top_inset_px).max(1);
    let docked_chrome_h = docked_chrome_px(shell_h, scale, is_fullscreen, docked_chrome_height_css);
    let docked_sidebar_w = docked_sidebar_px(w, scale, is_fullscreen, docked_sidebar_width_css);
    let chrome_vis = if is_fullscreen {
        0
    } else {
        chrome_vis_px.clamp(0, shell_h)
    };
    let sidebar_vis = if is_fullscreen {
        0
    } else {
        sidebar_vis_px.clamp(0, (w - 200).max(0))
    };
    let is_overlay =
        !is_fullscreen && (chrome_vis > docked_chrome_h || sidebar_vis > docked_sidebar_w);
    let top_edge_h = if !is_fullscreen && chrome_vis == 0 && show_top_edge {
        hover_strip_px(scale)
    } else {
        0
    };
    let edge_w = if !is_fullscreen && sidebar_vis == 0 && show_edge_trigger {
        hover_strip_px(scale)
    } else {
        0
    };
    let edge_y = top_inset_px + chrome_vis.max(top_edge_h);
    let edge_h = (h - edge_y).max(1);

    OverlayState {
        is_overlay,
        chrome_vis,
        sidebar_vis,
        top_edge_h,
        edge_w,
        edge_y,
        edge_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docked_layout_is_invariant_during_floating_hover() {
        let hidden = compute_docked_layout(1360, 860, 1.0, 0, false, 0.0, 0.0, true, true, 0.0);
        let hovered = compute_overlay_state(1360, 860, 1.0, 0, false, 0.0, 0.0, 44, 232, true, true);
        let still_docked =
            compute_docked_layout(1360, 860, 1.0, 0, false, 0.0, 0.0, true, true, 0.0);

        assert_eq!(hidden, still_docked);
        assert_eq!(hidden.content_x, 5);
        assert_eq!(hidden.content_y, 5);
        assert_eq!(hidden.content_w, 1355);
        assert_eq!(hidden.content_h, 855);
        assert!(hovered.is_overlay);
        assert_eq!(hovered.chrome_vis, 44);
        assert_eq!(hovered.sidebar_vis, 232);
    }

    #[test]
    fn overlay_triggers_respect_floating_bars() {
        let resting =
            compute_overlay_state(1360, 860, 1.0, 0, false, 0.0, 232.0, 0, 232, true, false);
        assert!(!resting.is_overlay);
        assert_eq!(resting.top_edge_h, 5);
        assert_eq!(resting.edge_w, 0);

        let top_open =
            compute_overlay_state(1360, 860, 1.0, 0, false, 0.0, 0.0, 44, 0, false, true);
        assert!(top_open.is_overlay);
        assert_eq!(top_open.top_edge_h, 0);
        assert_eq!(top_open.edge_w, 5);
        assert_eq!(top_open.edge_y, 44);
        assert_eq!(top_open.edge_h, 816);
    }
}
