mod auth_popup;
mod chrome_header;
mod dialogs;
mod layout;
mod overlays;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWCP_ROUND, DWMSBT_MAINWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CombineRgn, CreateRectRgn, CreateSolidBrush, DeleteObject, GetMonitorInfoW,
    MonitorFromRect, MonitorFromWindow, SetWindowRgn, HBRUSH, HGDIOBJ, HRGN, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, RGN_OR,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, KillTimer,
    LoadCursorW, LoadImageW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow,
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA,
    HCURSOR, HICON, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, HTTOP, HTTOPLEFT, HTTOPRIGHT, HTCAPTION, HWND_BOTTOM, HWND_TOP, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDC_SIZEWE, IMAGE_ICON, LR_SHARED, MINMAXINFO, NCCALCSIZE_PARAMS,
    SIZE_MINIMIZED, SM_CXICON, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CXSMICON, SM_CYICON,
    SM_CYSIZEFRAME, SM_CYSMICON, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNORMAL, WINDOWPLACEMENT, WM_APPCOMMAND, WM_CLOSE, WM_COPYDATA, WM_DESTROY,
    WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_MOVE,
    WM_NCCALCSIZE, WM_NCCREATE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_QUERYENDSESSION, WM_SETICON,
    WM_SIZE, WM_TIMER, WM_XBUTTONUP, WNDCLASSEXW, WNDCLASS_STYLES, WNDPROC, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

use self::chrome_header::{
    GlancePaintState, MiniplayerPaintState, PanelPaintState, SplitPaintState,
};
use self::dialogs::{pick_open_file_dialog, pick_save_file_dialog};
use self::layout::{compute_docked_layout, compute_overlay_state, LayoutKey, OverlayKey};
use self::overlays::{
    content_wnd_proc, edge_trigger_wnd_proc, glance_wnd_proc, miniplayer_wnd_proc,
    panel_wnd_proc, popup_wnd_proc, splitter_wnd_proc, ContentPaneState, EdgeTriggerState,
    PopupState, SplitterState,
};
use crate::events::{AppEvent, EventSender};
use crate::os_integration::COPYDATA_OPEN_URLS;
use crate::util::{MAIN_WINDOW_CLASS, MAIN_WINDOW_CLASS_DEV};

pub use self::auth_popup::{
    create_auth_popup_hwnd, destroy_auth_popup_hwnd, set_auth_popup_title,
};
pub use self::dialogs::{
    clear_clipboard_if_matches, copy_text_to_clipboard, default_downloads_dir, open_shell_path,
    pick_download_save_path, read_text_from_clipboard, set_process_eco_qos, show_in_explorer,
};
pub use self::overlays::{clear_miniplayer_resize_callback, set_miniplayer_resize_callback};

const WM_APP_START_MP_DRAG: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;
const WM_APP_START_MAIN_DRAG: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 3;
pub const TIMER_TAB_SLEEP: usize = 1001;
pub const TIMER_SESSION_SAVE: usize = 1002;
pub const TIMER_SIDEBAR_HOVER: usize = 1003;
pub const TIMER_SIDEBAR_ANIM: usize = 1004;
pub const TIMER_TOP_CHROME_HOVER: usize = 1005;
pub const TIMER_TOP_CHROME_ANIM: usize = 1006;
pub const TIMER_MEDIA_POLL: usize = 1007;
pub const TIMER_AUTO_UPDATE: usize = 1008;
pub const TIMER_MEMORY_POLL: usize = 1009;

type ResizeCallback = Box<dyn Fn(bool)>;

thread_local! {
    static RESIZE_CALLBACK: RefCell<Option<ResizeCallback>> = const { RefCell::new(None) };
}

pub fn set_resize_callback(cb: ResizeCallback) {
    RESIZE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = Some(cb);
    });
}

pub fn clear_resize_callback() {
    RESIZE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

fn invoke_resize_callback(push_state: bool) {
    RESIZE_CALLBACK.with(|cell| {
        if let Ok(borrow) = cell.try_borrow() {
            if let Some(cb) = borrow.as_ref() {
                cb(push_state);
            }
        }
    });
}

fn hwnd_dpi_scale(hwnd: HWND) -> f64 {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            1.0
        } else {
            dpi as f64 / 96.0
        }
    }
}

