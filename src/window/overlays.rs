use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_MEDIUM, FW_SEMIBOLD,
    HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetWindow, GetWindowLongPtrW,
    GetWindowRect, IsChild, IsIconic, IsWindowVisible, PostMessageW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA,
    GWL_EXSTYLE, GW_OWNER, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
    HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    MINMAXINFO, SET_WINDOW_POS_FLAGS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WA_INACTIVE,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_GETMINMAXINFO, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCCREATE, WM_NCHITTEST,
    WM_NCLBUTTONDOWN, WM_PAINT, WM_SIZE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

fn clamp_miniplayer_rect(cur: RECT, work: RECT, min_w: i32, min_h: i32) -> (i32, i32, i32, i32) {
    let work_w = (work.right - work.left).max(min_w);
    let work_h = (work.bottom - work.top).max(min_h);
    let w = (cur.right - cur.left).clamp(min_w, work_w);
    let h = (cur.bottom - cur.top).clamp(min_h, work_h);
    let max_x = (work.right - w).max(work.left);
    let max_y = (work.bottom - h).max(work.top);
    let x = cur.left.clamp(work.left, max_x);
    let y = cur.top.clamp(work.top, max_y);
    (x, y, w, h)
}

unsafe fn is_child_or_owned_popup(parent: HWND, other: HWND) -> bool {
    if other.0.is_null() {
        return false;
    }
    if other == parent || IsChild(parent, other).as_bool() {
        return true;
    }
    if let Ok(owner) = GetWindow(other, GW_OWNER) {
        if owner == parent || IsChild(parent, owner).as_bool() {
            return true;
        }
    }
    false
}

use super::chrome_header::{
    create_ui_font, draw_header_button, fill_solid_rect, hit_test_rects, parse_hex_colorref,
    GlancePaintState, PanelPaintState, SplitPaintState,
};
use super::{
    hide_window_pos, hwnd_dpi_scale, unpack_lparam_xy, BrowserWindow, WM_APP_START_MP_DRAG,
};
use crate::events::{AppEvent, EventSender, GlanceAction, MiniplayerAction, PanelAction};

type MiniplayerResizeCallback = Box<dyn Fn(i32, i32)>;

thread_local! {
    static MINIPLAYER_RESIZE_CALLBACK: RefCell<Option<MiniplayerResizeCallback>> = const { RefCell::new(None) };
}

pub fn set_miniplayer_resize_callback(cb: MiniplayerResizeCallback) {
    MINIPLAYER_RESIZE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = Some(cb);
    });
}

pub fn clear_miniplayer_resize_callback() {
    MINIPLAYER_RESIZE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

fn invoke_miniplayer_resize_callback(w: i32, h: i32) {
    MINIPLAYER_RESIZE_CALLBACK.with(|cell| {
        if let Ok(borrow) = cell.try_borrow() {
            if let Some(cb) = borrow.as_ref() {
                cb(w, h);
            }
        }
    });
}

unsafe fn track_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = TrackMouseEvent(&mut tme);
}

pub(super) struct EdgeTriggerState {
    pub tx: EventSender,
    pub hover_event: fn() -> AppEvent,
}

pub(super) struct PopupState {
    pub tx: EventSender,
}

pub(super) struct ContentPaneState {
    pub paint: Rc<RefCell<SplitPaintState>>,
    pub tx: EventSender,
}

pub(super) struct SplitterState {
    pub tx: EventSender,
    pub hwnd_content: HWND,
    pub dragging: Cell<bool>,
    pub paint: Rc<RefCell<SplitPaintState>>,
}

