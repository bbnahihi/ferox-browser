use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWCP_ROUND, DWMSBT_MAINWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, SelectObject,
    SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    FF_SWISS, FW_MEDIUM, FW_SEMIBOLD, HBRUSH, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData, COPYDATASTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::{
    GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_LBUTTON, VK_MENU,
    VK_SHIFT,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, ShellExecuteW, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsChild, IsIconic, IsWindowVisible,
    IsZoomed, KillTimer, LoadCursorW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPlacement,
    SetWindowPos, ShowWindow, CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE,
    GWL_STYLE, GWLP_USERDATA, HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP,
    HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_SIZEWE, IMAGE_ICON, LR_SHARED, MINMAXINFO,
    NCCALCSIZE_PARAMS, SIZE_MINIMIZED, SM_CXICON, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CXSMICON,
    SM_CYICON, SM_CYSIZEFRAME, SM_CYSMICON, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SW_SHOWNOACTIVATE, WA_INACTIVE, WINDOWPLACEMENT,
    WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COPYDATA, WM_DESTROY, WM_DPICHANGED, WM_EXITSIZEMOVE,
    WM_GETMINMAXINFO, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOVE,
    WM_NCCALCSIZE, WM_NCCREATE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_SETICON, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

use crate::app::AppEvent;
use crate::os_integration::COPYDATA_OPEN_URLS;

pub const WM_APP_EVENT: u32 = WM_APP + 1;
pub const WM_APP_START_MP_DRAG: u32 = WM_APP + 2;
pub const TIMER_TAB_SLEEP: usize = 1001;
pub const TIMER_SESSION_SAVE: usize = 1002;
pub const TIMER_SIDEBAR_HOVER: usize = 1003;
pub const TIMER_SIDEBAR_ANIM: usize = 1004;
pub const TIMER_TOP_CHROME_HOVER: usize = 1005;
pub const TIMER_TOP_CHROME_ANIM: usize = 1006;
pub const TIMER_MEDIA_POLL: usize = 1007;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiniplayerAction {
    ReturnToTab,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlanceAction {
    PromoteToTab,
    CopyCleanUrl,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAction {
    SelectMenu,
    PinCurrent,
    OpenInTab,
    Close,
}

struct PanelPaintState {
    title: String,
    url: String,
    light_theme: bool,
    lang_en: bool,
    hover_btn: i32,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    hwnd_content: HWND,
    btn_menu: RECT,
    btn_pin: RECT,
    btn_open: RECT,
    btn_close: RECT,
}

struct GlancePaintState {
    title: String,
    url: String,
    light_theme: bool,
    lang_en: bool,
    hover_btn: i32,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    hwnd_content: HWND,
    btn_promote: RECT,
    btn_clean: RECT,
    btn_close: RECT,
}

type ResizeCallback = Box<dyn Fn(bool)>;
type MiniplayerResizeCallback = Box<dyn Fn(i32, i32)>;
type LayoutKey = (i32, i32, i32, i32, i32, i32, i32, i32, i32, i32);

thread_local! {
    static RESIZE_CALLBACK: RefCell<Option<ResizeCallback>> = const { RefCell::new(None) };
    static MINIPLAYER_RESIZE_CALLBACK: RefCell<Option<MiniplayerResizeCallback>> = const { RefCell::new(None) };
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

fn invoke_resize_callback(push_state: bool) {
    RESIZE_CALLBACK.with(|cell| {
        if let Ok(borrow) = cell.try_borrow() {
            if let Some(cb) = borrow.as_ref() {
                cb(push_state);
            }
        }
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

struct WindowState {
    tx: Sender<AppEvent>,
    is_minimized: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SplitPaintState {
    split_active: bool,
    split_x: i32,
    splitter_w: i32,
    active_is_left: bool,
    accent_rgb: u32,
    light_theme: bool,
    miniplayer_placeholder: bool,
    miniplayer_lang_en: bool,
}

impl Default for SplitPaintState {
    fn default() -> Self {
        Self {
            split_active: false,
            split_x: 0,
            splitter_w: 6,
            active_is_left: true,
            accent_rgb: 0x00F6823B,
            light_theme: false,
            miniplayer_placeholder: false,
            miniplayer_lang_en: false,
        }
    }
}

struct ContentPaneState {
    paint: Rc<RefCell<SplitPaintState>>,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
}

struct MiniplayerPaintState {
    is_topmost: bool,
    is_large: bool,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    hwnd_content: HWND,
    hwnd_bg: HWND,
}

struct SplitterState {
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    hwnd_content: HWND,
    dragging: Cell<bool>,
    paint: Rc<RefCell<SplitPaintState>>,
}

fn parse_hex_colorref(hex: &str) -> u32 {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let Ok(rgb) = u32::from_str_radix(clean, 16) {
            let r = (rgb >> 16) & 0xFF;
            let g = (rgb >> 8) & 0xFF;
            let b = rgb & 0xFF;
            return (b << 16) | (g << 8) | r;
        }
    }
    0x00F6823B
}

pub struct BrowserWindow {
    pub hwnd_main: HWND,
    pub hwnd_chrome: HWND,
    pub hwnd_chrome_float: HWND,
    pub hwnd_top_trigger: HWND,
    pub hwnd_sidebar: HWND,
    pub hwnd_sidebar_float: HWND,
    pub hwnd_edge_trigger: HWND,
    pub hwnd_content: HWND,
    pub hwnd_splitter: HWND,
    pub hwnd_popup: HWND,
    pub hwnd_miniplayer: HWND,
    pub hwnd_miniplayer_content: HWND,
    pub hwnd_miniplayer_bg: HWND,
    pub hwnd_glance: HWND,
    pub hwnd_glance_content: HWND,
    pub hwnd_panel: HWND,
    pub hwnd_panel_content: HWND,
    is_fullscreen: bool,
    saved_style: i32,
    saved_ex_style: i32,
    saved_placement: WINDOWPLACEMENT,
    last_layout: Cell<Option<LayoutKey>>,
    split_paint: Rc<RefCell<SplitPaintState>>,
    miniplayer_paint: Rc<RefCell<MiniplayerPaintState>>,
    glance_paint: Rc<RefCell<GlancePaintState>>,
    panel_paint: Rc<RefCell<PanelPaintState>>,
    miniplayer_positioned: Cell<bool>,
}

pub fn set_process_eco_qos(enable: bool) {
    unsafe {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

impl BrowserWindow {
    pub fn init_dpi() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn create(tx: Sender<AppEvent>, dev_mode: bool) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let cursor = LoadCursorW(None, IDC_ARROW)?;
            let bg_brush = CreateSolidBrush(COLORREF(0x001C1716));

            let main_class = if dev_mode {
                w!("FeroxBrowserMainWindowDev")
            } else {
                w!("FeroxBrowserMainWindow")
            };
            let child_class = w!("FeroxBrowserChildPane");
            let content_class = w!("FeroxBrowserContentPane");
            let splitter_class = w!("FeroxBrowserSplitter");
            let edge_class = w!("FeroxEdgeTrigger");
            let top_edge_class = w!("FeroxTopEdgeTrigger");
            let popup_class = w!("FeroxBrowserPopupWindow");
            let miniplayer_class = w!("FeroxMiniplayerWindow");
            let glance_class = w!("FeroxGlanceWindow");
            let panel_class = w!("FeroxSidePanelWindow");
            let size_cursor = LoadCursorW(None, IDC_SIZEWE)?;

            #[allow(clippy::manual_dangling_ptr)]
            let icon_res = PCWSTR(1usize as *const u16);
            let hicon_big = LoadImageW(
                Some(hinstance.into()),
                icon_res,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXICON),
                GetSystemMetrics(SM_CYICON),
                LR_SHARED,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default();
            let hicon_sm = LoadImageW(
                Some(hinstance.into()),
                icon_res,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            )
            .map(|h| HICON(h.0))
            .unwrap_or_default();

            let wc_main = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(main_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: hicon_big,
                hIconSm: hicon_sm,
                hCursor: cursor,
                hbrBackground: bg_brush,
                lpszClassName: main_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_main);

            let wc_child = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(child_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: child_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_child);

            let wc_content = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(content_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: content_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_content);

            let wc_splitter = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(splitter_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: size_cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: splitter_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_splitter);

            let wc_edge = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(edge_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: edge_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_edge);

            let wc_top_edge = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(top_edge_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: top_edge_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_top_edge);

            let wc_popup = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(popup_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: popup_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_popup);

            let wc_miniplayer = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(miniplayer_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: hicon_big,
                hIconSm: hicon_sm,
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: miniplayer_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_miniplayer);

            let wc_glance = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(glance_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: hicon_big,
                hIconSm: hicon_sm,
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: glance_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_glance);

            let wc_panel = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(panel_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: cursor,
                hbrBackground: HBRUSH(bg_brush.0),
                lpszClassName: panel_class,
                ..Default::default()
            };
            RegisterClassExW(&wc_panel);

            let state = Box::new(WindowState {
                tx: tx.clone(),
                is_minimized: Cell::new(false),
            });
            let state_ptr = Box::into_raw(state);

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
                Some(hinstance.into()),
                Some(state_ptr as *const _),
            )?;
            if !hicon_big.is_invalid() {
                let _ = SendMessageW(hwnd_main, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(hicon_big.0 as isize)));
            }
            if !hicon_sm.is_invalid() {
                let _ = SendMessageW(hwnd_main, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(hicon_sm.0 as isize)));
            }

            // Enable dark window border/accent + DWM shadow for borderless frame
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd_main,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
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

            let hwnd_chrome = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxChrome"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                1360,
                44,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                None,
            )?;

            let hwnd_sidebar = CreateWindowExW(
                Default::default(),
                child_class,
                w!("FeroxSidebar"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                44,
                232,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                None,
            )?;

            let edge_state = Box::new(WindowState {
                tx: tx.clone(),
                is_minimized: Cell::new(false),
            });
            let hwnd_edge_trigger = CreateWindowExW(
                Default::default(),
                edge_class,
                w!("FeroxEdgeTrigger"),
                WS_CHILD | WS_CLIPCHILDREN,
                0,
                44,
                6,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                Some(Box::into_raw(edge_state) as *const _),
            )?;

            let hwnd_sidebar_float = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                child_class,
                w!("FeroxSidebarFloat"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                232,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                None,
            )?;
            let round_pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd_sidebar_float,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
                std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );

            let top_edge_state = Box::new(WindowState {
                tx: tx.clone(),
                is_minimized: Cell::new(false),
            });
            let hwnd_top_trigger = CreateWindowExW(
                Default::default(),
                top_edge_class,
                w!("FeroxTopEdgeTrigger"),
                WS_CHILD | WS_CLIPCHILDREN,
                0,
                0,
                1360,
                5,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                Some(Box::into_raw(top_edge_state) as *const _),
            )?;

            let hwnd_chrome_float = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                child_class,
                w!("FeroxChromeFloat"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1360,
                44,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                None,
            )?;

            let split_paint = Rc::new(RefCell::new(SplitPaintState::default()));
            let content_state = Box::new(ContentPaneState {
                paint: Rc::clone(&split_paint),
                tx: tx.clone(),
                hwnd_main,
            });
            let content_paint_ptr = Box::into_raw(content_state);
            let hwnd_content = CreateWindowExW(
                Default::default(),
                content_class,
                w!("FeroxContent"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                232,
                44,
                1128,
                816,
                Some(hwnd_main),
                None,
                Some(hinstance.into()),
                Some(content_paint_ptr as *const _),
            )?;

            let splitter_state = Box::new(SplitterState {
                tx: tx.clone(),
                hwnd_main,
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
                Some(hinstance.into()),
                Some(Box::into_raw(splitter_state) as *const _),
            )?;

            let popup_state = Box::new(WindowState {
                tx: tx.clone(),
                is_minimized: Cell::new(false),
            });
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
                Some(hinstance.into()),
                Some(Box::into_raw(popup_state) as *const _),
            )?;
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
                hwnd_main,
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
                Some(hinstance.into()),
                Some(Box::into_raw(Box::new(Rc::clone(&miniplayer_paint))) as *const _),
            )?;
            let _ = DwmSetWindowAttribute(
                hwnd_miniplayer,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd_miniplayer,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
                std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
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
                Some(hinstance.into()),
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
                Some(hinstance.into()),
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
                let _ = SendMessageW(hwnd_miniplayer, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(hicon_big.0 as isize)));
            }
            if !hicon_sm.is_invalid() {
                let _ = SendMessageW(hwnd_miniplayer, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(hicon_sm.0 as isize)));
            }

            let glance_paint = Rc::new(RefCell::new(GlancePaintState {
                title: String::new(),
                url: String::new(),
                light_theme: false,
                lang_en: false,
                hover_btn: 0,
                tx: tx.clone(),
                hwnd_main,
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
                Some(hinstance.into()),
                Some(Box::into_raw(Box::new(Rc::clone(&glance_paint))) as *const _),
            )?;
            let _ = DwmSetWindowAttribute(
                hwnd_glance,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd_glance,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
                std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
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
                Some(hinstance.into()),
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
                hwnd_main,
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
                Some(hinstance.into()),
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
                Some(hinstance.into()),
                None,
            )?;
            panel_paint.borrow_mut().hwnd_content = hwnd_panel_content;

            let _ = ShowWindow(hwnd_main, SW_SHOWNORMAL);
            let _ = SetTimer(Some(hwnd_main), TIMER_TAB_SLEEP, 30_000, None);
            let _ = SetTimer(Some(hwnd_main), TIMER_SESSION_SAVE, 15_000, None);

            Ok(Self {
                hwnd_main,
                hwnd_chrome,
                hwnd_chrome_float,
                hwnd_top_trigger,
                hwnd_sidebar,
                hwnd_sidebar_float,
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
                split_paint,
                miniplayer_paint,
                glance_paint,
                panel_paint,
                miniplayer_positioned: Cell::new(false),
            })
        }
    }

    pub fn dpi_scale(&self) -> f64 {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd_main);
            if dpi == 0 {
                1.0
            } else {
                dpi as f64 / 96.0
            }
        }
    }

    pub fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd_main).as_bool() }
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
        chrome_height_css: f64,
        sidebar_width_css: f64,
        show_edge_trigger: bool,
        show_top_edge: bool,
        panel_width_css: f64,
    ) -> (i32, i32, i32, i32, i32) {
        let (w, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_inset_px = (self.top_inset_css() * scale).round() as i32;
        let chrome_h = if self.is_fullscreen || chrome_height_css <= 0.0 {
            0
        } else {
            ((chrome_height_css * scale).round() as i32).min((h - top_inset_px).max(1))
        };
        let top_edge_h = if !self.is_fullscreen && chrome_h == 0 && show_top_edge {
            (5.0 * scale).round().max(4.0) as i32
        } else {
            0
        };
        let content_y = top_inset_px + if chrome_h > 0 { chrome_h } else { top_edge_h };
        let content_h = (h - content_y).max(1);

        let sidebar_w = if self.is_fullscreen || sidebar_width_css <= 0.0 {
            0
        } else {
            ((sidebar_width_css * scale).round() as i32).min((w - 200).max(0))
        };

        let edge_w = if !self.is_fullscreen && sidebar_w == 0 && show_edge_trigger {
            (5.0 * scale).round().max(4.0) as i32
        } else {
            0
        };

        let content_x = if sidebar_w > 0 { sidebar_w } else { edge_w };
        let panel_w = if self.is_fullscreen || panel_width_css <= 0.0 {
            0
        } else {
            ((panel_width_css * scale).round() as i32).min((w - content_x - 260).max(0))
        };
        let content_w = (w - content_x - panel_w).max(1);
        let panel_x = content_x + content_w;

        let layout_key = (
            w,
            chrome_h,
            top_edge_h,
            sidebar_w,
            edge_w,
            content_x,
            content_y,
            content_w,
            content_h,
            panel_w,
        );
        if self.last_layout.get() == Some(layout_key) {
            return (w, chrome_h, sidebar_w, content_w, content_h);
        }
        self.last_layout.set(Some(layout_key));

        unsafe {
            if chrome_h == 0 {
                let _ = SetWindowPos(
                    self.hwnd_chrome,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_chrome,
                    Some(HWND_TOP),
                    0,
                    top_inset_px,
                    w,
                    chrome_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }

            if top_edge_h == 0 {
                let _ = SetWindowPos(
                    self.hwnd_top_trigger,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_top_trigger,
                    Some(HWND_TOP),
                    0,
                    top_inset_px,
                    w,
                    top_edge_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }

            if sidebar_w == 0 {
                let _ = SetWindowPos(
                    self.hwnd_sidebar,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_sidebar,
                    Some(HWND_TOP),
                    0,
                    content_y,
                    sidebar_w,
                    content_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }

            if edge_w == 0 {
                let _ = SetWindowPos(
                    self.hwnd_edge_trigger,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_edge_trigger,
                    Some(HWND_TOP),
                    0,
                    content_y,
                    edge_w,
                    content_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }

            let _ = SetWindowPos(
                self.hwnd_content,
                Some(HWND_TOP),
                content_x,
                content_y,
                content_w,
                content_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );

            if panel_w == 0 {
                let _ = SetWindowPos(
                    self.hwnd_panel,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                let header_h = (38.0 * scale).round() as i32;
                let _ = SetWindowPos(
                    self.hwnd_panel,
                    Some(HWND_TOP),
                    panel_x,
                    content_y,
                    panel_w,
                    content_h,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER,
                );
                let _ = SetWindowPos(
                    self.hwnd_panel_content,
                    None,
                    1,
                    header_h,
                    (panel_w - 1).max(1),
                    (content_h - header_h).max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        (w, chrome_h, sidebar_w, content_w, content_h)
    }

    pub fn floating_sidebar_metrics(
        &self,
        top_y_css: f64,
        bottom_inset_css: f64,
        full_width_css: f64,
    ) -> (i32, i32, i32, i32) {
        let (_, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_px = (top_y_css * scale).round() as i32;
        let bottom_px = (bottom_inset_css * scale).round() as i32;
        let full_w = (full_width_css * scale).round().max(180.0) as i32;
        let float_h = (h - top_px - bottom_px).max(120);
        let mut pt = POINT { x: 0, y: top_px };
        unsafe {
            let _ = ClientToScreen(self.hwnd_main, &mut pt);
        }
        (pt.x, pt.y, full_w, float_h)
    }

    pub fn position_floating_sidebar(
        &self,
        top_y_css: f64,
        bottom_inset_css: f64,
        visible_w_px: i32,
    ) -> i32 {
        let (x, y, _, float_h) =
            self.floating_sidebar_metrics(top_y_css, bottom_inset_css, 232.0);
        let vis_w = visible_w_px.max(1);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_sidebar_float,
                Some(HWND_TOP),
                x,
                y,
                vis_w,
                float_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = ShowWindow(self.hwnd_sidebar_float, SW_SHOWNOACTIVATE);
        }
        float_h
    }

    pub fn position_docked_slide(
        &self,
        chrome_height_css: f64,
        show_top_edge: bool,
        visible_sidebar_w_px: i32,
    ) -> (i32, i32) {
        let (w, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_inset_px = (self.top_inset_css() * scale).round() as i32;
        let chrome_h = if self.is_fullscreen || chrome_height_css <= 0.0 {
            0
        } else {
            ((chrome_height_css * scale).round() as i32).min((h - top_inset_px).max(1))
        };
        let top_edge_h = if !self.is_fullscreen && chrome_h == 0 && show_top_edge {
            (5.0 * scale).round().max(4.0) as i32
        } else {
            0
        };
        let content_y = top_inset_px + if chrome_h > 0 { chrome_h } else { top_edge_h };
        let content_h = (h - content_y).max(1);
        let vis_w = visible_sidebar_w_px.max(1);
        self.last_layout.set(None);
        unsafe {
            let _ = ShowWindow(self.hwnd_edge_trigger, SW_HIDE);
            let _ = ShowWindow(self.hwnd_sidebar, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                self.hwnd_sidebar,
                Some(HWND_TOP),
                0,
                content_y,
                vis_w,
                content_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = SetWindowPos(
                self.hwnd_content,
                Some(HWND_TOP),
                vis_w,
                content_y,
                w,
                content_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        (w, content_h)
    }

    pub fn hide_floating_sidebar(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_sidebar_float, SW_HIDE);
        }
    }

    pub fn start_sidebar_hover_timer(&self) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), TIMER_SIDEBAR_HOVER, 60, None);
        }
    }

    pub fn stop_sidebar_hover_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), TIMER_SIDEBAR_HOVER);
        }
    }

    pub fn start_sidebar_anim_timer(&self) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), TIMER_SIDEBAR_ANIM, 8, None);
        }
    }

    pub fn stop_sidebar_anim_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), TIMER_SIDEBAR_ANIM);
        }
    }

    pub fn is_cursor_in_floating_sidebar_target(
        &self,
        top_y_css: f64,
        bottom_inset_css: f64,
        full_width_css: f64,
        right_grace_px: i32,
    ) -> bool {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            let (sx, sy, full_w, float_h) =
                self.floating_sidebar_metrics(top_y_css, bottom_inset_css, full_width_css);
            pt.x >= sx
                && pt.x <= sx + full_w + right_grace_px
                && pt.y >= sy - 4
                && pt.y <= sy + float_h + 4
        }
    }

    pub fn floating_top_chrome_metrics(&self, full_height_css: f64) -> (i32, i32, i32, i32) {
        let (w, h) = self.client_size();
        let scale = self.dpi_scale();
        let top_px = (self.top_inset_css() * scale).round() as i32;
        let full_h = ((full_height_css * scale).round() as i32).min((h - top_px).max(1));
        let mut pt = POINT { x: 0, y: top_px };
        unsafe {
            let _ = ClientToScreen(self.hwnd_main, &mut pt);
        }
        (pt.x, pt.y, w, full_h.max(1))
    }

    pub fn position_floating_top_chrome(
        &self,
        full_height_css: f64,
        visible_h_px: i32,
        activate: bool,
    ) -> (i32, i32) {
        let (x, y, w, full_h) = self.floating_top_chrome_metrics(full_height_css);
        let vis_h = visible_h_px.max(1);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_chrome_float,
                Some(HWND_TOP),
                x,
                y,
                w,
                vis_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = ShowWindow(
                self.hwnd_chrome_float,
                if activate { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
        }
        (w, full_h)
    }

    pub fn hide_floating_top_chrome(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd_chrome_float, SW_HIDE);
        }
    }

    pub fn start_top_chrome_hover_timer(&self) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), TIMER_TOP_CHROME_HOVER, 40, None);
        }
    }

    pub fn stop_top_chrome_hover_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), TIMER_TOP_CHROME_HOVER);
        }
    }

    pub fn start_top_chrome_anim_timer(&self) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), TIMER_TOP_CHROME_ANIM, 8, None);
        }
    }

    pub fn stop_top_chrome_anim_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), TIMER_TOP_CHROME_ANIM);
        }
    }

    pub fn is_cursor_in_floating_top_chrome_target(
        &self,
        full_height_css: f64,
        bottom_grace_px: i32,
    ) -> bool {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            let (sx, sy, w, full_h) = self.floating_top_chrome_metrics(full_height_css);
            pt.x >= sx
                && pt.x <= sx + w
                && pt.y >= sy - 6
                && pt.y <= sy + full_h + bottom_grace_px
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

    pub fn start_drag(&self) {
        unsafe {
            let _ = ReleaseCapture();
            SendMessageW(
                self.hwnd_main,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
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
        let w = (width_css * scale).round().max(120.0) as i32;
        let h = (height_css * scale).round().max(80.0) as i32;
        let mut pt = POINT {
            x: (anchor_x_css * scale).round() as i32,
            y: (anchor_y_css * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd_main, &mut pt);

            let mut main_rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_main, &mut main_rc);
            if pt.x + w > main_rc.right - 8 {
                pt.x = (main_rc.right - 8 - w).max(main_rc.left + 8);
            }
            if pt.x < main_rc.left + 8 {
                pt.x = main_rc.left + 8;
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
        let w = (width_css * scale).round().max(120.0) as i32;
        let h = (height_css * scale).round().max(80.0) as i32;
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_popup, &mut rc);
            let mut main_rc = RECT::default();
            let _ = GetWindowRect(self.hwnd_main, &mut main_rc);
            let mut x = rc.left;
            if x + w > main_rc.right - 8 {
                x = (main_rc.right - 8 - w).max(main_rc.left + 8);
            }
            let _ = SetWindowPos(
                self.hwnd_popup,
                Some(HWND_TOP),
                x,
                rc.top,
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

    pub fn toggle_fullscreen(&mut self) -> bool {
        self.set_fullscreen(!self.is_fullscreen);
        self.is_fullscreen
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if self.is_fullscreen == fullscreen {
            return;
        }
        self.last_layout.set(None);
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
                let _ = SetWindowPos(
                    self.hwnd_splitter,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if changed {
                let _ = InvalidateRect(Some(self.hwnd_content), None, true);
                if active {
                    let _ = InvalidateRect(Some(self.hwnd_splitter), None, true);
                }
            }
        }
    }

    pub fn show_miniplayer(&self) -> (i32, i32, bool) {
        unsafe {
            let scale = {
                let d = GetDpiForWindow(self.hwnd_main);
                if d == 0 { 1.0 } else { d as f64 / 96.0 }
            };
            let is_topmost = self.miniplayer_paint.borrow().is_topmost;
            let z_order = if is_topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            if !self.miniplayer_positioned.replace(true) {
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
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(z_order),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd_miniplayer,
                    Some(z_order),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            let _ = ShowWindow(self.hwnd_miniplayer, SW_SHOWNOACTIVATE);
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd_miniplayer, &mut rc);
            let mp_dpi = GetDpiForWindow(self.hwnd_miniplayer);
            let mp_scale = if mp_dpi == 0 { scale } else { mp_dpi as f64 / 96.0 };
            let (cw, ch) = layout_miniplayer_content_child(
                self.hwnd_miniplayer_content,
                self.hwnd_miniplayer_bg,
                rc.right - rc.left,
                rc.bottom - rc.top,
                mp_scale,
            );
            let _ = InvalidateRect(Some(self.hwnd_miniplayer), None, false);
            (cw, ch, is_topmost)
        }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd_main).as_bool() }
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
        let z = if next_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                self.hwnd_miniplayer,
                Some(z),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        next_top
    }

    pub fn toggle_miniplayer_size(&self) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd_miniplayer);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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
                let nx = wr.right - new_w;
                let ny = wr.bottom - new_h;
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
            let _ = ShowWindow(self.hwnd_glance, SW_SHOW);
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
            let mut pt = POINT { x: 8, y: 38 };
            let _ = ClientToScreen(self.hwnd_panel, &mut pt);
            let _ = ScreenToClient(self.hwnd_main, &mut pt);
            let scale = self.dpi_scale().max(0.5);
            (pt.x as f64 / scale, pt.y as f64 / scale)
        }
    }

    pub fn start_media_poll_timer(&self) {
        unsafe {
            let _ = SetTimer(Some(self.hwnd_main), TIMER_MEDIA_POLL, 1000, None);
        }
    }

    pub fn stop_media_poll_timer(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd_main), TIMER_MEDIA_POLL);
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
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)
                .ok()?;
            dialog
                .SetTitle(w!("Chọn tệp dấu trang HTML"))
                .ok()?;
            let filters = [COMDLG_FILTERSPEC {
                pszName: w!("Bookmarks HTML (*.html;*.htm)"),
                pszSpec: w!("*.html;*.htm"),
            }];
            let _ = dialog.SetFileTypes(&filters);
            if dialog.Show(Some(self.hwnd_main)).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path_str = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            path_str.map(PathBuf::from)
        }
    }

    pub fn pick_extension_folder(&self) -> Option<PathBuf> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            dialog
                .SetTitle(w!("Chọn thư mục Extension (chứa manifest.json)"))
                .ok()?;
            if dialog.Show(Some(self.hwnd_main)).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path_str = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            path_str.map(PathBuf::from)
        }
    }

    pub fn pick_extension_package(&self) -> Option<PathBuf> {
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)
                .ok()?;
            dialog
                .SetTitle(w!("Chọn file Extension (.zip hoặc .crx)"))
                .ok()?;
            let filters = [COMDLG_FILTERSPEC {
                pszName: w!("Chrome / Edge Extension (*.zip;*.crx)"),
                pszSpec: w!("*.zip;*.crx"),
            }];
            let _ = dialog.SetFileTypes(&filters);
            if dialog.Show(Some(self.hwnd_main)).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path_str = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            path_str.map(PathBuf::from)
        }
    }
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr as *mut u16, utf16.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