fn hide_window_pos(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn unpack_lparam_xy(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

fn workspace_rect_to_screen(rc: RECT, monitor: RECT, work: RECT) -> RECT {
    let dx = work.left - monitor.left;
    let dy = work.top - monitor.top;
    RECT {
        left: rc.left + dx,
        top: rc.top + dy,
        right: rc.right + dx,
        bottom: rc.bottom + dy,
    }
}

fn clamp_window_rect_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32, i32, i32) {
    let max_w = (work.right - work.left).max(480);
    let max_h = (work.bottom - work.top).max(360);
    let cw = w.min(max_w);
    let ch = h.min(max_h);
    let cx = x.clamp(work.left, (work.right - cw).max(work.left));
    let cy = y.clamp(work.top, (work.bottom - ch).max(work.top));
    (cx, cy, cw, ch)
}

struct WindowState {
    tx: EventSender,
    is_minimized: Cell<bool>,
}

pub struct BrowserWindow {
    pub hwnd_main: HWND,
    pub hwnd_shell: HWND,
    hwnd_top_trigger: HWND,
    hwnd_edge_trigger: HWND,
    pub hwnd_content: HWND,
    hwnd_splitter: HWND,
    pub hwnd_popup: HWND,
    hwnd_miniplayer: HWND,
    pub hwnd_miniplayer_content: HWND,
    pub hwnd_miniplayer_bg: HWND,
    hwnd_glance: HWND,
    pub hwnd_glance_content: HWND,
    hwnd_panel: HWND,
    pub hwnd_panel_content: HWND,
    is_fullscreen: bool,
    saved_style: i32,
    saved_ex_style: i32,
    saved_placement: WINDOWPLACEMENT,
    last_layout: Cell<Option<LayoutKey>>,
    last_overlay: Cell<Option<OverlayKey>>,
    split_paint: Rc<RefCell<SplitPaintState>>,
    miniplayer_paint: Rc<RefCell<MiniplayerPaintState>>,
    glance_paint: Rc<RefCell<GlancePaintState>>,
    panel_paint: Rc<RefCell<PanelPaintState>>,
    miniplayer_positioned: Cell<bool>,
}

#[allow(clippy::too_many_arguments)]
unsafe fn register_window_class(
    hinstance: HINSTANCE,
    class_name: PCWSTR,
    wnd_proc: WNDPROC,
    style: WNDCLASS_STYLES,
    cursor: HCURSOR,
    bg_brush: HBRUSH,
    hicon_big: HICON,
    hicon_sm: HICON,
) {
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style,
        lpfnWndProc: wnd_proc,
        hInstance: hinstance,
        hIcon: hicon_big,
        hIconSm: hicon_sm,
        hCursor: cursor,
        hbrBackground: bg_brush,
        lpszClassName: class_name,
        ..Default::default()
    };
    RegisterClassExW(&wc);
}