impl BrowserWindow {
    fn popup_work_rect(&self) -> RECT {
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd_main, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                mi.rcWork
            } else {
                let mut main_rc = RECT::default();
                let _ = GetWindowRect(self.hwnd_main, &mut main_rc);
                main_rc
            }
        }
    }

    pub fn show_popup(
        &self,
        anchor_x_css: f64,
        anchor_y_css: f64,
        width_css: f64,
        height_css: f64,
        focus_popup: bool,
    ) -> (i32, i32) {
        let scale = self.dpi_scale();
        let work_rc = self.popup_work_rect();
        let max_h = (work_rc.bottom - work_rc.top - 16).max(80);
        let w = (width_css * scale).round().max(120.0) as i32;
        let h = ((height_css * scale).round().max(80.0) as i32).min(max_h);
        let mut pt = POINT {
            x: (anchor_x_css * scale).round() as i32,
            y: (anchor_y_css * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd_main, &mut pt);

            let mut main_rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_main, &mut main_rc);
            let right_lim = main_rc.right.min(work_rc.right) - 8;
            let left_lim = main_rc.left.max(work_rc.left) + 8;
            if pt.x + w > right_lim {
                pt.x = (right_lim - w).max(left_lim);
            }
            if pt.x < left_lim {
                pt.x = left_lim;
            }
            if pt.y + h > work_rc.bottom - 8 {
                pt.y = (work_rc.bottom - 8 - h).max(work_rc.top + 8);
            }
            if pt.y < work_rc.top + 8 {
                pt.y = work_rc.top + 8;
            }

            let _ = SetWindowPos(
                self.hwnd_popup,
                Some(HWND_TOP),
                pt.x,
                pt.y,
                w,
                h,
                if focus_popup {
                    SWP_NOZORDER
                } else {
                    SWP_NOACTIVATE | SWP_NOZORDER
                },
            );
            let _ = ShowWindow(
                self.hwnd_popup,
                if focus_popup { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
        }
        (w, h)
    }

    pub fn resize_popup(&self, width_css: f64, height_css: f64) -> (i32, i32) {
        let scale = self.dpi_scale();
        let work_rc = self.popup_work_rect();
        let max_h = (work_rc.bottom - work_rc.top - 16).max(80);
        let w = (width_css * scale).round().max(120.0) as i32;
        let h = ((height_css * scale).round().max(80.0) as i32).min(max_h);
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_popup, &mut rc);
            let mut main_rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_main, &mut main_rc);
            let right_lim = main_rc.right.min(work_rc.right) - 8;
            let left_lim = main_rc.left.max(work_rc.left) + 8;
            let mut x = rc.left;
            let mut y = rc.top;
            if x + w > right_lim {
                x = (right_lim - w).max(left_lim);
            }
            if x < left_lim {
                x = left_lim;
            }
            if y + h > work_rc.bottom - 8 {
                y = (work_rc.bottom - 8 - h).max(work_rc.top + 8);
            }
            if y < work_rc.top + 8 {
                y = work_rc.top + 8;
            }
            let _ = SetWindowPos(
                self.hwnd_popup,
                Some(HWND_TOP),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        (w, h)
    }

    pub fn hide_popup(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_popup, SW_HIDE);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_split_chrome(
        &self,
        active: bool,
        split_x: i32,
        splitter_w: i32,
        content_h: i32,
        active_is_left: bool,
        accent_hex: &str,
        light_theme: bool,
        miniplayer_placeholder: bool,
        miniplayer_lang_en: bool,
    ) {
        let next = SplitPaintState {
            split_active: active,
            split_x,
            splitter_w,
            active_is_left,
            accent_rgb: parse_hex_colorref(accent_hex),
            light_theme,
            miniplayer_placeholder,
            miniplayer_lang_en,
        };
        let changed = *self.split_paint.borrow() != next;
        *self.split_paint.borrow_mut() = next;

        unsafe {
            if active {
                let _ = SetWindowPos(
                    self.hwnd_splitter,
                    Some(HWND_TOP),
                    split_x,
                    0,
                    splitter_w.max(4),
                    content_h.max(1),
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            } else {
                hide_window_pos(self.hwnd_splitter);
            }
            if changed {
                let _ = InvalidateRect(Some(self.hwnd_content), None, true);
                if active {
                    let _ = InvalidateRect(Some(self.hwnd_splitter), None, true);
                }
            }
        }
    }

    unsafe fn sync_miniplayer_exstyle(&self, is_topmost: bool, currently_visible: bool) {
        let cur = GetWindowLongPtrW(self.hwnd_miniplayer, GWL_EXSTYLE) as u32;
        let next = if is_topmost {
            (cur | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0
        } else {
            (cur | WS_EX_APPWINDOW.0) & !WS_EX_TOOLWINDOW.0
        };
        if next != cur {
            if currently_visible {
                let _ = ShowWindow(self.hwnd_miniplayer, SW_HIDE);
            }
            SetWindowLongPtrW(self.hwnd_miniplayer, GWL_EXSTYLE, next as isize);
        }
    }

    pub fn show_miniplayer(&self) -> (i32, i32, bool) {
        unsafe {
            let scale = hwnd_dpi_scale(self.hwnd_main);
            // Always open a fresh Miniplayer session pinned on top so it cannot spawn buried behind the browser.
            {
                let mut st = self.miniplayer_paint.borrow_mut();
                st.is_topmost = true;
            }
            let was_visible = IsWindowVisible(self.hwnd_miniplayer).as_bool();
            self.sync_miniplayer_exstyle(true, was_visible);

            let (x, y, w, h) = if !self.miniplayer_positioned.replace(true) {
                let monitor = MonitorFromWindow(self.hwnd_main, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let (wx, wy, ww, wh) = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                    let w = mi.rcWork;
                    (w.left, w.top, w.right - w.left, w.bottom - w.top)
                } else {
                    (0, 0, 1280, 720)
                };
                let w = (480.0 * scale).round() as i32;
                let h = (270.0 * scale).round() as i32;
                let margin = (24.0 * scale).round() as i32;
                let x = (wx + ww - w - margin).max(wx);
                let y = (wy + wh - h - margin).max(wy);
                (x, y, w, h)
            } else {
                let mut cur = RECT::default();
                let _ = GetWindowRect(self.hwnd_miniplayer, &mut cur);
                let monitor = MonitorFromWindow(self.hwnd_miniplayer, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let work = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                    mi.rcWork
                } else {
                    RECT {
                        left: 0,
                        top: 0,
                        right: 1280,
                        bottom: 720,
                    }
                };
                let mp_scale = hwnd_dpi_scale(self.hwnd_miniplayer);
                let min_w = (260.0 * mp_scale).round() as i32;
                let min_h = (150.0 * mp_scale).round() as i32;
                clamp_miniplayer_rect(cur, work, min_w, min_h)
            };

            let _ = SetWindowPos(
                self.hwnd_miniplayer,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd_miniplayer, &mut rc);
            let mp_scale = hwnd_dpi_scale(self.hwnd_miniplayer);
            let (cw, ch) = layout_miniplayer_content_child(
                self.hwnd_miniplayer_content,
                self.hwnd_miniplayer_bg,
                rc.right - rc.left,
                rc.bottom - rc.top,
                mp_scale,
            );
            let _ = InvalidateRect(Some(self.hwnd_miniplayer), None, false);
            (cw, ch, true)
        }
    }

    pub fn raise_miniplayer(&self) {
        let is_topmost = self.miniplayer_paint.borrow().is_topmost;
        unsafe {
            if IsIconic(self.hwnd_miniplayer).as_bool() {
                let _ = ShowWindow(self.hwnd_miniplayer, SW_RESTORE);
            }
            if is_topmost {
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                // HWND_NOTOPMOST is a no-op when already non-topmost; use HWND_TOP + foreground to actually raise it.
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(self.hwnd_miniplayer);
            }
        }
    }

    pub fn miniplayer_content_size(&self) -> (i32, i32) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd_miniplayer_content, &mut rc);
            ((rc.right - rc.left).max(120), (rc.bottom - rc.top).max(80))
        }
    }

    pub fn is_miniplayer_topmost(&self) -> bool {
        self.miniplayer_paint.borrow().is_topmost
    }

    pub fn start_miniplayer_drag(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd_miniplayer),
                WM_APP_START_MP_DRAG,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    pub fn toggle_miniplayer_topmost(&self) -> bool {
        let next_top = {
            let mut st = self.miniplayer_paint.borrow_mut();
            st.is_topmost = !st.is_topmost;
            st.is_topmost
        };
        unsafe {
            let was_visible = IsWindowVisible(self.hwnd_miniplayer).as_bool();
            self.sync_miniplayer_exstyle(next_top, was_visible);
            let show_flag = if was_visible {
                SWP_SHOWWINDOW
            } else {
                SET_WINDOW_POS_FLAGS(0)
            };
            if next_top {
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | show_flag,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | show_flag,
                );
                // Keep the unpinned Miniplayer above the browser right when unpinned (and visible in Taskbar/Alt+Tab).
                if was_visible {
                    let _ = SetWindowPos(
                        self.hwnd_miniplayer,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    let _ = SetForegroundWindow(self.hwnd_miniplayer);
                }
            }
        }
        next_top
    }

    pub fn toggle_miniplayer_size(&self) {
        unsafe {
            let scale = hwnd_dpi_scale(self.hwnd_miniplayer);
            let is_large = {
                let mut st = self.miniplayer_paint.borrow_mut();
                st.is_large = !st.is_large;
                st.is_large
            };
            let (tw, th) = if is_large { (640.0, 360.0) } else { (480.0, 270.0) };
            let new_w = (tw * scale).round() as i32;
            let new_h = (th * scale).round() as i32;
            let mut wr = RECT::default();
            if GetWindowRect(self.hwnd_miniplayer, &mut wr).is_ok() {
                let mut nx = wr.right - new_w;
                let mut ny = wr.bottom - new_h;
                let hmon = MonitorFromWindow(self.hwnd_miniplayer, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    let work = mi.rcWork;
                    nx = nx.clamp(work.left, (work.right - new_w).max(work.left));
                    ny = ny.clamp(work.top, (work.bottom - new_h).max(work.top));
                }
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    None,
                    nx,
                    ny,
                    new_w,
                    new_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn hide_miniplayer(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_miniplayer, SW_HIDE);
        }
    }

    pub fn destroy_miniplayer(&self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd_miniplayer);
        }
    }

    fn glance_metrics(&self) -> (i32, i32, i32, i32, i32) {
        let (cw, ch) = self.client_size();
        let scale = self.dpi_scale();
        let w = (((cw as f64) * 0.84).round() as i32)
            .min((1120.0 * scale).round() as i32)
            .max(420.min(cw - 24).max(280));
        let h = (((ch as f64) * 0.84).round() as i32)
            .min((820.0 * scale).round() as i32)
            .max(320.min(ch - 24).max(240));
        let mut pt = POINT {
            x: (cw - w) / 2,
            y: (ch - h) / 2,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd_main, &mut pt);
        }
        let header_h = (40.0 * scale).round().max(34.0) as i32;
        (pt.x, pt.y, w, h, header_h)
    }

    pub fn show_glance(
        &self,
        title: &str,
        url: &str,
        light_theme: bool,
        lang_en: bool,
    ) -> (i32, i32) {
        {
            let mut st = self.glance_paint.borrow_mut();
            st.title = title.to_string();
            st.url = url.to_string();
            st.light_theme = light_theme;
            st.lang_en = lang_en;
            st.hover_btn = 0;
        }
        let (x, y, w, h, header_h) = self.glance_metrics();
        let ch = (h - header_h).max(120);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_glance_content,
                None,
                0,
                header_h,
                w,
                ch,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                self.hwnd_glance,
                Some(HWND_TOP),
                x,
                y,
                w,
                h,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.hwnd_glance);
            let _ = InvalidateRect(Some(self.hwnd_glance), None, false);
        }
        (w, ch)
    }

    pub fn update_glance_header(&self, title: &str, url: &str, light_theme: bool, lang_en: bool) {
        {
            let mut st = self.glance_paint.borrow_mut();
            st.title = title.to_string();
            st.url = url.to_string();
            st.light_theme = light_theme;
            st.lang_en = lang_en;
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd_glance), None, false);
        }
    }

    pub fn hide_glance(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_glance, SW_HIDE);
        }
    }

    pub fn is_glance_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd_glance).as_bool() }
    }

    pub fn reposition_glance_if_visible(&self) -> Option<(i32, i32)> {
        if !self.is_glance_visible() {
            return None;
        }
        let (x, y, w, h, header_h) = self.glance_metrics();
        let ch = (h - header_h).max(120);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_glance,
                None,
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                self.hwnd_glance_content,
                None,
                0,
                header_h,
                w,
                ch,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Some((w, ch))
    }

    pub fn update_panel_chrome(&self, title: &str, url: &str, light_theme: bool, lang_en: bool) {
        {
            let mut st = self.panel_paint.borrow_mut();
            st.title = title.to_string();
            st.url = url.to_string();
            st.light_theme = light_theme;
            st.lang_en = lang_en;
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd_panel), None, false);
        }
    }

    pub fn panel_content_size(&self) -> (i32, i32) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd_panel_content, &mut rc);
            ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
        }
    }

    pub fn panel_anchor_css(&self) -> (f64, f64) {
        unsafe {
            let panel_scale = hwnd_dpi_scale(self.hwnd_panel).max(0.5);
            let mut pt = POINT {
                x: (8.0 * panel_scale).round() as i32,
                y: (38.0 * panel_scale).round() as i32,
            };
            let _ = ClientToScreen(self.hwnd_panel, &mut pt);
            let _ = ScreenToClient(self.hwnd_main, &mut pt);
            let scale = self.dpi_scale().max(0.5);
            (pt.x as f64 / scale, pt.y as f64 / scale)
        }
    }
}