pub fn open_shell_path(path: &str) {
    unsafe {
        let wide = HSTRING::from(path);
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn show_in_explorer(path: &str) {
    unsafe {
        let arg = HSTRING::from(format!("/select,\"{}\"", path));
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(arg.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn modifier_state() -> (bool, bool, bool) {
    unsafe {
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        (ctrl, shift, alt)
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
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
        mmi.ptMinTrackSize.x = (480.0 * scale).round() as i32;
        mmi.ptMinTrackSize.y = (360.0 * scale).round() as i32;
        return LRESULT(0);
    }

    if msg == WM_NCHITTEST {
        let res = DefWindowProcW(hwnd, msg, wparam, lparam);
        if res.0 == HTCLIENT as isize && !IsZoomed(hwnd).as_bool() {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let dpi = GetDpiForWindow(hwnd);
                let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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
                        let _ = state.tx.send(AppEvent::WindowMinimized(true));
                        let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
                    }
                } else {
                    if state.is_minimized.replace(false) {
                        let _ = state.tx.send(AppEvent::WindowMinimized(false));
                        let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
                    }
                    invoke_resize_callback(false);
                }
            }
            WM_DPICHANGED | WM_EXITSIZEMOVE => {
                invoke_resize_callback(true);
            }
            WM_MOVE => {
                let _ = state.tx.send(AppEvent::WindowMoved);
                let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
            WM_TIMER => {
                let _ = state.tx.send(AppEvent::TimerTick(wparam.0));
                if wparam.0 != TIMER_SIDEBAR_ANIM && wparam.0 != TIMER_TOP_CHROME_ANIM {
                    let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
                }
            }
            WM_COPYDATA => {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData == COPYDATA_OPEN_URLS && !cds.lpData.is_null() && cds.cbData <= 65536 {
                    let slice = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Ok(urls) = serde_json::from_slice::<Vec<String>>(slice) {
                        if IsIconic(hwnd).as_bool() {
                            let _ = ShowWindow(hwnd, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(hwnd);
                        let _ = state.tx.send(AppEvent::ExternalOpenUrls(urls));
                        let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
                        return LRESULT(1);
                    }
                }
            }
            WM_CLOSE => {
                let _ = state.tx.send(AppEvent::WindowClosing);
                let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
                let _ = DestroyWindow(hwnd);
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

unsafe extern "system" fn content_wnd_proc(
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
                let bg_brush = CreateSolidBrush(COLORREF(bg_color));
                FillRect(hdc, &rc, bg_brush);
                let _ = DeleteObject(HGDIOBJ(bg_brush.0));

                if state.miniplayer_placeholder {
                    let dpi = GetDpiForWindow(hwnd);
                    let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
                    let font_h = -(14.0 * scale).round() as i32;
                    let font = CreateFontW(
                        font_h,
                        0,
                        0,
                        0,
                        FW_MEDIUM.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                        w!("Segoe UI"),
                    );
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
                    let _ = pane
                        .tx
                        .send(AppEvent::MiniplayerCommand(MiniplayerAction::ReturnToTab));
                    let _ = PostMessageW(
                        Some(pane.hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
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

fn miniplayer_border_inset(scale: f64) -> i32 {
    (4.0 * scale).round().max(3.0) as i32
}

fn layout_miniplayer_content_child(
    hwnd_content: HWND,
    hwnd_bg: HWND,
    client_w: i32,
    client_h: i32,
    scale: f64,
) -> (i32, i32) {
    let inset = miniplayer_border_inset(scale);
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

unsafe extern "system" fn miniplayer_wnd_proc(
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
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<MiniplayerPaintState>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_rc = &*ptr;

    match msg {
        WM_NCHITTEST => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                let dpi = GetDpiForWindow(hwnd);
                let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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
            let bg_brush = CreateSolidBrush(COLORREF(0x00000000));
            FillRect(hdc, &rc, bg_brush);
            let _ = DeleteObject(HGDIOBJ(bg_brush.0));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_CLOSE => {
            let st = state_rc.borrow();
            let _ = st.tx.send(AppEvent::MiniplayerCommand(MiniplayerAction::Close));
            let _ = PostMessageW(Some(st.hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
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

unsafe extern "system" fn splitter_wnd_proc(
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
                let bg_brush = CreateSolidBrush(COLORREF(bg));
                FillRect(hdc, &rc, bg_brush);
                let _ = DeleteObject(HGDIOBJ(bg_brush.0));

                let cy = (rc.bottom - rc.top) / 2;
                let pill_rc = RECT {
                    left: ((rc.right - rc.left) / 2 - 1).max(0),
                    top: (cy - 14).max(4),
                    right: ((rc.right - rc.left) / 2 + 1).min(rc.right),
                    bottom: (cy + 14).min(rc.bottom - 4),
                };
                if pill_rc.bottom > pill_rc.top {
                    let pill_brush = CreateSolidBrush(COLORREF(pill));
                    FillRect(hdc, &pill_rc, pill_brush);
                    let _ = DeleteObject(HGDIOBJ(pill_brush.0));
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
                        let _ = state.tx.send(AppEvent::SplitRatioChanged(ratio));
                        let _ = PostMessageW(Some(state.hwnd_main), WM_APP_EVENT, WPARAM(0), LPARAM(0));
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
            WM_LBUTTONDBLCLK => {
                let _ = state.tx.send(AppEvent::SplitRatioChanged(0.5));
                let _ = PostMessageW(Some(state.hwnd_main), WM_APP_EVENT, WPARAM(0), LPARAM(0));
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

unsafe extern "system" fn edge_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_MOUSEMOVE => {
                let _ = state.tx.send(AppEvent::SidebarHoverEnter);
                let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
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

unsafe extern "system" fn top_edge_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_MOUSEMOVE => {
                let _ = state.tx.send(AppEvent::TopChromeHoverEnter);
                let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, WPARAM(0), LPARAM(0));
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

unsafe extern "system" fn popup_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;

    if !ptr.is_null() {
        let state = &*ptr;
        match msg {
            WM_ACTIVATE => {
                let active_flag = (wparam.0 & 0xFFFF) as u32;
                if active_flag == WA_INACTIVE {
                    let other = HWND(lparam.0 as *mut _);
                    if other != hwnd && !IsChild(hwnd, other).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        let _ = state.tx.send(AppEvent::PopupLostFocus);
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

fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

unsafe extern "system" fn glance_wnd_proc(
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
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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

            let bg_brush = CreateSolidBrush(COLORREF(bg_col));
            FillRect(hdc, &rc, bg_brush);
            let _ = DeleteObject(HGDIOBJ(bg_brush.0));

            let div_rc = RECT {
                left: 0,
                top: header_h - 1,
                right: rc.right,
                bottom: header_h,
            };
            let div_brush = CreateSolidBrush(COLORREF(border_col));
            FillRect(hdc, &div_rc, div_brush);
            let _ = DeleteObject(HGDIOBJ(div_brush.0));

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

            let draw_btn = |rect: RECT, bg: u32, fg: u32, label: &str, font: windows::Win32::Graphics::Gdi::HFONT| {
                let br = CreateSolidBrush(COLORREF(bg));
                FillRect(hdc, &rect, br);
                let _ = DeleteObject(HGDIOBJ(br.0));
                let _ = SetTextColor(hdc, COLORREF(fg));
                let old = SelectObject(hdc, HGDIOBJ(font.0));
                let mut wtxt: Vec<u16> = label.encode_utf16().collect();
                let mut tr = rect;
                let _ = DrawTextW(
                    hdc,
                    &mut wtxt,
                    &mut tr,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(hdc, old);
            };

            let font_h = -(12.0 * scale).round() as i32;
            let font_reg = CreateFontW(
                font_h,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            );
            let _ = SetBkMode(hdc, TRANSPARENT);

            let promote_lbl = if lang_en { "Open in Tab" } else { "Mở thành Tab" };
            let clean_lbl = if lang_en { "Clean URL" } else { "Copy URL sạch" };
            draw_btn(
                promote_rc,
                if hover_btn == 1 { promote_hover } else { promote_bg },
                0x00FFFFFF,
                promote_lbl,
                font_reg,
            );
            draw_btn(
                clean_rc,
                if hover_btn == 2 { btn_hover } else { btn_bg },
                text_col,
                clean_lbl,
                font_reg,
            );
            draw_btn(
                close_rc,
                if hover_btn == 3 { close_hover } else { btn_bg },
                if hover_btn == 3 { 0x00FFFFFF } else { text_col },
                "×",
                font_reg,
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
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(hdc, old);
            }

            let _ = DeleteObject(HGDIOBJ(font_reg.0));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut changed = false;
            {
                let mut st = state_rc.borrow_mut();
                let next = if pt_in_rect(&st.btn_promote, x, y) {
                    1
                } else if pt_in_rect(&st.btn_clean, x, y) {
                    2
                } else if pt_in_rect(&st.btn_close, x, y) {
                    3
                } else {
                    0
                };
                if st.hover_btn != next {
                    st.hover_btn = next;
                    changed = true;
                }
            }
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (act, tx, hwnd_main) = {
                let st = state_rc.borrow();
                let act = if pt_in_rect(&st.btn_promote, x, y) {
                    Some(GlanceAction::PromoteToTab)
                } else if pt_in_rect(&st.btn_clean, x, y) {
                    Some(GlanceAction::CopyCleanUrl)
                } else if pt_in_rect(&st.btn_close, x, y) {
                    Some(GlanceAction::Close)
                } else {
                    None
                };
                (act, st.tx.clone(), st.hwnd_main)
            };
            if let Some(a) = act {
                let _ = tx.send(AppEvent::GlanceCommand(a));
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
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
                if other != hwnd && !IsChild(hwnd, other).as_bool() {
                    let st = state_rc.borrow();
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = st.tx.send(AppEvent::GlanceCommand(GlanceAction::Close));
                    let _ = PostMessageW(
                        Some(st.hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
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

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(1);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<PanelPaintState>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_rc = &*ptr;

    match msg {
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as i16 as i32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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

            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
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

            let bg_br = CreateSolidBrush(COLORREF(bg_col));
            FillRect(hdc, &rc, bg_br);
            let _ = DeleteObject(HGDIOBJ(bg_br.0));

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

            let font_h = -(12.0 * scale).round() as i32;
            let font_reg = CreateFontW(
                font_h,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            );
            let _ = SetBkMode(hdc, TRANSPARENT);

            let draw_btn = |rect: RECT, bg: u32, fg: u32, label: &str, left_align: bool| {
                let br = CreateSolidBrush(COLORREF(bg));
                FillRect(hdc, &rect, br);
                let _ = DeleteObject(HGDIOBJ(br.0));
                let _ = SetTextColor(hdc, COLORREF(fg));
                let old = SelectObject(hdc, HGDIOBJ(font_reg.0));
                let mut wtxt: Vec<u16> = label.encode_utf16().collect();
                let mut tr = if left_align {
                    RECT {
                        left: rect.left + (6.0 * scale).round() as i32,
                        top: rect.top,
                        right: rect.right - (4.0 * scale).round() as i32,
                        bottom: rect.bottom,
                    }
                } else {
                    rect
                };
                let flags = if left_align {
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
                } else {
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
                };
                let _ = DrawTextW(hdc, &mut wtxt, &mut tr, flags);
                SelectObject(hdc, old);
            };

            let menu_label = if !title.is_empty() {
                format!("▾  {}", title)
            } else if !url.is_empty() {
                format!("▾  {}", url)
            } else if lang_en {
                "▾  Web Panels".to_string()
            } else {
                "▾  Bảng web".to_string()
            };
            draw_btn(
                menu_rc,
                if hover_btn == 1 { btn_hover } else { btn_bg },
                if title.is_empty() && url.is_empty() {
                    muted_col
                } else {
                    text_col
                },
                &menu_label,
                true,
            );
            draw_btn(
                pin_rc,
                if hover_btn == 2 { btn_hover } else { btn_bg },
                text_col,
                "+",
                false,
            );
            draw_btn(
                open_rc,
                if hover_btn == 3 { btn_hover } else { btn_bg },
                text_col,
                "↗",
                false,
            );
            draw_btn(
                close_rc,
                if hover_btn == 4 { close_hover } else { btn_bg },
                if hover_btn == 4 { 0x00FFFFFF } else { text_col },
                "×",
                false,
            );

            let _ = DeleteObject(HGDIOBJ(font_reg.0));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut changed = false;
            {
                let mut st = state_rc.borrow_mut();
                let next = if pt_in_rect(&st.btn_menu, x, y) {
                    1
                } else if pt_in_rect(&st.btn_pin, x, y) {
                    2
                } else if pt_in_rect(&st.btn_open, x, y) {
                    3
                } else if pt_in_rect(&st.btn_close, x, y) {
                    4
                } else {
                    0
                };
                if st.hover_btn != next {
                    st.hover_btn = next;
                    changed = true;
                }
            }
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (act, tx, hwnd_main) = {
                let st = state_rc.borrow();
                let act = if pt_in_rect(&st.btn_menu, x, y) {
                    Some(PanelAction::SelectMenu)
                } else if pt_in_rect(&st.btn_pin, x, y) {
                    Some(PanelAction::PinCurrent)
                } else if pt_in_rect(&st.btn_open, x, y) {
                    Some(PanelAction::OpenInTab)
                } else if pt_in_rect(&st.btn_close, x, y) {
                    Some(PanelAction::Close)
                } else {
                    None
                };
                (act, st.tx.clone(), st.hwnd_main)
            };
            if let Some(a) = act {
                let _ = tx.send(AppEvent::PanelCommand(a));
                let _ = PostMessageW(
                    Some(hwnd_main),
                    WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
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