unsafe fn apply_dwm_dark_and_corners(hwnd: HWND, dark: i32, round_corners: bool) {
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const i32 as *const _,
        std::mem::size_of::<i32>() as u32,
    );
    if round_corners {
        let round_pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

impl BrowserWindow {
    pub fn init_dpi() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn create(tx: EventSender, dev_mode: bool) -> windows::core::Result<Self> {
        unsafe {
            let hinst_mod = GetModuleHandleW(None)?;
            let hinstance: HINSTANCE = hinst_mod.into();
            let cursor = LoadCursorW(None, IDC_ARROW)?;
            let bg_brush = CreateSolidBrush(COLORREF(0x001C1716));
            let size_cursor = LoadCursorW(None, IDC_SIZEWE)?;

            let main_class_w = HSTRING::from(if dev_mode {
                MAIN_WINDOW_CLASS_DEV
            } else {
                MAIN_WINDOW_CLASS
            });
            let main_class = PCWSTR(main_class_w.as_ptr());
            let child_class = w!("FeroxBrowserChildPane");
            let content_class = w!("FeroxBrowserContentPane");
            let splitter_class = w!("FeroxBrowserSplitter");
            let edge_class = w!("FeroxEdgeTrigger");
            let popup_class = w!("FeroxBrowserPopupWindow");
            let miniplayer_class = w!("FeroxMiniplayerWindow");
            let glance_class = w!("FeroxGlanceWindow");
            let panel_class = w!("FeroxSidePanelWindow");

            #[allow(clippy::manual_dangling_ptr)]
            let icon_res = PCWSTR(1usize as *const u16);
            let hicon_big = LoadImageW(
                Some(hinstance),
                icon_res,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXICON),
                GetSystemMetrics(SM_CYICON),
                LR_SHARED,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default();
            let hicon_sm = LoadImageW(
                Some(hinstance),
                icon_res,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default();
            let no_icon = HICON::default();
            let empty_style = WNDCLASS_STYLES::default();
            let redraw_style = CS_HREDRAW | CS_VREDRAW;

            register_window_class(
                hinstance,
                main_class,
                Some(main_wnd_proc),
                redraw_style,
                cursor,
                bg_brush,
                hicon_big,
                hicon_sm,
            );
            register_window_class(
                hinstance,
                child_class,
                Some(child_wnd_proc),
                empty_style,
                cursor,
                bg_brush,
                no_icon,
                no_icon,
            );
            register_window_class(
                hinstance,
                content_class,
                Some(content_wnd_proc),
                redraw_style,
                cursor,
                bg_brush,
                no_icon,
                no_icon,
            );
            register_window_class(
                hinstance,
                splitter_class,
                Some(splitter_wnd_proc),
                CS_DBLCLKS | redraw_style,
                size_cursor,
                bg_brush,
                no_icon,
                no_icon,
            );
            register_window_class(
                hinstance,
                edge_class,
                Some(edge_trigger_wnd_proc),
                empty_style,
                cursor,
                bg_brush,
                no_icon,
                no_icon,
            );
            register_window_class(
                hinstance,
                popup_class,
                Some(popup_wnd_proc),
                empty_style,
                cursor,
                bg_brush,
                no_icon,
                no_icon,
            );
            register_window_class(
                hinstance,
                miniplayer_class,
                Some(miniplayer_wnd_proc),
                CS_DBLCLKS | redraw_style,
                cursor,
                bg_brush,
                hicon_big,
                hicon_sm,
            );
            register_window_class(
                hinstance,
                glance_class,
                Some(glance_wnd_proc),
                redraw_style,
                cursor,
                bg_brush,
                hicon_big,
                hicon_sm,
            );
            register_window_class(
                hinstance,
                panel_class,
                Some(panel_wnd_proc),
                redraw_style,
                cursor,
                bg_brush,
                no_icon,
                no_icon,
            );

            let state = Box::new(WindowState {
                tx: tx.clone(),
                is_minimized: Cell::new(false),
            });
            let main_title = if dev_mode {
                w!("Ferox Browser [DEV]")
            } else {
                w!("Ferox Browser")
            };
            let hwnd_main = CreateWindowExW(
                Default::default(),
                main_class,
                main_title,
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                120,
                70,
                1360,
                860,
                None,
                None,
                Some(hinstance),
                Some(Box::into_raw(state) as *const _),
            )?;
            DragAcceptFiles(hwnd_main, true);
            if !hicon_big.is_invalid() {
                let _ = SendMessageW(
                    hwnd_main,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(hicon_big.0 as isize)),
                );
            }
            if !hicon_sm.is_invalid() {
                let _ = SendMessageW(
                    hwnd_main,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(hicon_sm.0 as isize)),
                );
            }

            // Enable dark window border/accent + DWM shadow for borderless frame
            apply_dwm_dark_and_corners(hwnd_main, 1, false);
            let backdrop = DWMSBT_MAINWINDOW;
            let _ = DwmSetWindowAttribute(
                hwnd_main,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const DWM_SYSTEMBACKDROP_TYPE as *const _,
                std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 1,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd_main, &margins);
            let _ = SetWindowPos(
                hwnd_main,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );

            let hwnd_shell = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxShell"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1360,
                860,
                Some(hwnd_main),
                None,
                Some(hinstance),
                None,
            )?;

            let edge_state = Box::new(EdgeTriggerState {
                tx: tx.clone(),
                hover_event: || AppEvent::SidebarHoverEnter,
            });
            let hwnd_edge_trigger = CreateWindowExW(
                Default::default(),
                edge_class,
                w!("FeroxEdgeTrigger"),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                44,
                6,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(edge_state) as *const _),
            )?;

            let top_edge_state = Box::new(EdgeTriggerState {
                tx: tx.clone(),
                hover_event: || AppEvent::TopChromeHoverEnter,
            });
            let hwnd_top_trigger = CreateWindowExW(
                Default::default(),
                edge_class,
                w!("FeroxTopEdgeTrigger"),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1360,
                5,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(top_edge_state) as *const _),
            )?;

            let split_paint = Rc::new(RefCell::new(SplitPaintState::default()));
            let content_state = Box::new(ContentPaneState {
                paint: Rc::clone(&split_paint),
                tx: tx.clone(),
            });
            let hwnd_content = CreateWindowExW(
                Default::default(),
                content_class,
                w!("FeroxContent"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                232,
                44,
                1128,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(content_state) as *const _),
            )?;

            let splitter_state = Box::new(SplitterState {
                tx: tx.clone(),
                hwnd_content,
                dragging: Cell::new(false),
                paint: Rc::clone(&split_paint),
            });
            let hwnd_splitter = CreateWindowExW(
                Default::default(),
                splitter_class,
                w!("FeroxSplitter"),
                WS_CHILD | WS_CLIPSIBLINGS,
                560,
                0,
                6,
                816,
                Some(hwnd_content),
                None,
                Some(hinstance),
                Some(Box::into_raw(splitter_state) as *const _),
            )?;

            let popup_state = Box::new(PopupState { tx: tx.clone() });
            let hwnd_popup = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                popup_class,
                w!("FeroxPopup"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                380,
                420,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(popup_state) as *const _),
            )?;
            let round_pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd_popup,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
                std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );

            // Unowned top-level frameless Always-on-Top Resizable Video Miniplayer
            let miniplayer_paint = Rc::new(RefCell::new(MiniplayerPaintState {
                is_topmost: true,
                is_large: false,
                tx: tx.clone(),
                hwnd_content: HWND::default(),
                hwnd_bg: HWND::default(),
            }));
            let hwnd_miniplayer = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                miniplayer_class,
                w!("Ferox Miniplayer"),
                WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
                0,
                0,
                480,
                270,
                None,
                None,
                Some(hinstance),
                Some(Box::into_raw(Box::new(Rc::clone(&miniplayer_paint))) as *const _),
            )?;
            apply_dwm_dark_and_corners(hwnd_miniplayer, 1, true);
            let mp_margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 1,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd_miniplayer, &mp_margins);
            let _ = SetWindowPos(
                hwnd_miniplayer,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );

            let hwnd_miniplayer_content = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxMiniplayerContent"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                4,
                4,
                472,
                262,
                Some(hwnd_miniplayer),
                None,
                Some(hinstance),
                None,
            )?;
            let hwnd_miniplayer_bg = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxMiniplayerBg"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | WS_DISABLED,
                4,
                4,
                472,
                262,
                Some(hwnd_miniplayer),
                None,
                Some(hinstance),
                None,
            )?;
            let _ = SetWindowPos(
                hwnd_miniplayer_content,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                hwnd_miniplayer_bg,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            {
                let mut st = miniplayer_paint.borrow_mut();
                st.hwnd_content = hwnd_miniplayer_content;
                st.hwnd_bg = hwnd_miniplayer_bg;
            }
            if !hicon_big.is_invalid() {
                let _ = SendMessageW(
                    hwnd_miniplayer,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(hicon_big.0 as isize)),
                );
            }
            if !hicon_sm.is_invalid() {
                let _ = SendMessageW(
                    hwnd_miniplayer,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(hicon_sm.0 as isize)),
                );
            }

            let glance_paint = Rc::new(RefCell::new(GlancePaintState {
                title: String::new(),
                url: String::new(),
                light_theme: false,
                lang_en: false,
                hover_btn: 0,
                tx: tx.clone(),
                hwnd_content: HWND::default(),
                btn_promote: RECT::default(),
                btn_clean: RECT::default(),
                btn_close: RECT::default(),
            }));
            let hwnd_glance = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                glance_class,
                w!("Ferox Glance"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                900,
                620,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(Box::new(Rc::clone(&glance_paint))) as *const _),
            )?;
            apply_dwm_dark_and_corners(hwnd_glance, 1, true);
            let hwnd_glance_content = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxGlanceContent"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                40,
                900,
                580,
                Some(hwnd_glance),
                None,
                Some(hinstance),
                None,
            )?;
            glance_paint.borrow_mut().hwnd_content = hwnd_glance_content;

            let panel_paint = Rc::new(RefCell::new(PanelPaintState {
                title: String::new(),
                url: String::new(),
                light_theme: false,
                lang_en: false,
                hover_btn: 0,
                tx,
                hwnd_content: HWND::default(),
                btn_menu: RECT::default(),
                btn_pin: RECT::default(),
                btn_open: RECT::default(),
                btn_close: RECT::default(),
            }));
            let hwnd_panel = CreateWindowExW(
                Default::default(),
                panel_class,
                w!("FeroxSidePanel"),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                1000,
                44,
                360,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance),
                Some(Box::into_raw(Box::new(Rc::clone(&panel_paint))) as *const _),
            )?;
            let hwnd_panel_content = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxSidePanelContent"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                1,
                38,
                359,
                778,
                Some(hwnd_panel),
                None,
                Some(hinstance),
                None,
            )?;
            panel_paint.borrow_mut().hwnd_content = hwnd_panel_content;

            let _ = ShowWindow(hwnd_main, SW_SHOWNORMAL);
            let _ = SetTimer(Some(hwnd_main), TIMER_TAB_SLEEP, 30_000, None);
            let _ = SetTimer(Some(hwnd_main), TIMER_SESSION_SAVE, 15_000, None);
            let _ = SetTimer(Some(hwnd_main), TIMER_MEMORY_POLL, 4_000, None);

            Ok(Self {
                hwnd_main,
                hwnd_shell,
                hwnd_top_trigger,
                hwnd_edge_trigger,
                hwnd_content,
                hwnd_splitter,
                hwnd_popup,
                hwnd_miniplayer,
                hwnd_miniplayer_content,
                hwnd_miniplayer_bg,
                hwnd_glance,
                hwnd_glance_content,
                hwnd_panel,
                hwnd_panel_content,
                is_fullscreen: false,
                saved_style: 0,
                saved_ex_style: 0,
                saved_placement: WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                },
                last_layout: Cell::new(None),
                last_overlay: Cell::new(None),
                split_paint,
                miniplayer_paint,
                glance_paint,
                panel_paint,
                miniplayer_positioned: Cell::new(false),
            })
        }
    }

    pub fn dpi_scale(&self) -> f64 {
        hwnd_dpi_scale(self.hwnd_main)
    }

    pub fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd_main).as_bool() }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd_main).as_bool() }
    }

    pub fn top_inset_css(&self) -> f64 {
        if self.is_fullscreen || self.is_maximized() {
            0.0
        } else {
            2.0
        }
    }

    pub fn client_size(&self) -> (i32, i32) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd_main, &mut rc);
            ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
        }
    }

    pub fn layout_panes(
        &self,
        docked_chrome_height_css: f64,
        docked_sidebar_width_css: f64,
        auto_hide_top_bar: bool,
        sidebar_collapsed: bool,
        panel_width_css: f64,
    ) -> (i32, i32, i32, i32, i32) {
        let (w, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_inset_px = (self.top_inset_css() * scale).round() as i32;
        let m = compute_docked_layout(
            w,
            h,
            scale,
            top_inset_px,
            self.is_fullscreen,
            docked_chrome_height_css,
            docked_sidebar_width_css,
            auto_hide_top_bar,
            sidebar_collapsed,
            panel_width_css,
        );

        let layout_key = (
            w,
            h,
            top_inset_px,
            m.docked_chrome_h,
            m.docked_sidebar_w,
            m.content_x,
            m.content_y,
            m.content_w,
            m.content_h,
            m.panel_w,
        );
        if self.last_layout.get() == Some(layout_key) {
            return (w, m.shell_h, m.docked_sidebar_w, m.content_w, m.content_h);
        }
        self.last_layout.set(Some(layout_key));
        self.last_overlay.set(None);

        unsafe {
            let _ = SetWindowPos(
                self.hwnd_shell,
                None,
                0,
                top_inset_px,
                w,
                m.shell_h,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
            );

            let _ = SetWindowPos(
                self.hwnd_content,
                None,
                m.content_x,
                m.content_y,
                m.content_w,
                m.content_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );

            if m.panel_w == 0 {
                hide_window_pos(self.hwnd_panel);
            } else {
                let header_h = (38.0 * scale).round() as i32;
                let _ = SetWindowPos(
                    self.hwnd_panel,
                    Some(HWND_TOP),
                    m.panel_x,
                    m.content_y,
                    m.panel_w,
                    m.content_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
                let _ = SetWindowPos(
                    self.hwnd_panel_content,
                    None,
                    1,
                    header_h,
                    (m.panel_w - 1).max(1),
                    (m.content_h - header_h).max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        (w, m.shell_h, m.docked_sidebar_w, m.content_w, m.content_h)
    }

    pub fn set_window_theme(&self, light_theme: bool) {
        let dark: i32 = if light_theme { 0 } else { 1 };
        unsafe {
            for hwnd in [self.hwnd_main, self.hwnd_miniplayer, self.hwnd_glance] {
                if !hwnd.0.is_null() {
                    apply_dwm_dark_and_corners(hwnd, dark, false);
                }
            }
        }
    }

    pub fn apply_shell_overlay(
        &self,
        docked_chrome_height_css: f64,
        docked_sidebar_width_css: f64,
        chrome_vis_px: i32,
        sidebar_vis_px: i32,
        show_top_edge: bool,
        show_edge_trigger: bool,
    ) {
        let (w, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_inset_px = (self.top_inset_css() * scale).round() as i32;
        let shell_h = (h - top_inset_px).max(1);
        let st = compute_overlay_state(
            w,
            h,
            scale,
            top_inset_px,
            self.is_fullscreen,
            docked_chrome_height_css,
            docked_sidebar_width_css,
            chrome_vis_px,
            sidebar_vis_px,
            show_top_edge,
            show_edge_trigger,
        );

        let overlay_key = (
            w,
            h,
            top_inset_px,
            st.chrome_vis,
            st.sidebar_vis,
            st.edge_y,
            st.is_overlay,
            st.top_edge_h > 0,
            st.edge_w > 0,
        );
        if self.last_overlay.get() == Some(overlay_key) {
            return;
        }
        self.last_overlay.set(Some(overlay_key));

        unsafe {
            if st.is_overlay {
                let hrgn = match (st.chrome_vis > 0, st.sidebar_vis > 0) {
                    (true, true) => {
                        let r_top = CreateRectRgn(0, 0, w, st.chrome_vis);
                        let r_side = CreateRectRgn(0, 0, st.sidebar_vis, shell_h);
                        let r_combined = CreateRectRgn(0, 0, 0, 0);
                        let _ = CombineRgn(Some(r_combined), Some(r_top), Some(r_side), RGN_OR);
                        let _ = DeleteObject(HGDIOBJ(r_top.0));
                        let _ = DeleteObject(HGDIOBJ(r_side.0));
                        r_combined
                    }
                    (true, false) => CreateRectRgn(0, 0, w, st.chrome_vis),
                    (false, true) => CreateRectRgn(0, 0, st.sidebar_vis, shell_h),
                    (false, false) => CreateRectRgn(0, 0, 0, 0),
                };
                if !hrgn.0.is_null() && SetWindowRgn(self.hwnd_shell, Some(hrgn), true) == 0 {
                    let _ = DeleteObject(HGDIOBJ(hrgn.0));
                }
                let _ = SetWindowPos(
                    self.hwnd_shell,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_shell,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
                let _ = SetWindowRgn(self.hwnd_shell, None::<HRGN>, true);
            }

            if st.top_edge_h == 0 {
                hide_window_pos(self.hwnd_top_trigger);
            } else {
                let _ = SetWindowPos(
                    self.hwnd_top_trigger,
                    Some(HWND_TOP),
                    0,
                    top_inset_px,
                    w,
                    st.top_edge_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }

            if st.edge_w == 0 {
                hide_window_pos(self.hwnd_edge_trigger);
            } else {
                let _ = SetWindowPos(
                    self.hwnd_edge_trigger,
                    Some(HWND_TOP),
                    0,
                    st.edge_y,
                    st.edge_w,
                    st.edge_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn set_timer(&self, id: usize, elapse_ms: u32) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), id, elapse_ms, None);
        }
    }

    fn kill_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), id);
        }
    }

    pub fn start_sidebar_hover_timer(&self) {
        self.set_timer(TIMER_SIDEBAR_HOVER, 60);
    }

    pub fn stop_sidebar_hover_timer(&self) {
        self.kill_timer(TIMER_SIDEBAR_HOVER);
    }

    pub fn start_sidebar_anim_timer(&self) {
        self.set_timer(TIMER_SIDEBAR_ANIM, 8);
    }

    pub fn stop_sidebar_anim_timer(&self) {
        self.kill_timer(TIMER_SIDEBAR_ANIM);
    }

    pub fn start_top_chrome_hover_timer(&self) {
        self.set_timer(TIMER_TOP_CHROME_HOVER, 40);
    }

    pub fn stop_top_chrome_hover_timer(&self) {
        self.kill_timer(TIMER_TOP_CHROME_HOVER);
    }

    pub fn start_top_chrome_anim_timer(&self) {
        self.set_timer(TIMER_TOP_CHROME_ANIM, 8);
    }

    pub fn stop_top_chrome_anim_timer(&self) {
        self.kill_timer(TIMER_TOP_CHROME_ANIM);
    }

    pub fn start_media_poll_timer(&self) {
        self.set_timer(TIMER_MEDIA_POLL, 1000);
    }

    pub fn stop_media_poll_timer(&self) {
        self.kill_timer(TIMER_MEDIA_POLL);
    }

    pub fn start_auto_update_timer(&self, interval_ms: u32) {
        self.set_timer(TIMER_AUTO_UPDATE, interval_ms);
    }

    pub fn stop_auto_update_timer(&self) {
        self.kill_timer(TIMER_AUTO_UPDATE);
    }

    pub fn is_cursor_in_sidebar_area(
        &self,
        top_y_css: f64,
        full_width_css: f64,
        right_grace_px: i32,
    ) -> bool {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            let (_, h) = self.client_size();
            let scale = self.dpi_scale();
            let top_px = (top_y_css * scale).round() as i32;
            let full_w = (full_width_css * scale).round().max(180.0) as i32;
            let mut origin = POINT { x: 0, y: top_px };
            let _ = ClientToScreen(self.hwnd_main, &mut origin);
            pt.x >= origin.x
                && pt.x <= origin.x + full_w + right_grace_px
                && pt.y >= origin.y - 4
                && pt.y <= origin.y + (h - top_px) + 4
        }
    }

    pub fn is_cursor_in_top_chrome_area(
        &self,
        full_height_css: f64,
        bottom_grace_px: i32,
    ) -> bool {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            let (w, h) = self.client_size();
            let scale = self.dpi_scale();
            let top_px = (self.top_inset_css() * scale).round() as i32;
            let full_h = ((full_height_css * scale).round() as i32).min((h - top_px).max(1));
            let mut origin = POINT { x: 0, y: top_px };
            let _ = ClientToScreen(self.hwnd_main, &mut origin);
            pt.x >= origin.x
                && pt.x <= origin.x + w
                && pt.y >= origin.y - 6
                && pt.y <= origin.y + full_h + bottom_grace_px
        }
    }

    pub fn minimize(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_main, SW_MINIMIZE);
        }
    }

    pub fn toggle_maximize(&self) {
        unsafe {
            if self.is_maximized() {
                let _ = ShowWindow(self.hwnd_main, SW_RESTORE);
            } else {
                let _ = ShowWindow(self.hwnd_main, SW_MAXIMIZE);
            }
        }
    }

    pub fn close(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd_main), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    /// Native yes/no prompt, defaulting to "No". Web content cannot draw over or imitate it.
    pub fn confirm(&self, title: &str, message: &str) -> bool {
        let title_w = HSTRING::from(title);
        let message_w = HSTRING::from(message);
        unsafe {
            MessageBoxW(
                Some(self.hwnd_main),
                PCWSTR(message_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) == IDYES
        }
    }

    pub fn hide_main(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_main, SW_HIDE);
        }
    }

    pub fn destroy(&self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd_main);
        }
    }

    pub fn get_window_placement_rect(&self) -> Option<(i32, i32, i32, i32, bool)> {
        unsafe {
            let maximized = IsZoomed(self.hwnd_main).as_bool();
            let minimized = IsIconic(self.hwnd_main).as_bool();
            if !maximized && !minimized {
                let mut rc = RECT::default();
                if GetWindowRect(self.hwnd_main, &mut rc).is_ok() {
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    if w >= 480 && h >= 360 {
                        return Some((rc.left, rc.top, w, h, false));
                    }
                }
            }
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(self.hwnd_main, &mut wp).is_ok() {
                let mut rc = wp.rcNormalPosition;
                let monitor = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                    rc = workspace_rect_to_screen(rc, mi.rcMonitor, mi.rcWork);
                }
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                if w >= 480 && h >= 360 {
                    return Some((rc.left, rc.top, w, h, maximized));
                }
            }
            None
        }
    }

    pub fn apply_saved_window_placement(&self, x: i32, y: i32, w: i32, h: i32, maximized: bool) {
        if w < 480 || h < 360 {
            return;
        }
        unsafe {
            let desired = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            let monitor = MonitorFromRect(&desired, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (mut nx, mut ny, nw, nh) = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                clamp_window_rect_to_work(x, y, w, h, mi.rcWork)
            } else {
                (x, y, w, h)
            };
            nx = nx.max(-16000);
            ny = ny.max(-16000);
            let _ = SetWindowPos(
                self.hwnd_main,
                None,
                nx,
                ny,
                nw,
                nh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if maximized {
                let _ = ShowWindow(self.hwnd_main, SW_MAXIMIZE);
            }
        }
    }

    pub fn start_drag(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd_main),
                WM_APP_START_MAIN_DRAG,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    pub fn toggle_fullscreen(&mut self) -> bool {
        self.set_fullscreen(!self.is_fullscreen);
        self.is_fullscreen
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if self.is_fullscreen == fullscreen {
            return;
        }
        self.last_layout.set(None);
        self.last_overlay.set(None);
        unsafe {
            if fullscreen {
                self.saved_style = GetWindowLongPtrW(self.hwnd_main, GWL_STYLE) as i32;
                self.saved_ex_style = GetWindowLongPtrW(self.hwnd_main, GWL_EXSTYLE) as i32;
                self.saved_placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                let _ = GetWindowPlacement(self.hwnd_main, &mut self.saved_placement);

                let monitor = MonitorFromWindow(self.hwnd_main, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                    SetWindowLongPtrW(
                        self.hwnd_main,
                        GWL_STYLE,
                        (self.saved_style & !(WS_OVERLAPPEDWINDOW.0 as i32)) as isize,
                    );
                    let _ = SetWindowPos(
                        self.hwnd_main,
                        Some(HWND_TOP),
                        mi.rcMonitor.left,
                        mi.rcMonitor.top,
                        mi.rcMonitor.right - mi.rcMonitor.left,
                        mi.rcMonitor.bottom - mi.rcMonitor.top,
                        SWP_FRAMECHANGED | SWP_NOZORDER,
                    );
                }
                self.is_fullscreen = true;
            } else {
                SetWindowLongPtrW(self.hwnd_main, GWL_STYLE, self.saved_style as isize);
                SetWindowLongPtrW(self.hwnd_main, GWL_EXSTYLE, self.saved_ex_style as isize);
                let _ = SetWindowPlacement(self.hwnd_main, &self.saved_placement);
                let _ = SetWindowPos(
                    self.hwnd_main,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE,
                );
                self.is_fullscreen = false;
            }
        }
    }

    pub fn is_fullscreen(&self) -> bool {
        self.is_fullscreen
    }

    pub fn set_lock_screen(&self, locked: bool) {
        self.last_overlay.set(None);
        unsafe {
            if locked {
                let _ = SetWindowRgn(self.hwnd_shell, None::<HRGN>, true);
                hide_window_pos(self.hwnd_top_trigger);
                hide_window_pos(self.hwnd_edge_trigger);
                let _ = SetWindowPos(
                    self.hwnd_shell,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_shell,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn restore_and_focus_main(&self) {
        unsafe {
            if IsIconic(self.hwnd_main).as_bool() {
                let _ = ShowWindow(self.hwnd_main, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd_main);
        }
    }

    pub fn pick_bookmarks_html_file(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Bookmarks HTML (*.html;*.htm)"),
            pszSpec: w!("*.html;*.htm"),
        }];
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Bookmarks HTML file"),
            false,
            &filters,
        )
    }

    pub fn pick_extension_folder(&self) -> Option<PathBuf> {
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Extension folder (containing manifest.json)"),
            true,
            &[],
        )
    }

    pub fn pick_extension_package(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Chrome / Edge Extension (*.zip;*.crx)"),
            pszSpec: w!("*.zip;*.crx"),
        }];
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Extension package (.zip or .crx)"),
            false,
            &filters,
        )
    }

    pub fn pick_password_vault_save(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Ferox Encrypted Vault (*.feroxpass)"),
            pszSpec: w!("*.feroxpass"),
        }];
        pick_save_file_dialog(
            self.hwnd_main,
            w!("Save Encrypted Password Backup"),
            w!("ferox-passwords-backup.feroxpass"),
            w!("feroxpass"),
            &filters,
        )
    }

    pub fn pick_password_vault_open(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Ferox Encrypted Vault (*.feroxpass)"),
            pszSpec: w!("*.feroxpass"),
        }];
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Encrypted Password Backup (.feroxpass)"),
            false,
            &filters,
        )
    }

    pub fn pick_passwords_csv_open(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Passwords Export (*.csv;*.json)"),
            pszSpec: w!("*.csv;*.json"),
        }];
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Password Export File (.csv or .json)"),
            false,
            &filters,
        )
    }

    pub fn pick_passwords_csv_save(&self) -> Option<PathBuf> {
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("CSV Passwords (*.csv)"),
            pszSpec: w!("*.csv"),
        }];
        pick_save_file_dialog(
            self.hwnd_main,
            w!("Export Passwords to CSV"),
            w!("ferox-passwords.csv"),
            w!("csv"),
            &filters,
        )
    }

    pub fn pick_download_folder(&self) -> Option<PathBuf> {
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select Default Downloads Folder"),
            true,
            &[],
        )
    }

    pub fn pick_sync_folder(&self) -> Option<PathBuf> {
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Chọn thư mục đồng bộ (OneDrive / Google Drive / nội bộ)"),
            true,
            &[],
        )
    }

    pub fn pick_wallpaper_image(&self) -> Option<PathBuf> {
        let filters = [windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC {
            pszName: w!("Images (*.png;*.jpg;*.jpeg;*.webp)"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp"),
        }];
        pick_open_file_dialog(
            self.hwnd_main,
            w!("Select New Tab Wallpaper Image"),
            false,
            &filters,
        )
    }
}