pub(super) unsafe extern "system" fn content_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ContentPaneState;
    if !ptr.is_null() {
        let pane = &*ptr;
        match msg {
            WM_PAINT => {
                let state = *pane.paint.borrow();
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let bg_color = if state.light_theme { 0x00F7F5F4 } else { 0x00161211 };
                fill_solid_rect(hdc, &rc, bg_color);

                if state.miniplayer_placeholder {
                    let scale = hwnd_dpi_scale(hwnd);
                    let font = create_ui_font(scale, 14.0, FW_MEDIUM);
                    let old_font = SelectObject(hdc, HGDIOBJ(font.0));
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let text_col = if state.light_theme { 0x005B4D43 } else { 0x00BDACA1 };
                    let _ = SetTextColor(hdc, COLORREF(text_col));
                    let label = if state.miniplayer_lang_en {
                        "Video is playing in Miniplayer — Click here to return to tab"
                    } else {
                        "Video đang phát trong cửa sổ Miniplayer — Bấm vào đây để đưa về tab"
                    };
                    let mut wide: Vec<u16> = label.encode_utf16().collect();
                    let mut text_rc = rc;
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut text_rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    SelectObject(hdc, old_font);
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }

                if state.split_active {
                    let bar_h = 2i32.min(rc.bottom.max(1));
                    let muted_color = if state.light_theme { 0x00E5DBD5 } else { 0x00342A26 };
                    let active_brush = CreateSolidBrush(COLORREF(state.accent_rgb));
                    let muted_brush = CreateSolidBrush(COLORREF(muted_color));

                    let left_rc = RECT {
                        left: 0,
                        top: 0,
                        right: state.split_x.max(0),
                        bottom: bar_h,
                    };
                    let right_rc = RECT {
                        left: (state.split_x + state.splitter_w).min(rc.right),
                        top: 0,
                        right: rc.right,
                        bottom: bar_h,
                    };
                    FillRect(
                        hdc,
                        &left_rc,
                        if state.active_is_left { active_brush } else { muted_brush },
                    );
                    FillRect(
                        hdc,
                        &right_rc,
                        if !state.active_is_left { active_brush } else { muted_brush },
                    );
                    let _ = DeleteObject(HGDIOBJ(active_brush.0));
                    let _ = DeleteObject(HGDIOBJ(muted_brush.0));
                }

                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                if pane.paint.borrow().miniplayer_placeholder {
                    pane.tx
                        .emit(AppEvent::MiniplayerCommand(MiniplayerAction::ReturnToTab));
                    return LRESULT(0);
                }
            }
            WM_DESTROY => {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn layout_miniplayer_content_child(
    hwnd_content: HWND,
    hwnd_bg: HWND,
    client_w: i32,
    client_h: i32,
    scale: f64,
) -> (i32, i32) {
    let inset = (4.0 * scale).round().max(3.0) as i32;
    let cw = (client_w - inset * 2).max(120);
    let ch = (client_h - inset * 2).max(80);
    unsafe {
        let _ = SetWindowPos(
            hwnd_content,
            Some(HWND_TOP),
            inset,
            inset,
            cw,
            ch,
            SWP_NOACTIVATE,
        );
        if !hwnd_bg.is_invalid() {
            let _ = SetWindowPos(
                hwnd_bg,
                Some(HWND_BOTTOM),
                inset,
                inset,
                cw,
                ch,
                SWP_NOACTIVATE,
            );
        }
    }
    (cw, ch)
}

pub(super) unsafe extern "system" fn miniplayer_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if msg == WM_NCCALCSIZE && wparam.0 != 0 {
        return LRESULT(0);
    }

    if msg == WM_GETMINMAXINFO {
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        let scale = hwnd_dpi_scale(hwnd);
        mmi.ptMinTrackSize.x = (260.0 * scale).round() as i32;
        mmi.ptMinTrackSize.y = (150.0 * scale).round() as i32;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi).as_bool() {
            let ww = mi.rcWork.right - mi.rcWork.left;
            let wh = mi.rcWork.bottom - mi.rcWork.top;
            mmi.ptMaxTrackSize.x = ((ww as f64) * 0.9).round() as i32;
            mmi.ptMaxTrackSize.y = ((wh as f64) * 0.9).round() as i32;
        }
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<super::chrome_header::MiniplayerPaintState>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_rc = &*ptr;

    match msg {
        WM_NCHITTEST => {
            let (x, y) = unpack_lparam_xy(lparam);
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                let scale = hwnd_dpi_scale(hwnd);
                let edge = (7.0 * scale).round().max(6.0) as i32;
                let corner = (14.0 * scale).round().max(12.0) as i32;

                if y < wr.top + corner && x < wr.left + corner {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if y < wr.top + corner && x >= wr.right - corner {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if y >= wr.bottom - corner && x < wr.left + corner {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if y >= wr.bottom - corner && x >= wr.right - corner {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if y < wr.top + edge {
                    return LRESULT(HTTOP as isize);
                }
                if y >= wr.bottom - edge {
                    return LRESULT(HTBOTTOM as isize);
                }
                if x < wr.left + edge {
                    return LRESULT(HTLEFT as isize);
                }
                if x >= wr.right - edge {
                    return LRESULT(HTRIGHT as isize);
                }
            }
            return LRESULT(HTCLIENT as isize);
        }
        WM_SIZE => {
            let scale = hwnd_dpi_scale(hwnd);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (content_hwnd, bg_hwnd) = {
                let st = state_rc.borrow();
                (st.hwnd_content, st.hwnd_bg)
            };
            let (cw, ch) = layout_miniplayer_content_child(
                content_hwnd,
                bg_hwnd,
                rc.right - rc.left,
                rc.bottom - rc.top,
                scale,
            );
            invoke_miniplayer_resize_callback(cw, ch);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_APP_START_MP_DRAG => {
            if (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let lp = LPARAM(
                    (((pt.y as i16 as u16 as u32) << 16) | (pt.x as i16 as u16 as u32)) as isize,
                );
                let _ = ReleaseCapture();
                return DefWindowProcW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), lp);
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            fill_solid_rect(hdc, &rc, 0x00000000);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_CLOSE => {
            let st = state_rc.borrow();
            st.tx.emit(AppEvent::MiniplayerCommand(MiniplayerAction::Close));
            return LRESULT(0);
        }
        WM_DESTROY => {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(super) unsafe extern "system" fn splitter_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SplitterState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_PAINT => {
                let p = *state.paint.borrow();
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let bg = if p.light_theme { 0x00E5DBD5 } else { 0x002C2420 };
                let pill = if p.light_theme { 0x00948882 } else { 0x00665E59 };
                fill_solid_rect(hdc, &rc, bg);

                let cy = (rc.bottom - rc.top) / 2;
                let pill_rc = RECT {
                    left: ((rc.right - rc.left) / 2 - 1).max(0),
                    top: (cy - 14).max(4),
                    right: ((rc.right - rc.left) / 2 + 1).min(rc.right),
                    bottom: (cy + 14).min(rc.bottom - 4),
                };
                if pill_rc.bottom > pill_rc.top {
                    fill_solid_rect(hdc, &pill_rc, pill);
                }
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                state.dragging.set(true);
                SetCapture(hwnd);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if state.dragging.get() {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        let _ = ScreenToClient(state.hwnd_content, &mut pt);
                        let mut rc = RECT::default();
                        let _ = GetClientRect(state.hwnd_content, &mut rc);
                        let total_w = (rc.right - rc.left).max(1) as f64;
                        let ratio = (pt.x as f64 / total_w).clamp(0.2, 0.8);
                        state.tx.emit(AppEvent::SplitRatioChanged(ratio));
                    }
                    return LRESULT(0);
                }
            }
            WM_LBUTTONUP => {
                if state.dragging.replace(false) {
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
            }
            WM_CAPTURECHANGED => {
                state.dragging.set(false);
            }
            WM_LBUTTONDBLCLK => {
                state.tx.emit(AppEvent::SplitRatioChanged(0.5));
                return LRESULT(0);
            }
            WM_DESTROY => {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(super) unsafe extern "system" fn edge_trigger_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EdgeTriggerState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_MOUSEMOVE => {
                state.tx.emit((state.hover_event)());
            }
            WM_DESTROY => {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(super) unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_ACTIVATE => {
                let active_flag = (wparam.0 & 0xFFFF) as u32;
                if active_flag == WA_INACTIVE {
                    let other = HWND(lparam.0 as *mut _);
                    if !is_child_or_owned_popup(hwnd, other) {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        state.tx.emit(AppEvent::PopupLostFocus);
                    }
                }
            }
            WM_DESTROY => {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(super) unsafe extern "system" fn glance_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<GlancePaintState>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_rc = &*ptr;

    match msg {
        WM_SIZE => {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let scale = hwnd_dpi_scale(hwnd);
            let header_h = (40.0 * scale).round().max(34.0) as i32;
            let content = state_rc.borrow().hwnd_content;
            if !content.is_invalid() {
                let _ = SetWindowPos(
                    content,
                    None,
                    0,
                    header_h,
                    (rc.right - rc.left).max(1),
                    (rc.bottom - rc.top - header_h).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_PAINT => {
            let scale = hwnd_dpi_scale(hwnd);
            let header_h = (40.0 * scale).round().max(34.0) as i32;
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);

            let (title, url, light, lang_en, hover_btn) = {
                let st = state_rc.borrow();
                (
                    st.title.clone(),
                    st.url.clone(),
                    st.light_theme,
                    st.lang_en,
                    st.hover_btn,
                )
            };

            let bg_col = if light { 0x00F4EFEA } else { 0x001D1715 };
            let border_col = if light { 0x00DDD4CC } else { 0x00362C28 };
            let text_col = if light { 0x001E1916 } else { 0x00F4EFEA };
            let muted_col = if light { 0x00665B53 } else { 0x009B9088 };
            let btn_bg = if light { 0x00E8E1DA } else { 0x002B2320 };
            let btn_hover = if light { 0x00DAD0C7 } else { 0x003D322D };
            let promote_bg = 0x00F6823B;
            let promote_hover = 0x00EB6325;
            let close_hover = 0x002626DC;

            fill_solid_rect(hdc, &rc, bg_col);
            let div_rc = RECT {
                left: 0,
                top: header_h - 1,
                right: rc.right,
                bottom: header_h,
            };
            fill_solid_rect(hdc, &div_rc, border_col);

            let pad = (10.0 * scale).round() as i32;
            let gap = (6.0 * scale).round() as i32;
            let btn_h = (26.0 * scale).round() as i32;
            let btn_y = ((header_h - btn_h) / 2).max(3);
            let close_w = (28.0 * scale).round() as i32;
            let clean_w = (94.0 * scale).round() as i32;
            let promote_w = (116.0 * scale).round() as i32;

            let close_rc = RECT {
                left: (rc.right - pad - close_w).max(pad),
                top: btn_y,
                right: (rc.right - pad).max(pad + 1),
                bottom: btn_y + btn_h,
            };
            let clean_rc = RECT {
                left: (close_rc.left - gap - clean_w).max(pad),
                top: btn_y,
                right: (close_rc.left - gap).max(pad + 1),
                bottom: btn_y + btn_h,
            };
            let promote_rc = RECT {
                left: (clean_rc.left - gap - promote_w).max(pad),
                top: btn_y,
                right: (clean_rc.left - gap).max(pad + 1),
                bottom: btn_y + btn_h,
            };

            {
                let mut st = state_rc.borrow_mut();
                st.btn_promote = promote_rc;
                st.btn_clean = clean_rc;
                st.btn_close = close_rc;
            }

            let font_reg = create_ui_font(scale, 12.0, FW_SEMIBOLD);
            let _ = SetBkMode(hdc, TRANSPARENT);

            let promote_lbl = if lang_en { "Open in Tab" } else { "Mở thành Tab" };
            let clean_lbl = if lang_en { "Clean URL" } else { "Copy URL sạch" };
            draw_header_button(
                hdc,
                promote_rc,
                if hover_btn == 1 { promote_hover } else { promote_bg },
                0x00FFFFFF,
                promote_lbl,
                font_reg,
                None,
            );
            draw_header_button(
                hdc,
                clean_rc,
                if hover_btn == 2 { btn_hover } else { btn_bg },
                text_col,
                clean_lbl,
                font_reg,
                None,
            );
            draw_header_button(
                hdc,
                close_rc,
                if hover_btn == 3 { close_hover } else { btn_bg },
                if hover_btn == 3 { 0x00FFFFFF } else { text_col },
                "×",
                font_reg,
                None,
            );

            let label = if title.is_empty() || title == url {
                format!("Glance  ·  {}", url)
            } else {
                format!("{}  ·  {}", title, url)
            };
            let mut title_rc = RECT {
                left: pad + (4.0 * scale).round() as i32,
                top: 0,
                right: (promote_rc.left - gap).max(pad + 20),
                bottom: header_h - 1,
            };
            if title_rc.right > title_rc.left {
                let _ = SetTextColor(hdc, COLORREF(if title.is_empty() { muted_col } else { text_col }));
                let old = SelectObject(hdc, HGDIOBJ(font_reg.0));
                let mut wlbl: Vec<u16> = label.encode_utf16().collect();
                let _ = DrawTextW(
                    hdc,
                    &mut wlbl,
                    &mut title_rc,
                    windows::Win32::Graphics::Gdi::DT_LEFT
                        | DT_VCENTER
                        | DT_SINGLELINE
                        | windows::Win32::Graphics::Gdi::DT_END_ELLIPSIS
                        | DT_NOPREFIX,
                );
                SelectObject(hdc, old);
            }

            let _ = DeleteObject(HGDIOBJ(font_reg.0));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            track_mouse_leave(hwnd);
            let (x, y) = unpack_lparam_xy(lparam);
            let changed = {
                let mut st = state_rc.borrow_mut();
                let next = hit_test_rects(&[&st.btn_promote, &st.btn_clean, &st.btn_close], x, y);
                if st.hover_btn != next {
                    st.hover_btn = next;
                    true
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_MOUSELEAVE => {
            let changed = {
                let mut st = state_rc.borrow_mut();
                if st.hover_btn != 0 {
                    st.hover_btn = 0;
                    true
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_LBUTTONDOWN => {
            let (x, y) = unpack_lparam_xy(lparam);
            let (hit, tx) = {
                let st = state_rc.borrow();
                let hit = hit_test_rects(&[&st.btn_promote, &st.btn_clean, &st.btn_close], x, y);
                (hit, st.tx.clone())
            };
            let act = match hit {
                1 => Some(GlanceAction::PromoteToTab),
                2 => Some(GlanceAction::CopyCleanUrl),
                3 => Some(GlanceAction::Close),
                _ => None,
            };
            if let Some(a) = act {
                tx.emit(AppEvent::GlanceCommand(a));
                return LRESULT(0);
            }
            let _ = ReleaseCapture();
            let _ = SendMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            let active_flag = (wparam.0 & 0xFFFF) as u32;
            if active_flag == WA_INACTIVE {
                let other = HWND(lparam.0 as *mut _);
                if !is_child_or_owned_popup(hwnd, other) {
                    let tx = state_rc.borrow().tx.clone();
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    tx.emit(AppEvent::GlanceCommand(GlanceAction::Close));
                }
            }
        }
        WM_DESTROY => {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(super) unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<PanelPaintState>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_rc = &*ptr;

    match msg {
        WM_SIZE => {
            let (w, h) = unpack_lparam_xy(lparam);
            let scale = hwnd_dpi_scale(hwnd);
            let header_h = (38.0 * scale).round() as i32;
            let hwnd_content = state_rc.borrow().hwnd_content;
            if !hwnd_content.0.is_null() && w > 1 && h > header_h {
                let _ = SetWindowPos(
                    hwnd_content,
                    None,
                    1,
                    header_h,
                    (w - 1).max(1),
                    (h - header_h).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);

            let scale = hwnd_dpi_scale(hwnd);
            let header_h = (38.0 * scale).round() as i32;
            let (title, url, light_theme, lang_en, hover_btn) = {
                let st = state_rc.borrow();
                (
                    st.title.clone(),
                    st.url.clone(),
                    st.light_theme,
                    st.lang_en,
                    st.hover_btn,
                )
            };

            let bg_col = if light_theme { 0x00F6F5F3 } else { 0x001D1716 };
            let border_col = if light_theme { 0x00D8D4D0 } else { 0x003D3431 };
            let btn_bg = if light_theme { 0x00EAE6E2 } else { 0x002B2322 };
            let btn_hover = if light_theme { 0x00DBD5CF } else { 0x003B312E };
            let close_hover = 0x004444EF;
            let text_col = if light_theme { 0x001F1C1A } else { 0x00F5F2F0 };
            let muted_col = if light_theme { 0x006A645E } else { 0x00A69E98 };

            fill_solid_rect(hdc, &rc, bg_col);

            let sep_br = CreateSolidBrush(COLORREF(border_col));
            let left_sep = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: rc.bottom,
            };
            FillRect(hdc, &left_sep, sep_br);
            let bottom_sep = RECT {
                left: 0,
                top: header_h - 1,
                right: rc.right,
                bottom: header_h,
            };
            FillRect(hdc, &bottom_sep, sep_br);
            let _ = DeleteObject(HGDIOBJ(sep_br.0));

            let pad = (8.0 * scale).round() as i32;
            let gap = (4.0 * scale).round() as i32;
            let btn_h = (26.0 * scale).round() as i32;
            let btn_y = ((header_h - btn_h) / 2).max(2);
            let close_w = (26.0 * scale).round() as i32;
            let open_w = (28.0 * scale).round() as i32;
            let pin_w = (26.0 * scale).round() as i32;

            let close_rc = RECT {
                left: (rc.right - pad - close_w).max(pad),
                top: btn_y,
                right: rc.right - pad,
                bottom: btn_y + btn_h,
            };
            let open_rc = RECT {
                left: (close_rc.left - gap - open_w).max(pad),
                top: btn_y,
                right: close_rc.left - gap,
                bottom: btn_y + btn_h,
            };
            let pin_rc = RECT {
                left: (open_rc.left - gap - pin_w).max(pad),
                top: btn_y,
                right: open_rc.left - gap,
                bottom: btn_y + btn_h,
            };
            let menu_rc = RECT {
                left: pad + 2,
                top: btn_y,
                right: (pin_rc.left - gap).max(pad + 40),
                bottom: btn_y + btn_h,
            };
            {
                let mut st = state_rc.borrow_mut();
                st.btn_menu = menu_rc;
                st.btn_pin = pin_rc;
                st.btn_open = open_rc;
                st.btn_close = close_rc;
            }

            let font_reg = create_ui_font(scale, 12.0, FW_SEMIBOLD);
            let _ = SetBkMode(hdc, TRANSPARENT);

            let menu_label = if !title.is_empty() {
                format!("▾  {}", title)
            } else if !url.is_empty() {
                format!("▾  {}", url)
            } else if lang_en {
                "▾  Web Panels".to_string()
            } else {
                "▾  Bảng web".to_string()
            };
            draw_header_button(
                hdc,
                menu_rc,
                if hover_btn == 1 { btn_hover } else { btn_bg },
                if title.is_empty() && url.is_empty() {
                    muted_col
                } else {
                    text_col
                },
                &menu_label,
                font_reg,
                Some((
                    (6.0 * scale).round() as i32,
                    (4.0 * scale).round() as i32,
                )),
            );
            draw_header_button(
                hdc,
                pin_rc,
                if hover_btn == 2 { btn_hover } else { btn_bg },
                text_col,
                "+",
                font_reg,
                None,
            );
            draw_header_button(
                hdc,
                open_rc,
                if hover_btn == 3 { btn_hover } else { btn_bg },
                text_col,
                "↗",
                font_reg,
                None,
            );
            draw_header_button(
                hdc,
                close_rc,
                if hover_btn == 4 { close_hover } else { btn_bg },
                if hover_btn == 4 { 0x00FFFFFF } else { text_col },
                "×",
                font_reg,
                None,
            );

            let _ = DeleteObject(HGDIOBJ(font_reg.0));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            track_mouse_leave(hwnd);
            let (x, y) = unpack_lparam_xy(lparam);
            let changed = {
                let mut st = state_rc.borrow_mut();
                let next = hit_test_rects(
                    &[&st.btn_menu, &st.btn_pin, &st.btn_open, &st.btn_close],
                    x,
                    y,
                );
                if st.hover_btn != next {
                    st.hover_btn = next;
                    true
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_MOUSELEAVE => {
            let changed = {
                let mut st = state_rc.borrow_mut();
                if st.hover_btn != 0 {
                    st.hover_btn = 0;
                    true
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_LBUTTONDOWN => {
            let (x, y) = unpack_lparam_xy(lparam);
            let (hit, tx) = {
                let st = state_rc.borrow();
                let hit = hit_test_rects(
                    &[&st.btn_menu, &st.btn_pin, &st.btn_open, &st.btn_close],
                    x,
                    y,
                );
                (hit, st.tx.clone())
            };
            let act = match hit {
                1 => Some(PanelAction::SelectMenu),
                2 => Some(PanelAction::PinCurrent),
                3 => Some(PanelAction::OpenInTab),
                4 => Some(PanelAction::Close),
                _ => None,
            };
            if let Some(a) = act {
                tx.emit(AppEvent::PanelCommand(a));
                return LRESULT(0);
            }
        }
        WM_DESTROY => {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clamp_miniplayer_rect_keeps_visible_in_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(
            clamp_miniplayer_rect(
                RECT {
                    left: 150,
                    top: 110,
                    right: 630,
                    bottom: 380,
                },
                work,
                260,
                150
            ),
            (150, 110, 480, 270)
        );
        // Off-screen negative / disconnected monitor coordinates clamped back on-screen
        assert_eq!(
            clamp_miniplayer_rect(
                RECT {
                    left: -2000,
                    top: -500,
                    right: -1520,
                    bottom: -230,
                },
                work,
                260,
                150
            ),
            (0, 0, 480, 270)
        );
        // Off-screen bottom-right and collapsed size recovered to minimums inside work area
        assert_eq!(
            clamp_miniplayer_rect(
                RECT {
                    left: 3000,
                    top: 2000,
                    right: 3010,
                    bottom: 2010,
                },
                work,
                260,
                150
            ),
            (1660, 890, 260, 150)
        );
    }
}