unsafe extern "system" fn main_wnd_proc(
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
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_OVERLAPPEDWINDOW.0) == WS_OVERLAPPEDWINDOW.0 {
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            let dpi = GetDpiForWindow(hwnd);
            let dpi = if dpi == 0 { 96 } else { dpi };
            let frame_x = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            let frame_y = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            if IsZoomed(hwnd).as_bool() {
                params.rgrc[0].left += frame_x;
                params.rgrc[0].right -= frame_x;
                params.rgrc[0].top += frame_y;
                params.rgrc[0].bottom -= frame_y;
            } else {
                params.rgrc[0].left += frame_x;
                params.rgrc[0].right -= frame_x;
                params.rgrc[0].bottom -= frame_y;
            }
            return LRESULT(0);
        }
    }

    if msg == WM_GETMINMAXINFO {
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        let scale = hwnd_dpi_scale(hwnd);
        mmi.ptMinTrackSize.x = (480.0 * scale).round() as i32;
        mmi.ptMinTrackSize.y = (360.0 * scale).round() as i32;
        return LRESULT(0);
    }

    if msg == WM_NCHITTEST {
        let res = DefWindowProcW(hwnd, msg, wparam, lparam);
        let has_thickframe = (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0) != 0;
        if res.0 == windows::Win32::UI::WindowsAndMessaging::HTCLIENT as isize
            && has_thickframe
            && !IsZoomed(hwnd).as_bool()
        {
            let (x, y) = unpack_lparam_xy(lparam);
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let scale = hwnd_dpi_scale(hwnd);
                let border = (3.0 * scale).round().max(2.0) as i32;
                let corner = border * 2;
                if y < rc.top + border {
                    if x < rc.left + corner {
                        return LRESULT(HTTOPLEFT as isize);
                    }
                    if x > rc.right - corner {
                        return LRESULT(HTTOPRIGHT as isize);
                    }
                    return LRESULT(HTTOP as isize);
                }
            }
        }
        return res;
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_SIZE => {
                if wparam.0 == SIZE_MINIMIZED as usize {
                    if !state.is_minimized.replace(true) {
                        state.tx.emit(AppEvent::WindowMinimized(true));
                    }
                } else {
                    if state.is_minimized.replace(false) {
                        state.tx.emit(AppEvent::WindowMinimized(false));
                    }
                    invoke_resize_callback(false);
                }
            }
            WM_DPICHANGED => {
                if lparam.0 != 0 {
                    let suggested = &*(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        (suggested.right - suggested.left).max(480),
                        (suggested.bottom - suggested.top).max(360),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                invoke_resize_callback(true);
                return LRESULT(0);
            }
            WM_EXITSIZEMOVE => {
                invoke_resize_callback(true);
                state.tx.emit(AppEvent::WindowGeometryChanged);
            }
            WM_MOVE => {
                state.tx.emit(AppEvent::WindowMoved);
            }
            WM_APP_START_MAIN_DRAG => {
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    Some(LPARAM(0)),
                );
                return LRESULT(0);
            }
            WM_XBUTTONUP => {
                let btn = ((wparam.0 >> 16) & 0xFFFF) as u16;
                if btn == 1 {
                    state.tx.emit(AppEvent::BrowserMouseNav { forward: false });
                    return LRESULT(1);
                } else if btn == 2 {
                    state.tx.emit(AppEvent::BrowserMouseNav { forward: true });
                    return LRESULT(1);
                }
            }
            WM_APPCOMMAND => {
                let cmd = ((lparam.0 >> 16) & 0x0FFF) as u32;
                if cmd == 1 {
                    state.tx.emit(AppEvent::BrowserMouseNav { forward: false });
                    return LRESULT(1);
                } else if cmd == 2 {
                    state.tx.emit(AppEvent::BrowserMouseNav { forward: true });
                    return LRESULT(1);
                }
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut _);
                let count = DragQueryFileW(hdrop, u32::MAX, None).min(12);
                let mut urls = Vec::new();
                for idx in 0..count {
                    let len = DragQueryFileW(hdrop, idx, None);
                    if len == 0 || len > 4096 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, idx, Some(&mut buf));
                    if copied > 0 {
                        let path_str = String::from_utf16_lossy(&buf[..copied as usize]);
                        let p = std::path::Path::new(&path_str);
                        if p.is_file() {
                            if let Some(file_url) = crate::os_integration::normalize_local_file_url(p)
                            {
                                urls.push(file_url);
                            }
                        }
                    }
                }
                DragFinish(hdrop);
                if !urls.is_empty() {
                    state.tx.emit(AppEvent::ExternalOpenUrls(urls));
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                if wparam.0 == TIMER_SIDEBAR_ANIM || wparam.0 == TIMER_TOP_CHROME_ANIM {
                    state.tx.emit_no_wake(AppEvent::TimerTick(wparam.0));
                } else {
                    state.tx.emit(AppEvent::TimerTick(wparam.0));
                }
            }
            WM_COPYDATA => {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData == COPYDATA_OPEN_URLS && !cds.lpData.is_null() && cds.cbData <= 65536
                {
                    let slice =
                        std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Ok(raw_urls) = serde_json::from_slice::<Vec<String>>(slice) {
                        let safe_urls: Vec<String> = raw_urls
                            .into_iter()
                            .filter(|u| {
                                let l = u.trim().to_ascii_lowercase();
                                !l.is_empty()
                                    && l.len() <= 4096
                                    && (l.starts_with("http://")
                                        || l.starts_with("https://")
                                        || l.starts_with("ferox://")
                                        || l.starts_with("file:///"))
                            })
                            .take(20)
                            .collect();
                        if IsIconic(hwnd).as_bool() {
                            let _ = ShowWindow(hwnd, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(hwnd);
                        state.tx.emit(AppEvent::ExternalOpenUrls(safe_urls));
                        return LRESULT(1);
                    }
                }
            }
            WM_QUERYENDSESSION => {
                return LRESULT(1);
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    state.tx.emit(AppEvent::WindowClosing);
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                state.tx.emit(AppEvent::WindowClosing);
                return LRESULT(0);
            }
            WM_DESTROY => {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn child_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_to_screen_preserves_coords_with_top_and_left_taskbars() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // Top taskbar of 40px: screen (120, 100) is workspace (120, 60)
        let work_top = RECT {
            left: 0,
            top: 40,
            right: 1920,
            bottom: 1080,
        };
        let ws_rc_top = RECT {
            left: 120,
            top: 60,
            right: 1320,
            bottom: 860,
        };
        let screen_top = workspace_rect_to_screen(ws_rc_top, mon, work_top);
        assert_eq!((screen_top.left, screen_top.top, screen_top.right, screen_top.bottom), (120, 100, 1320, 900));
        assert_eq!(
            clamp_window_rect_to_work(
                screen_top.left,
                screen_top.top,
                screen_top.right - screen_top.left,
                screen_top.bottom - screen_top.top,
                work_top
            ),
            (120, 100, 1200, 800)
        );

        // Left taskbar of 64px: screen (200, 80) is workspace (136, 80)
        let work_left = RECT {
            left: 64,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let ws_rc_left = RECT {
            left: 136,
            top: 80,
            right: 1336,
            bottom: 880,
        };
        let screen_left = workspace_rect_to_screen(ws_rc_left, mon, work_left);
        assert_eq!((screen_left.left, screen_left.top, screen_left.right, screen_left.bottom), (200, 80, 1400, 880));
        assert_eq!(
            clamp_window_rect_to_work(
                screen_left.left,
                screen_left.top,
                screen_left.right - screen_left.left,
                screen_left.bottom - screen_left.top,
                work_left
            ),
            (200, 80, 1200, 800)
        );

        // Secondary monitor on right with top taskbar of 48px
        let mon2 = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        let work2 = RECT {
            left: 1920,
            top: 48,
            right: 3840,
            bottom: 1080,
        };
        let ws_rc2 = RECT {
            left: 2020,
            top: 100,
            right: 3220,
            bottom: 900,
        };
        let screen2 = workspace_rect_to_screen(ws_rc2, mon2, work2);
        assert_eq!((screen2.left, screen2.top, screen2.right, screen2.bottom), (2020, 148, 3220, 948));
    }
}
