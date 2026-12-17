use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use base64::Engine;
use chrono::Utc;
use directories::UserDirs;
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2BrowserExtension, ICoreWebView2Controller,
    ICoreWebView2DownloadOperation, ICoreWebView2Environment, ICoreWebView2Profile7,
    ICoreWebView2_8,
};
use windows_core::Interface;

use crate::adblock_engine::{
    compile_engine_off_thread, download_filter_lists, extract_host, AdblockEngine, CompiledEngine,
};
use crate::extensions::{build_extension_info, unpack_extension_package};
use crate::importer::{
    default_export_path, detect_installed_browsers, export_netscape_bookmarks_html,
    import_from_detected_browser, parse_netscape_bookmarks_html, BrowserEngineKind,
};
use crate::ipc::{
    BookmarkItem, BrowserSettings, BrowserStateSnapshot, DownloadItem, ExtensionInfo, HostEvent,
    MediaSessionInfo, OmniboxSuggestion, TabSummary, UiCommand, UpdateStatusInfo, WebPanelItem,
    WorkspaceInfo,
};
use crate::media_bridge::{
    build_enter_miniplayer_script, build_media_action_script, build_set_pinned_script,
    RawMediaSnapshot, MEDIA_BRIDGE_SCRIPT, MEDIA_EXIT_MINIPLAYER_SCRIPT, MEDIA_SNAPSHOT_SCRIPT,
};
use crate::os_integration::{open_default_apps_settings, register_default_browser};
use crate::reader_mode::READER_MODE_TOGGLE_SCRIPT;
use crate::storage::{ExtensionMeta, Storage, StoredSessionTab, StoredWebPanel};
use crate::updater::{self, UpdateReleaseInfo};
use crate::url_cleaner::clean_tracking_url;
use crate::webview::{
    add_browser_extension, add_document_created_script,
    add_document_created_script_fire_and_forget, attach_accelerator_handler,
    attach_internal_message_handler, capture_screenshot_cdp, clear_browsing_data,
    clear_site_cookies, configure_virtual_host, create_controller_sync, create_controllers_batch,
    execute_find_in_page, execute_media_exit_script_and_close, execute_media_script,
    execute_script, execute_simple_script, get_profile7, navigate, post_json, refresh_extensions,
    remove_document_created_script, remove_extension, resume_webview, set_controller_bounds,
    set_controller_bounds_rect, set_controller_parent, set_controller_visible,
    set_extension_enabled, set_memory_target_low, try_suspend_webview, url_origin,
    wire_glance_events, wire_side_panel_events, wire_tab_events, VIRTUAL_HOST,
};
use crate::window::{
    copy_text_to_clipboard, open_shell_path, set_process_eco_qos, show_in_explorer, BrowserWindow,
    GlanceAction, MiniplayerAction, PanelAction, TIMER_MEDIA_POLL, TIMER_SESSION_SAVE,
    TIMER_SIDEBAR_ANIM, TIMER_SIDEBAR_HOVER, TIMER_TAB_SLEEP, TIMER_TOP_CHROME_ANIM,
    TIMER_TOP_CHROME_HOVER,
};
use crate::youtube_adblock::YOUTUBE_ADBLOCK_SCRIPT;

const FLOATING_SIDEBAR_BOTTOM_CSS: f64 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarAnimKind {
    FloatingOpen,
    FloatingClose,
    DockedOpen,
    DockedClose,
}

#[derive(Clone, Copy)]
struct SidebarAnim {
    kind: SidebarAnimKind,
    started_at: Instant,
    duration_ms: f64,
    from_progress: f64,
    to_progress: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopChromeAnimKind {
    Open,
    Close,
}

#[derive(Clone, Copy)]
struct TopChromeAnim {
    kind: TopChromeAnimKind,
    started_at: Instant,
    duration_ms: f64,
    from_progress: f64,
    to_progress: f64,
}

pub struct ExtensionRuntime {
    pub id: String,
    pub wv_name: String,
    pub enabled: bool,
    pub com: ICoreWebView2BrowserExtension,
}

pub enum AppEvent {
    WindowMinimized(bool),
    WindowMoved,
    WindowClosing,
    SidebarHoverEnter,
    TopChromeHoverEnter,
    TimerTick(usize),
    PopupLostFocus,
    Shortcut {
        vk: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    WebMessage {
        source_tag: &'static str,
        json: String,
    },
    AdBlocked,
    TabNavStarting {
        tab_id: u64,
        url: String,
    },
    TabNavCompleted {
        tab_id: u64,
        url: String,
        title: String,
        can_back: bool,
        can_fwd: bool,
    },
    TabSourceChanged {
        tab_id: u64,
        url: String,
    },
    TabTitleChanged {
        tab_id: u64,
        title: String,
    },
    TabHistoryChanged {
        tab_id: u64,
        can_back: bool,
        can_fwd: bool,
    },
    TabFaviconChanged {
        tab_id: u64,
        favicon_url: String,
    },
    TabAudioChanged {
        tab_id: u64,
        is_muted: Option<bool>,
        is_playing: Option<bool>,
    },
    OpenUrlInNewTab {
        url: String,
        from_tab_id: u64,
    },
    HtmlFullscreenChanged(bool),
    DownloadStarted {
        id: u64,
        url: String,
        save_path: String,
        total_bytes: i64,
        operation: ICoreWebView2DownloadOperation,
    },
    DownloadProgress {
        id: u64,
        received_bytes: i64,
        total_bytes: i64,
        state: String,
        can_resume: bool,
    },
    FilterListsDownloaded(Vec<(String, usize, i64)>),
    AdblockEngineCompiled {
        generation: u64,
        compiled: CompiledEngine,
    },
    ExtensionAdded(Result<(String, String, String), String>),
    ExtensionsRefreshed(Vec<ExtensionRuntime>),
    ExtensionRemoved(String),
    RequestRefreshExtensions,
    FindResult {
        query: String,
        found: bool,
    },
    ExternalOpenUrls(Vec<String>),
    TabGotFocus(u64),
    SplitRatioChanged(f64),
    SiteCookiesCleared {
        host: String,
        count: u32,
    },
    BrowsingDataCleared(bool),
    TabScriptRegistered {
        tab_id: u64,
        script_id: String,
    },
    TabMediaSnapshot {
        tab_id: u64,
        snapshot: Option<RawMediaSnapshot>,
    },
    MiniplayerCommand(MiniplayerAction),
    MiniplayerBridge {
        tab_id: u64,
        nonce: u64,
        act: String,
    },
    MiniplayerPopupCreated {
        tab_id: u64,
        nonce: u64,
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
    },
    OpenGlance {
        url: String,
    },
    GlanceCommand(GlanceAction),
    GlanceNavUpdated {
        url: String,
        title: String,
    },
    PanelCommand(PanelAction),
    SidePanelNavUpdated {
        url: String,
        title: String,
    },
    ScreenshotCaptured {
        base64_png: Option<String>,
        error: Option<String>,
    },
}

struct TabState {
    id: u64,
    title: String,
    url: String,
    favicon_url: String,
    is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    is_pinned: bool,
    is_muted: bool,
    is_playing_audio: bool,
    is_sleeping: bool,
    is_suspended: bool,
    is_private: bool,
    zoom_factor: f64,
    workspace_id: String,
    yt_adblock_script_id: Option<String>,
    media_snapshot: Option<RawMediaSnapshot>,
    last_active: Instant,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
}

struct ClosedTabEntry {
    url: String,
    title: String,
    is_pinned: bool,
    workspace_id: String,
}

pub struct BrowserApp {
    data_dir: PathBuf,
    ui_dir: PathBuf,
    window: BrowserWindow,
    env: ICoreWebView2Environment,
    profile7: Option<ICoreWebView2Profile7>,
    chrome_ctrl: ICoreWebView2Controller,
    chrome_wv: ICoreWebView2,
    sidebar_ctrl: ICoreWebView2Controller,
    sidebar_wv: ICoreWebView2,
    popup_ctrl: Option<ICoreWebView2Controller>,
    popup_wv: Option<ICoreWebView2>,
    ext_popup_ctrl: Option<ICoreWebView2Controller>,
    ext_popup_wv: Option<ICoreWebView2>,

    storage: Storage,
    adblock: Arc<RwLock<AdblockEngine>>,
    settings: BrowserSettings,
    bookmarks_cache: Vec<BookmarkItem>,

    tabs: Vec<TabState>,
    active_tab_id: u64,
    next_tab_id: u64,
    closed_tabs: Vec<ClosedTabEntry>,

    workspaces: Vec<WorkspaceInfo>,
    active_workspace_id: String,
    workspace_last_tab: HashMap<String, u64>,
    split_pair: Option<(u64, u64)>,
    split_ratio: f64,
    site_permissions: Arc<RwLock<HashMap<(String, String), String>>>,

    downloads: Vec<DownloadItem>,
    download_ops: HashMap<u64, ICoreWebView2DownloadOperation>,

    extensions_runtime: Vec<ExtensionRuntime>,
    extensions_meta: HashMap<String, ExtensionMeta>,
    extensions_cache: Vec<ExtensionInfo>,

    find_bar_open: bool,
    popup_kind: Option<String>,
    popup_is_extension: bool,
    sidebar_hover_open: bool,
    sidebar_leave_since: Option<Instant>,
    sidebar_progress: f64,
    sidebar_anim: Option<SidebarAnim>,
    top_chrome_hover_open: bool,
    top_chrome_leave_since: Option<Instant>,
    top_chrome_progress: f64,
    top_chrome_anim: Option<TopChromeAnim>,
    chrome_input_focused: bool,
    chrome_pending_while_hidden: bool,
    miniplayer_tab_id: Option<u64>,
    miniplayer_nonce: u64,
    miniplayer_nonce_seq: u64,
    miniplayer_popup_ctrl: Option<ICoreWebView2Controller>,
    miniplayer_popup_wv: Option<ICoreWebView2>,
    miniplayer_reparented: bool,
    miniplayer_auto_opened: bool,
    miniplayer_pending: Arc<Mutex<Option<(u64, u64)>>>,
    glance_ctrl: Option<ICoreWebView2Controller>,
    glance_wv: Option<ICoreWebView2>,
    glance_profile: Option<String>,
    glance_url: String,
    glance_title: String,
    glance_open: bool,
    favicon_cache: HashMap<String, String>,
    web_panels: Vec<WebPanelItem>,
    side_panel_open: bool,
    side_panel_url: String,
    side_panel_title: String,
    side_panel_ctrl: Option<ICoreWebView2Controller>,
    side_panel_wv: Option<ICoreWebView2>,
    side_panel_suspended: bool,
    prewarm_newtab: Option<(ICoreWebView2Controller, ICoreWebView2)>,
    update_status: UpdateStatusInfo,
    last_release_info: Option<UpdateReleaseInfo>,
    update_check_tx: Sender<Result<UpdateReleaseInfo, String>>,
    update_check_rx: Receiver<Result<UpdateReleaseInfo, String>>,
    update_dl_tx: Sender<Result<PathBuf, String>>,
    update_dl_rx: Receiver<Result<PathBuf, String>>,
    last_maximized: bool,
    omnibox_suggestions: Vec<OmniboxSuggestion>,
    omnibox_selected: Option<usize>,
    last_adblock_chrome_push: Instant,
    adblock_push_dirty: bool,
    last_adblock_counter_save: Instant,
    adblock_enabled_flag: Arc<AtomicBool>,
    adblock_event_pending: Arc<AtomicBool>,
    chrome_state_dirty: bool,
    sidebar_state_dirty: bool,
    sidebar_pending_while_hidden: bool,
    last_sidebar_sig: u64,
    session_dirty: bool,
    last_download_persist: Instant,
    last_download_ui_push: Instant,
    tx: Sender<AppEvent>,
    filter_rx: Receiver<Vec<(String, usize, i64)>>,
    filter_tx: Sender<Vec<(String, usize, i64)>>,
    engine_rx: Receiver<(u64, CompiledEngine)>,
    engine_tx: Sender<(u64, CompiledEngine)>,
    adblock_rebuild_gen: u64,
}

impl BrowserApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        data_dir: PathBuf,
        ui_dir: PathBuf,
        window: BrowserWindow,
        env: ICoreWebView2Environment,
        storage: Storage,
        adblock: Arc<RwLock<AdblockEngine>>,
        mut settings: BrowserSettings,
        startup_urls: Vec<String>,
        tx: Sender<AppEvent>,
    ) -> Result<Self, String> {
        let downloads = storage.list_downloads();
        let bookmarks_cache = storage.list_bookmarks();
        let favicon_cache: HashMap<String, String> =
            storage.list_favicons(500).unwrap_or_default().into_iter().collect();
        let web_panels: Vec<WebPanelItem> = storage
            .list_web_panels()
            .unwrap_or_default()
            .into_iter()
            .map(|p| WebPanelItem {
                id: p.id,
                title: p.title,
                url: p.url,
                sort_order: p.sort_order,
            })
            .collect();
        let default_panel_url = web_panels
            .first()
            .map(|p| p.url.clone())
            .unwrap_or_else(|| "https://en.wikipedia.org".to_string());
        let default_panel_title = web_panels
            .first()
            .map(|p| p.title.clone())
            .unwrap_or_else(|| "Wikipedia".to_string());
        let workspaces = storage.list_workspaces();
        let active_workspace_id = if workspaces.iter().any(|w| w.id == settings.active_workspace_id) {
            settings.active_workspace_id.clone()
        } else {
            let fallback = workspaces
                .first()
                .map(|w| w.id.clone())
                .unwrap_or_else(|| "default".to_string());
            settings.active_workspace_id = fallback.clone();
            fallback
        };
        let site_permissions = Arc::new(RwLock::new(storage.list_all_site_permissions()));
        let extensions_meta: HashMap<String, ExtensionMeta> = storage
            .list_extension_meta()
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();

        let mut shell_ctrls = create_controllers_batch(
            &env,
            &[(window.hwnd_chrome, false), (window.hwnd_sidebar, false)],
        )?;
        let (sidebar_ctrl, sidebar_wv) = shell_ctrls.pop().unwrap();
        let (chrome_ctrl, chrome_wv) = shell_ctrls.pop().unwrap();

        // Configure Chrome WebView
        configure_virtual_host(&chrome_wv, &ui_dir);
        attach_accelerator_handler(&chrome_ctrl, tx.clone(), window.hwnd_main);
        attach_internal_message_handler(&chrome_wv, tx.clone(), window.hwnd_main, "chrome");
        set_memory_target_low(&chrome_wv, true);
        unsafe {
            if let Ok(s) = chrome_wv.Settings() {
                let _ = s.SetAreDefaultContextMenusEnabled(false);
                let _ = s.SetIsStatusBarEnabled(false);
            }
        }
        navigate(&chrome_wv, &format!("https://{}/chrome.html", VIRTUAL_HOST));

        // Configure Sidebar WebView (Zen-style left vertical tabs)
        configure_virtual_host(&sidebar_wv, &ui_dir);
        attach_accelerator_handler(&sidebar_ctrl, tx.clone(), window.hwnd_main);
        attach_internal_message_handler(&sidebar_wv, tx.clone(), window.hwnd_main, "sidebar");
        set_memory_target_low(&sidebar_wv, true);
        unsafe {
            if let Ok(s) = sidebar_wv.Settings() {
                let _ = s.SetAreDefaultContextMenusEnabled(false);
                let _ = s.SetIsStatusBarEnabled(false);
            }
        }
        navigate(&sidebar_wv, &format!("https://{}/sidebar.html", VIRTUAL_HOST));

        let profile7 = get_profile7(&chrome_wv);
        let (filter_tx, filter_rx) = mpsc::channel();
        let (engine_tx, engine_rx) = mpsc::channel();
        let (update_check_tx, update_check_rx) = mpsc::channel();
        let (update_dl_tx, update_dl_rx) = mpsc::channel();
        let initial_maximized = window.is_maximized();
        let initial_sidebar_progress = if settings.sidebar_collapsed { 0.0 } else { 1.0 };
        let initial_top_chrome_progress = if settings.auto_hide_top_bar { 0.0 } else { 1.0 };
        let adblock_enabled_flag = Arc::new(AtomicBool::new(settings.adblock_enabled));
        let adblock_event_pending = Arc::new(AtomicBool::new(false));

        let mut app = Self {
            data_dir,
            ui_dir,
            window,
            env,
            profile7,
            chrome_ctrl,
            chrome_wv,
            sidebar_ctrl,
            sidebar_wv,
            popup_ctrl: None,
            popup_wv: None,
            ext_popup_ctrl: None,
            ext_popup_wv: None,
            storage,
            adblock,
            settings,
            bookmarks_cache,
            tabs: Vec::new(),
            active_tab_id: 0,
            next_tab_id: 1,
            closed_tabs: Vec::new(),
            workspaces,
            active_workspace_id,
            workspace_last_tab: HashMap::new(),
            split_pair: None,
            split_ratio: 0.5,
            site_permissions,
            downloads,
            download_ops: HashMap::new(),
            extensions_runtime: Vec::new(),
            extensions_meta,
            extensions_cache: Vec::new(),
            find_bar_open: false,
            popup_kind: None,
            popup_is_extension: false,
            sidebar_hover_open: false,
            sidebar_leave_since: None,
            sidebar_progress: initial_sidebar_progress,
            sidebar_anim: None,
            top_chrome_hover_open: false,
            top_chrome_leave_since: None,
            top_chrome_progress: initial_top_chrome_progress,
            top_chrome_anim: None,
            chrome_input_focused: false,
            chrome_pending_while_hidden: false,
            miniplayer_tab_id: None,
            miniplayer_nonce: 0,
            miniplayer_nonce_seq: 1,
            miniplayer_popup_ctrl: None,
            miniplayer_popup_wv: None,
            miniplayer_reparented: false,
            miniplayer_auto_opened: false,
            miniplayer_pending: Arc::new(Mutex::new(None)),
            glance_ctrl: None,
            glance_wv: None,
            glance_profile: None,
            glance_url: String::new(),
            glance_title: String::new(),
            glance_open: false,
            favicon_cache,
            web_panels,
            side_panel_open: false,
            side_panel_url: default_panel_url,
            side_panel_title: default_panel_title,
            side_panel_ctrl: None,
            side_panel_wv: None,
            side_panel_suspended: false,
            prewarm_newtab: None,
            update_status: UpdateStatusInfo::default(),
            last_release_info: None,
            update_check_tx,
            update_check_rx,
            update_dl_tx,
            update_dl_rx,
            last_maximized: initial_maximized,
            omnibox_suggestions: Vec::new(),
            omnibox_selected: None,
            last_adblock_chrome_push: Instant::now(),
            adblock_push_dirty: false,
            last_adblock_counter_save: Instant::now(),
            adblock_enabled_flag,
            adblock_event_pending,
            chrome_state_dirty: false,
            sidebar_state_dirty: false,
            sidebar_pending_while_hidden: false,
            last_sidebar_sig: 0,
            session_dirty: false,
            last_download_persist: Instant::now(),
            last_download_ui_push: Instant::now(),
            tx,
            filter_rx,
            filter_tx,
            engine_rx,
            engine_tx,
            adblock_rebuild_gen: 0,
        };

        app.update_layout();
        app.restore_or_open_initial_tabs();
        for url in startup_urls {
            app.create_tab(&url, false, true, false);
        }
        app.warm_newtab_pool();

        if let Some(p7) = &app.profile7 {
            refresh_extensions(p7, app.tx.clone(), app.window.hwnd_main);
        }

        // Auto-fetch full EasyList/EasyPrivacy/PeterLowe on background thread if not yet cached
        let should_fetch = {
            let guard = app.adblock.read().unwrap();
            app.settings.auto_update_lists && !guard.has_cached_lists()
        };
        if should_fetch {
            app.start_filter_list_update();
        }

        Ok(app)
    }

    fn restore_or_open_initial_tabs(&mut self) {
        if self.settings.restore_session {
            let saved = self.storage.load_session_tabs();
            if !saved.is_empty() {
                let mut active_id = None;
                for st in saved {
                    let id = self.next_tab_id;
                    self.next_tab_id += 1;
                    let display = to_display_url(&st.url);
                    let title = if st.title.is_empty() {
                        if display.starts_with("ferox://newtab") {
                            "Tab mới".to_string()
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
                    let tab = TabState {
                        id,
                        title,
                        url: display,
                        favicon_url: String::new(),
                        is_loading: false,
                        can_go_back: false,
                        can_go_forward: false,
                        is_pinned: st.is_pinned,
                        is_muted: false,
                        is_playing_audio: false,
                        is_sleeping: true,
                        is_suspended: false,
                        is_private: false,
                        zoom_factor: 1.0,
                        workspace_id: ws_id,
                        yt_adblock_script_id: None,
                        media_snapshot: None,
                        last_active: Instant::now(),
                        controller: None,
                        webview: None,
                    };
                    if st.is_pinned {
                        let insert_at = self.tabs.iter().filter(|t| t.is_pinned).count();
                        self.tabs.insert(insert_at, tab);
                    } else {
                        self.tabs.push(tab);
                    }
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
                return;
            }
        }
        let home = self.settings.home_url.clone();
        self.create_tab(&home, false, true, false);
    }

    pub fn full_chrome_height_css(&self) -> f64 {
        let mut h = 44.0;
        if self.settings.show_bookmarks_bar {
            h += 30.0;
        }
        if self.find_bar_open {
            h += 40.0;
        }
        h
    }

    pub fn docked_chrome_height_css(&self) -> f64 {
        if self.settings.auto_hide_top_bar {
            0.0
        } else {
            self.full_chrome_height_css()
        }
    }

    fn top_offset_for_content_css(&self) -> f64 {
        if self.window.is_fullscreen() {
            0.0
        } else if self.settings.auto_hide_top_bar {
            5.0
        } else {
            self.full_chrome_height_css()
        }
    }

    pub fn sidebar_width_css(&self) -> f64 {
        if self.settings.sidebar_collapsed {
            0.0
        } else {
            232.0
        }
    }

    fn floating_top_css(&self) -> f64 {
        self.window.top_inset_css() + self.top_offset_for_content_css() + 6.0
    }

    fn prewarm_floating_sidebar(&self) {
        let (_, _, full_w, float_h) = self.window.floating_sidebar_metrics(
            self.floating_top_css(),
            FLOATING_SIDEBAR_BOTTOM_CSS,
            232.0,
        );
        set_controller_parent(&self.sidebar_ctrl, self.window.hwnd_sidebar_float);
        set_controller_bounds_rect(&self.sidebar_ctrl, 0, 0, full_w, float_h);
        set_controller_visible(&self.sidebar_ctrl, true);
    }

    fn prewarm_floating_top_chrome(&self) {
        let (_, _, w, full_h) = self
            .window
            .floating_top_chrome_metrics(self.full_chrome_height_css());
        set_controller_parent(&self.chrome_ctrl, self.window.hwnd_chrome_float);
        set_controller_bounds_rect(&self.chrome_ctrl, 0, 0, w, full_h);
        set_controller_visible(&self.chrome_ctrl, true);
    }

    fn active_split_pair(&self) -> Option<(u64, u64)> {
        let (l, r) = self.split_pair?;
        if l == r {
            return None;
        }
        if self.active_tab_id != l && self.active_tab_id != r {
            return None;
        }
        if self.tabs.iter().any(|t| t.id == l) && self.tabs.iter().any(|t| t.id == r) {
            Some((l, r))
        } else {
            None
        }
    }

    fn active_workspace_color(&self) -> &str {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active_workspace_id)
            .map(|w| w.color.as_str())
            .unwrap_or("#3b82f6")
    }

    fn sync_miniplayer_tab_hosting(&self) {
        if self.miniplayer_reparented {
            return;
        }
        let Some(mp_id) = self.miniplayer_tab_id else {
            return;
        };
        let main_visible = !self.window.is_minimized()
            && match self.active_split_pair() {
                Some((l, r)) => mp_id == l || mp_id == r,
                None => mp_id == self.active_tab_id,
            };
        if let Some(tab) = self.tabs.iter().find(|t| t.id == mp_id) {
            if let Some(ctrl) = &tab.controller {
                if main_visible {
                    set_controller_parent(ctrl, self.window.hwnd_content);
                    set_controller_visible(ctrl, true);
                } else {
                    set_controller_parent(ctrl, self.window.hwnd_miniplayer_bg);
                    let (cw, ch) = self.window.miniplayer_content_size();
                    set_controller_bounds(ctrl, cw, ch);
                    set_controller_visible(ctrl, true);
                }
            }
        }
    }

    fn layout_content_panes(&self, content_w: i32, content_h: i32) {
        self.sync_miniplayer_tab_hosting();
        let light = self.settings.theme == "light";
        let accent = self.active_workspace_color();
        let mp_lang_en = self.settings.language == "en";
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
                    if let Some(ctrl) = &left_tab.controller {
                        set_controller_bounds_rect(ctrl, 0, top_bar, split_x, content_h.max(top_bar + 1));
                        set_controller_visible(ctrl, true);
                    }
                }
            }
            if let Some(right_tab) = self.tabs.iter().find(|t| t.id == r) {
                if !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(r)) {
                    if let Some(ctrl) = &right_tab.controller {
                        set_controller_bounds_rect(
                            ctrl,
                            right_x,
                            top_bar,
                            content_w.max(right_x + 1),
                            content_h.max(top_bar + 1),
                        );
                        set_controller_visible(ctrl, true);
                    }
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
                    if let Some(ctrl) = &tab.controller {
                        set_controller_bounds(ctrl, content_w, content_h);
                    }
                }
            }
        }
    }

    pub fn panel_width_css(&self) -> f64 {
        if self.side_panel_open {
            360.0
        } else {
            0.0
        }
    }

    pub fn update_layout(&self) {
        let show_edge = !self.sidebar_hover_open && self.sidebar_anim.is_none();
        let show_top_edge = self.settings.auto_hide_top_bar;
        let (w, chrome_h, sidebar_w, content_w, content_h) = self.window.layout_panes(
            self.docked_chrome_height_css(),
            self.sidebar_width_css(),
            show_edge,
            show_top_edge,
            self.panel_width_css(),
        );
        if chrome_h > 0 {
            set_controller_parent(&self.chrome_ctrl, self.window.hwnd_chrome);
            set_controller_visible(&self.chrome_ctrl, true);
            set_controller_bounds(&self.chrome_ctrl, w, chrome_h.max(1));
        } else if self.top_chrome_hover_open && self.top_chrome_anim.is_none() {
            let full_css = self.full_chrome_height_css();
            let (_, _, fw, fh) = self.window.floating_top_chrome_metrics(full_css);
            self.window.position_floating_top_chrome(full_css, fh, false);
            set_controller_bounds_rect(&self.chrome_ctrl, 0, 0, fw, fh);
        } else if !self.top_chrome_hover_open && self.top_chrome_anim.is_none() {
            self.prewarm_floating_top_chrome();
        }
        if sidebar_w > 0 {
            set_controller_parent(&self.sidebar_ctrl, self.window.hwnd_sidebar);
            set_controller_visible(&self.sidebar_ctrl, true);
            set_controller_bounds(&self.sidebar_ctrl, sidebar_w, content_h.max(1));
        } else if !self.sidebar_hover_open && self.sidebar_anim.is_none() {
            self.prewarm_floating_sidebar();
        }
        self.layout_content_panes(content_w, content_h);
        if self.side_panel_open {
            if let Some(ctrl) = &self.side_panel_ctrl {
                let (pw, ph) = self.window.panel_content_size();
                set_controller_bounds(ctrl, pw, ph);
                set_controller_visible(ctrl, true);
            }
        }
    }

    pub fn handle_live_resize(&mut self, force_push_state: bool) {
        if self.sidebar_hover_open || self.sidebar_anim.is_some() {
            self.hide_floating_sidebar_immediately();
        }
        if self.top_chrome_hover_open || self.top_chrome_anim.is_some() {
            self.hide_floating_top_chrome_immediately();
        }
        self.update_layout();
        if let Some((gw, gh)) = self.window.reposition_glance_if_visible() {
            if let Some(ctrl) = &self.glance_ctrl {
                set_controller_bounds(ctrl, gw, gh);
            }
        }
        let is_max = self.window.is_maximized();
        if force_push_state || is_max != self.last_maximized {
            self.last_maximized = is_max;
            self.mark_ui_dirty(true, true);
            self.flush_ui_updates();
        }
    }

    pub fn drain_background_results(&mut self) {
        while let Ok(results) = self.filter_rx.try_recv() {
            self.handle_event(AppEvent::FilterListsDownloaded(results));
        }
        while let Ok((generation, compiled)) = self.engine_rx.try_recv() {
            self.handle_event(AppEvent::AdblockEngineCompiled {
                generation,
                compiled,
            });
        }
        while let Ok(res) = self.update_check_rx.try_recv() {
            match res {
                Ok(info) => {
                    let msg = if info.update_available {
                        format!(
                            "Có bản mới v{} (hiện tại v{})",
                            info.latest_version,
                            env!("CARGO_PKG_VERSION")
                        )
                    } else {
                        format!(
                            "Bạn đang dùng phiên bản mới nhất v{}",
                            env!("CARGO_PKG_VERSION")
                        )
                    };
                    self.update_status = UpdateStatusInfo {
                        state: if info.update_available {
                            "available".to_string()
                        } else {
                            "up_to_date".to_string()
                        },
                        latest_version: Some(info.latest_version.clone()),
                        release_notes: if info.release_notes.trim().is_empty() {
                            None
                        } else {
                            Some(info.release_notes.clone())
                        },
                        download_url: info.download_url.clone(),
                        message: msg,
                        update_available: info.update_available,
                    };
                    self.last_release_info = Some(info);
                }
                Err(err) => {
                    self.update_status.state = "error".to_string();
                    self.update_status.message = err;
                }
            }
            self.refresh_open_internal_pages("settings");
        }
        while let Ok(res) = self.update_dl_rx.try_recv() {
            match res {
                Ok(path) => {
                    self.update_status.state = "ready".to_string();
                    self.update_status.message = format!(
                        "Đã tải và xác minh SHA-256: {}",
                        path.display()
                    );
                    open_shell_path(&path.to_string_lossy());
                    self.send_toast("Đã xác minh SHA-256 và mở bộ cài cập nhật", "success");
                }
                Err(err) => {
                    self.update_status.state = "error".to_string();
                    self.update_status.message = err.clone();
                    self.send_toast(&format!("Cập nhật thất bại: {}", err), "error");
                }
            }
            self.refresh_open_internal_pages("settings");
        }
    }

    pub fn handle_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::WindowMinimized(minimized) => {
                let has_active_media = self.miniplayer_tab_id.is_some()
                    || self.tabs.iter().any(|t| t.is_playing_audio);
                set_process_eco_qos(minimized && !has_active_media);
                if minimized && self.glance_open {
                    self.close_glance();
                }
                let visible_ids: Vec<u64> = if let Some((l, r)) = self.active_split_pair() {
                    vec![l, r]
                } else {
                    vec![self.active_tab_id]
                };
                for id in visible_ids {
                    if self.miniplayer_tab_id == Some(id) {
                        if minimized && !self.miniplayer_reparented {
                            if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                                if let Some(ctrl) = &t.controller {
                                    set_controller_parent(ctrl, self.window.hwnd_miniplayer_bg);
                                    let (cw, ch) = self.window.miniplayer_content_size();
                                    set_controller_bounds(ctrl, cw, ch);
                                    set_controller_visible(ctrl, true);
                                }
                                if let Some(wv) = &t.webview {
                                    set_memory_target_low(wv, false);
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                        if minimized {
                            if let Some(ctrl) = &t.controller {
                                set_controller_visible(ctrl, false);
                            }
                            if !t.is_playing_audio {
                                if let Some(wv) = &t.webview {
                                    set_memory_target_low(wv, true);
                                }
                            }
                        } else {
                            if let Some(ctrl) = &t.controller {
                                set_controller_visible(ctrl, true);
                            }
                            if let Some(wv) = &t.webview {
                                set_memory_target_low(wv, false);
                            }
                        }
                    }
                }
                if !minimized {
                    self.update_layout();
                }
            }
            AppEvent::WindowMoved => {
                if self.sidebar_hover_open || self.sidebar_anim.is_some() {
                    self.hide_floating_sidebar_immediately();
                }
                if self.top_chrome_hover_open || self.top_chrome_anim.is_some() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.close_popup();
                if let Some((gw, gh)) = self.window.reposition_glance_if_visible() {
                    if let Some(ctrl) = &self.glance_ctrl {
                        set_controller_bounds(ctrl, gw, gh);
                    }
                }
            }
            AppEvent::SidebarHoverEnter => {
                self.open_floating_sidebar();
            }
            AppEvent::TopChromeHoverEnter => {
                self.open_floating_top_chrome(false);
            }
            AppEvent::WindowClosing => {
                if self.miniplayer_tab_id.is_some() {
                    self.exit_miniplayer(true, false);
                }
                self.window.stop_media_poll_timer();
                self.window.destroy_miniplayer();
                self.save_session();
                let total = self.adblock.read().unwrap().total_blocked_count();
                self.storage.set_total_blocked(total);
            }
            AppEvent::TimerTick(id) => {
                if id == TIMER_SIDEBAR_ANIM {
                    self.step_sidebar_animation();
                } else if id == TIMER_TOP_CHROME_ANIM {
                    self.step_top_chrome_animation();
                } else if id == TIMER_TAB_SLEEP {
                    self.sleep_idle_tabs();
                } else if id == TIMER_SESSION_SAVE {
                    if self.session_dirty {
                        self.save_session();
                    }
                } else if id == TIMER_SIDEBAR_HOVER {
                    self.poll_floating_sidebar_hover();
                } else if id == TIMER_TOP_CHROME_HOVER {
                    self.poll_floating_top_chrome_hover();
                } else if id == TIMER_MEDIA_POLL {
                    self.poll_media_states();
                }
                if self.adblock_push_dirty {
                    self.adblock_push_dirty = false;
                    self.last_adblock_chrome_push = Instant::now();
                    self.mark_ui_dirty(true, false);
                }
            }
            AppEvent::PopupLostFocus => {
                self.popup_kind = None;
                self.popup_is_extension = false;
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
            AppEvent::Shortcut { vk, ctrl, shift, alt } => {
                self.handle_shortcut(vk, ctrl, shift, alt);
            }
            AppEvent::WebMessage { source_tag, json } => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&json) {
                    self.handle_ui_command(source_tag, cmd);
                }
            }
            AppEvent::AdBlocked => {
                self.adblock_event_pending.store(false, Ordering::Release);
                if self.last_adblock_counter_save.elapsed().as_secs() >= 5 {
                    let total = self.adblock.read().unwrap().total_blocked_count();
                    self.storage.set_total_blocked(total);
                    self.last_adblock_counter_save = Instant::now();
                }
                if self.last_adblock_chrome_push.elapsed().as_millis() >= 150 {
                    self.last_adblock_chrome_push = Instant::now();
                    self.adblock_push_dirty = false;
                    self.mark_ui_dirty(true, false);
                } else {
                    self.adblock_push_dirty = true;
                }
            }
            AppEvent::TabNavStarting { tab_id, url } => {
                let display = to_display_url(&url);
                if !display.starts_with("ferox://") {
                    self.adblock.write().unwrap().reset_tab_count(tab_id);
                }
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.is_loading = true;
                    tab.url = display.clone();
                    tab.media_snapshot = None;
                }
                if self.miniplayer_tab_id == Some(tab_id)
                    && (display.starts_with("ferox://") || !self.miniplayer_reparented)
                {
                    self.exit_miniplayer(false, false);
                }
                self.session_dirty = true;
                self.sync_media_poll_timer();
                self.mark_ui_dirty(true, true);
            }
            AppEvent::TabNavCompleted {
                tab_id,
                url,
                title,
                can_back,
                can_fwd,
            } => {
                let display = to_display_url(&url);
                let mut is_priv = false;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.is_loading = false;
                    tab.url = display.clone();
                    if !title.is_empty() {
                        tab.title = title.clone();
                    }
                    tab.can_go_back = can_back;
                    tab.can_go_forward = can_fwd;
                    is_priv = tab.is_private;
                }
                if !is_priv {
                    let _ = self.storage.record_history(&display, &title);
                }
                self.session_dirty = true;
                self.adblock_push_dirty = false;
                self.last_adblock_chrome_push = Instant::now();
                self.mark_ui_dirty(true, true);
                if let Some(page) = internal_page_name(&display) {
                    self.push_internal_page_data(tab_id, &page);
                } else if self.miniplayer_tab_id == Some(tab_id) && self.miniplayer_reparented {
                    let is_pinned = self.window.is_miniplayer_topmost();
                    let lang_en = self.settings.language == "en";
                    let script = build_enter_miniplayer_script(self.miniplayer_nonce, is_pinned, lang_en);
                    if let Some(wv) = self.tabs.iter().find(|t| t.id == tab_id).and_then(|t| t.webview.as_ref()) {
                        execute_media_script(wv, &script, tab_id, self.tx.clone(), self.window.hwnd_main);
                    }
                } else {
                    self.query_tab_media(tab_id);
                }
            }
            AppEvent::TabSourceChanged { tab_id, url } => {
                let display = to_display_url(&url);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.url = display;
                }
                self.session_dirty = true;
                self.mark_ui_dirty(true, true);
            }
            AppEvent::TabTitleChanged { tab_id, title } => {
                let mut url_for_hist = String::new();
                let mut is_priv = false;
                let mut changed = false;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if !title.is_empty() && tab.title != title {
                        tab.title = title.clone();
                        changed = true;
                    }
                    url_for_hist = tab.url.clone();
                    is_priv = tab.is_private;
                }
                if changed {
                    if !is_priv && !url_for_hist.is_empty() {
                        let _ = self.storage.update_history_title(&url_for_hist, &title);
                    }
                    self.session_dirty = true;
                    self.mark_ui_dirty(true, true);
                }
            }
            AppEvent::TabHistoryChanged {
                tab_id,
                can_back,
                can_fwd,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.can_go_back = can_back;
                    tab.can_go_forward = can_fwd;
                }
                self.mark_ui_dirty(true, false);
            }
            AppEvent::TabFaviconChanged {
                tab_id,
                favicon_url,
            } => {
                let mut cache_host = String::new();
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.favicon_url = favicon_url.clone();
                    if !tab.is_private
                        && (favicon_url.starts_with("https://")
                            || favicon_url.starts_with("http://")
                            || favicon_url.starts_with("data:"))
                    {
                        let h = extract_host(&tab.url);
                        if !h.is_empty() && !tab.url.starts_with("ferox://") {
                            cache_host = h;
                        }
                    }
                }
                if !cache_host.is_empty() {
                    let _ = self.storage.save_favicon(&cache_host, &favicon_url);
                    self.favicon_cache.insert(cache_host, favicon_url);
                }
                self.mark_ui_dirty(false, true);
            }
            AppEvent::TabAudioChanged {
                tab_id,
                is_muted,
                is_playing,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if let Some(m) = is_muted {
                        tab.is_muted = m;
                    }
                    if let Some(p) = is_playing {
                        tab.is_playing_audio = p;
                        if let Some(snap) = tab.media_snapshot.as_mut() {
                            snap.is_playing = p;
                        }
                    }
                }
                self.query_tab_media(tab_id);
                self.sync_media_poll_timer();
                self.mark_ui_dirty(true, true);
            }
            AppEvent::OpenUrlInNewTab { url, from_tab_id } => {
                let priv_mode = self
                    .tabs
                    .iter()
                    .find(|t| t.id == from_tab_id)
                    .map(|t| t.is_private)
                    .unwrap_or(false);
                self.create_tab(&url, priv_mode, true, false);
            }
            AppEvent::HtmlFullscreenChanged(fs) => {
                if self.sidebar_hover_open || self.sidebar_anim.is_some() {
                    self.hide_floating_sidebar_immediately();
                }
                if self.top_chrome_hover_open || self.top_chrome_anim.is_some() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.window.set_fullscreen(fs);
                self.update_layout();
            }
            AppEvent::DownloadStarted {
                id,
                url,
                save_path,
                total_bytes,
                operation,
            } => {
                let filename = PathBuf::from(&save_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "download".to_string());
                let item = DownloadItem {
                    id,
                    filename,
                    url,
                    save_path,
                    total_bytes,
                    received_bytes: 0,
                    state: "in_progress".to_string(),
                    can_resume: false,
                    started_at: Utc::now().timestamp(),
                };
                let _ = self.storage.upsert_download(&item);
                self.downloads.insert(0, item);
                self.download_ops.insert(id, operation);
                self.last_download_persist = Instant::now();
                self.last_download_ui_push = Instant::now();
                self.mark_ui_dirty(true, false);
                self.send_toast("Đang tải xuống tệp mới...", "info");
            }
            AppEvent::DownloadProgress {
                id,
                received_bytes,
                total_bytes,
                state,
                can_resume,
            } => {
                let mut state_changed = false;
                if let Some(item) = self.downloads.iter_mut().find(|d| d.id == id) {
                    state_changed = item.state != state;
                    item.received_bytes = received_bytes;
                    if total_bytes > 0 {
                        item.total_bytes = total_bytes;
                    }
                    item.state = state;
                    item.can_resume = can_resume;
                    if state_changed || self.last_download_persist.elapsed().as_millis() >= 500 {
                        let _ = self.storage.upsert_download(item);
                        self.last_download_persist = Instant::now();
                    }
                }
                if state_changed || self.last_download_ui_push.elapsed().as_millis() >= 200 {
                    self.last_download_ui_push = Instant::now();
                    self.mark_ui_dirty(true, false);
                    self.refresh_open_internal_pages("downloads");
                }
            }
            AppEvent::FilterListsDownloaded(results) => {
                let mut updated_count = 0usize;
                {
                    let mut ab = self.adblock.write().unwrap();
                    ab.is_updating = false;
                    for (id, count, ts) in results {
                        if let Some(pref) = ab.apply_downloaded_list(&id, count, ts) {
                            let _ = self.storage.save_filter_list_pref(&pref);
                            updated_count += 1;
                        }
                    }
                }
                if updated_count > 0 {
                    self.spawn_adblock_rebuild();
                    self.send_toast(
                        &format!("Đã cập nhật {} bộ lọc AdBlock", updated_count),
                        "success",
                    );
                }
                self.refresh_open_internal_pages("adblock");
            }
            AppEvent::AdblockEngineCompiled {
                generation,
                compiled,
            } => {
                if generation == self.adblock_rebuild_gen {
                    self.adblock.write().unwrap().install_compiled_engine(compiled);
                    self.mark_ui_dirty(true, false);
                    self.refresh_popup_if_open();
                    self.refresh_open_internal_pages("adblock");
                }
            }
            AppEvent::ExtensionAdded(res) => match res {
                Ok((id, name, path)) => {
                    let meta = ExtensionMeta {
                        id: id.clone(),
                        install_path: path,
                        pinned: true,
                    };
                    let _ = self.storage.upsert_extension_meta(&meta);
                    self.extensions_meta.insert(id, meta);
                    self.send_toast(&format!("Đã cài đặt extension: {}", name), "success");
                    if let Some(p7) = &self.profile7 {
                        refresh_extensions(p7, self.tx.clone(), self.window.hwnd_main);
                    }
                }
                Err(err) => {
                    self.send_toast(&err, "error");
                }
            },
            AppEvent::ExtensionsRefreshed(items) => {
                self.extensions_runtime = items;
                self.refresh_extensions_cache();
                self.mark_ui_dirty(true, false);
                self.refresh_open_internal_pages("extensions");
            }
            AppEvent::ExtensionRemoved(id) => {
                let _ = self.storage.delete_extension_meta(&id);
                self.extensions_meta.remove(&id);
                if let Some(p7) = &self.profile7 {
                    refresh_extensions(p7, self.tx.clone(), self.window.hwnd_main);
                }
                self.send_toast("Đã gỡ extension", "info");
            }
            AppEvent::RequestRefreshExtensions => {
                if let Some(p7) = &self.profile7 {
                    refresh_extensions(p7, self.tx.clone(), self.window.hwnd_main);
                }
            }
            AppEvent::FindResult { query, found } => {
                self.send_chrome_event(&HostEvent::FindResult { query, found });
            }
            AppEvent::ExternalOpenUrls(urls) => {
                if urls.is_empty() {
                    let home = self.settings.home_url.clone();
                    self.create_tab(&home, false, true, false);
                } else {
                    for url in urls {
                        self.create_tab(&url, false, true, false);
                    }
                }
            }
            AppEvent::TabGotFocus(tab_id) => {
                if let Some((l, r)) = self.active_split_pair() {
                    if (tab_id == l || tab_id == r) && self.active_tab_id != tab_id {
                        self.active_tab_id = tab_id;
                        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            t.last_active = Instant::now();
                        }
                        let (_, _, _, content_w, content_h) = self.window.layout_panes(
                            self.docked_chrome_height_css(),
                            self.sidebar_width_css(),
                            !self.sidebar_hover_open,
                            self.settings.auto_hide_top_bar,
                            self.panel_width_css(),
                        );
                        self.layout_content_panes(content_w, content_h);
                        self.mark_ui_dirty(true, true);
                    }
                }
            }
            AppEvent::SplitRatioChanged(ratio) => {
                self.split_ratio = ratio.clamp(0.2, 0.8);
                if self.active_split_pair().is_some() {
                    self.update_layout();
                }
            }
            AppEvent::SiteCookiesCleared { host, count } => {
                self.send_toast(
                    &format!("Đã xóa {} cookie của {}", count, host),
                    "success",
                );
            }
            AppEvent::BrowsingDataCleared(ok) => {
                if ok {
                    self.send_toast("Đã xóa dữ liệu duyệt web đã chọn", "success");
                } else {
                    self.send_toast("Không thể xóa một số dữ liệu WebView2", "error");
                }
            }
            AppEvent::TabScriptRegistered { tab_id, script_id } => {
                let enable = self.should_enable_youtube_adblock();
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    if enable {
                        t.yt_adblock_script_id = Some(script_id);
                    } else if let Some(wv) = &t.webview {
                        remove_document_created_script(wv, &script_id);
                    }
                }
            }
            AppEvent::TabMediaSnapshot { tab_id, snapshot } => {
                let mut chrome_changed = false;
                let mut sidebar_changed = false;
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    let prev_playing = t
                        .media_snapshot
                        .as_ref()
                        .map(|s| s.is_playing)
                        .unwrap_or(t.is_playing_audio);
                    let next_playing = snapshot
                        .as_ref()
                        .map(|s| s.is_playing)
                        .unwrap_or(false);
                    if prev_playing != next_playing || t.media_snapshot.is_some() != snapshot.is_some() {
                        chrome_changed = true;
                        sidebar_changed = true;
                    } else if t.media_snapshot != snapshot {
                        sidebar_changed = true;
                    }
                    if let Some(ref snap) = snapshot {
                        t.is_playing_audio = snap.is_playing;
                        t.is_muted = snap.is_muted;
                    }
                    t.media_snapshot = snapshot;
                }
                self.sync_media_poll_timer();
                if chrome_changed || sidebar_changed {
                    self.mark_ui_dirty(chrome_changed, sidebar_changed);
                }
                if self.popup_kind.as_deref() == Some("media") {
                    self.push_popup_state_update();
                }
            }
            AppEvent::MiniplayerCommand(act) => match act {
                MiniplayerAction::ReturnToTab => {
                    self.exit_miniplayer(false, true);
                }
                MiniplayerAction::Close => {
                    self.exit_miniplayer(true, false);
                }
            },
            AppEvent::MiniplayerBridge { tab_id, nonce, act } => {
                if self.miniplayer_tab_id != Some(tab_id)
                    || nonce == 0
                    || nonce != self.miniplayer_nonce
                {
                    return;
                }
                match act.as_str() {
                    "drag" => self.window.start_miniplayer_drag(),
                    "dblclick" => self.window.toggle_miniplayer_size(),
                    "toggle_pin" => {
                        let pinned = self.window.toggle_miniplayer_topmost();
                        if let Some(wv) = self.tabs.iter().find(|t| t.id == tab_id).and_then(|t| t.webview.as_ref()) {
                            execute_script(wv, &build_set_pinned_script(pinned));
                        }
                    }
                    "fallback_reparent" => {
                        if let Some(ctrl) = self.miniplayer_popup_ctrl.take() {
                            unsafe {
                                let _ = ctrl.Close();
                            }
                        }
                        self.miniplayer_popup_wv = None;
                        self.miniplayer_reparented = true;
                        let (cw, ch) = self.window.miniplayer_content_size();
                        if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
                            if let Some(ctrl) = &tab.controller {
                                set_controller_parent(ctrl, self.window.hwnd_miniplayer_content);
                                set_controller_bounds(ctrl, cw, ch);
                                set_controller_visible(ctrl, true);
                            }
                        }
                        self.update_layout();
                    }
                    "return" => self.exit_miniplayer(false, true),
                    "close" => self.exit_miniplayer(true, false),
                    _ => {}
                }
            }
            AppEvent::MiniplayerPopupCreated {
                tab_id,
                nonce,
                controller,
                webview,
            } => {
                if self.miniplayer_tab_id != Some(tab_id)
                    || nonce == 0
                    || nonce != self.miniplayer_nonce
                    || self.miniplayer_reparented
                {
                    unsafe {
                        let _ = controller.Close();
                    }
                    return;
                }
                if let Some(prev) = self.miniplayer_popup_ctrl.take() {
                    unsafe {
                        let _ = prev.Close();
                    }
                }
                let (cw, ch) = self.window.miniplayer_content_size();
                set_controller_bounds(&controller, cw, ch);
                set_controller_visible(&controller, true);
                self.miniplayer_popup_ctrl = Some(controller);
                self.miniplayer_popup_wv = Some(webview);
            }
            AppEvent::OpenGlance { url } => {
                self.open_glance(&url);
            }
            AppEvent::GlanceCommand(act) => match act {
                GlanceAction::PromoteToTab => self.promote_glance_to_tab(),
                GlanceAction::CopyCleanUrl => {
                    let u = self.glance_url.clone();
                    self.copy_clean_url_str(&u);
                }
                GlanceAction::Close => self.close_glance(),
            },
            AppEvent::GlanceNavUpdated { url, title } => {
                if !url.is_empty() {
                    self.glance_url = url;
                }
                if !title.is_empty() {
                    self.glance_title = title;
                }
                if self.glance_open {
                    self.window.update_glance_header(
                        &self.glance_title,
                        &self.glance_url,
                        self.settings.theme == "light",
                        self.settings.language == "en",
                    );
                }
            }
            AppEvent::PanelCommand(act) => match act {
                PanelAction::SelectMenu => {
                    let (ax, ay) = self.window.panel_anchor_css();
                    self.open_ui_popup("webpanels", ax, ay, 300.0, 340.0);
                }
                PanelAction::PinCurrent => {
                    if let Some((tab_url, tab_title)) = self
                        .tabs
                        .iter()
                        .find(|t| t.id == self.active_tab_id)
                        .map(|t| (t.url.clone(), t.title.clone()))
                    {
                        if tab_url.starts_with("http://") || tab_url.starts_with("https://") {
                            let title = if tab_title.trim().is_empty() {
                                extract_host(&tab_url)
                            } else {
                                tab_title
                            };
                            self.add_web_panel(&title, &tab_url);
                        } else {
                            self.send_toast("Chỉ có thể ghim trang web http/https vào Bảng web", "info");
                        }
                    }
                }
                PanelAction::OpenInTab => {
                    let u = self.side_panel_url.clone();
                    if u.starts_with("http://") || u.starts_with("https://") {
                        self.create_tab(&u, false, true, false);
                    }
                }
                PanelAction::Close => self.close_side_panel(),
            },
            AppEvent::SidePanelNavUpdated { url, title } => {
                if !url.is_empty() && url != "about:blank" {
                    self.side_panel_url = url;
                }
                if !title.is_empty() {
                    self.side_panel_title = title;
                }
                if self.side_panel_open {
                    self.window.update_panel_chrome(
                        &self.side_panel_title,
                        &self.side_panel_url,
                        self.settings.theme == "light",
                        self.settings.language == "en",
                    );
                }
            }
            AppEvent::ScreenshotCaptured {
                base64_png,
                error,
            } => {
                if let Some(err) = error {
                    self.send_toast(&err, "error");
                } else if let Some(b64) = base64_png {
                    match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                        Ok(bytes) => {
                            let dir = self.screenshots_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            let name = format!(
                                "ferox-screenshot-{}.png",
                                Utc::now().format("%Y%m%d-%H%M%S-%3f")
                            );
                            let dest = dir.join(name);
                            match std::fs::write(&dest, bytes) {
                                Ok(()) => {
                                    self.send_toast(
                                        &format!("Đã lưu ảnh chụp: {}", dest.display()),
                                        "success",
                                    );
                                }
                                Err(e) => {
                                    self.send_toast(
                                        &format!("Lưu ảnh chụp thất bại: {}", e),
                                        "error",
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            self.send_toast(&format!("Giải mã PNG thất bại: {}", e), "error");
                        }
                    }
                }
            }
        }
    }

    fn handle_shortcut(&mut self, vk: u32, ctrl: bool, shift: bool, alt: bool) {
        match (ctrl, shift, alt, vk) {
            (true, false, false, 0x54) => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, false, true, false);
            }
            (true, false, false, 0x57) => {
                self.close_tab(self.active_tab_id);
            }
            (true, true, false, 0x54) => {
                self.reopen_closed_tab();
            }
            (true, true, false, 0x4E) => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, true, true, false);
            }
            (true, false, false, 0x4C) => {
                if self.settings.auto_hide_top_bar {
                    self.open_floating_top_chrome(true);
                    unsafe {
                        let _ = self.chrome_ctrl.MoveFocus(
                            webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                        );
                    }
                }
                self.send_chrome_event(&HostEvent::FocusOmnibox);
            }
            (true, false, false, 0x46) => {
                self.find_bar_open = true;
                self.update_layout();
                if self.settings.auto_hide_top_bar {
                    self.open_floating_top_chrome(true);
                    unsafe {
                        let _ = self.chrome_ctrl.MoveFocus(
                            webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                        );
                    }
                }
                self.mark_ui_dirty(true, false);
                self.send_chrome_event(&HostEvent::OpenFindBar);
            }
            (true, false, false, 0x48) => {
                self.create_tab("ferox://history", false, true, false);
            }
            (true, false, false, 0x4A) => {
                self.create_tab("ferox://downloads", false, true, false);
            }
            (true, false, false, 0x44) => {
                self.toggle_current_bookmark();
            }
            (true, true, false, 0x4F) => {
                self.create_tab("ferox://bookmarks", false, true, false);
            }
            (true, true, false, 0x42) => {
                self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
                let _ = self.storage.save_settings(&self.settings);
                self.update_layout();
                self.mark_ui_dirty(true, false);
            }
            (true, false, false, 0x4B) | (true, true, false, 0x50) => {
                self.open_command_palette();
            }
            (true, true, false, 0x53) => {
                self.toggle_split_view();
            }
            (true, false, true, 0x53) => {
                self.toggle_sidebar();
            }
            (true, false, true, 0x54) => {
                self.toggle_auto_hide_top_bar();
            }
            (true, false, true, 0x52) => {
                self.toggle_reader_mode();
            }
            (true, true, false, 0x58) => {
                self.capture_screenshot(false);
            }
            (true, false, true, 0x50) => {
                self.toggle_side_panel();
            }
            (true, true, false, 0x4D) => {
                self.open_media_controls_popup();
            }
            (true, true, false, 0x43) => {
                self.copy_clean_url(None);
            }
            (false, false, true, 0x50) => {
                self.toggle_miniplayer(None);
            }
            (true, false, true, 0x25) => {
                self.cycle_workspace(-1);
            }
            (true, false, true, 0x27) => {
                self.cycle_workspace(1);
            }
            (true, false, false, 0x31..=0x39) => {
                let idx = (vk - 0x31) as usize;
                self.switch_tab_by_index(idx);
            }
            (true, false, false, 0x09) => self.cycle_tab(1),
            (true, true, false, 0x09) => self.cycle_tab(-1),
            (true, _, false, 0xBB | 0x6B) => self.adjust_zoom(0.1),
            (true, _, false, 0xBD | 0x6D) => self.adjust_zoom(-0.1),
            (true, false, false, 0x30 | 0x60) => self.set_zoom(1.0),
            (true, false, false, 0x50) => self.print_active_tab(),
            (true, false, false, 0x52) | (false, false, false, 0x74) => self.reload_active_tab(),
            (true, true, false, 0x49) | (false, false, false, 0x7B) => self.open_devtools(),
            (false, false, false, 0x7A) => {
                self.window.toggle_fullscreen();
                self.update_layout();
            }
            (false, false, true, 0x25) => self.go_back(),
            (false, false, true, 0x27) => self.go_forward(),
            (false, false, false, 0x1B) => {
                if self.glance_open {
                    self.close_glance();
                } else if self.popup_kind.is_some() || self.popup_is_extension {
                    self.close_popup();
                } else if self.find_bar_open {
                    self.close_find_bar();
                } else if self.window.is_fullscreen() {
                    self.window.set_fullscreen(false);
                    self.update_layout();
                }
            }
            _ => {}
        }
    }

    fn handle_ui_command(&mut self, source_tag: &'static str, cmd: UiCommand) {
        match cmd {
            UiCommand::ChromeReady => {
                self.chrome_state_dirty = true;
                self.flush_ui_updates();
            }
            UiCommand::SidebarReady => {
                self.last_sidebar_sig = 0;
                self.sidebar_state_dirty = true;
                self.flush_ui_updates();
            }
            UiCommand::ToggleSidebar => {
                self.toggle_sidebar();
            }
            UiCommand::ToggleAutoHideTopBar => {
                self.toggle_auto_hide_top_bar();
            }
            UiCommand::ChromeFocusChanged { focused } => {
                self.chrome_input_focused = focused;
            }
            UiCommand::PopupReady => {
                if let Some(kind) = self.popup_kind.clone() {
                    let suggestions = if kind == "omnibox" {
                        self.omnibox_suggestions.clone()
                    } else {
                        Vec::new()
                    };
                    self.send_popup_mode(&kind, suggestions);
                }
            }
            UiCommand::PageReady { page } => {
                self.push_internal_page_data(self.active_tab_id, &page);
                // Also update any tab showing that page
                let matching_ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| internal_page_name(&t.url).as_deref() == Some(page.as_str()))
                    .map(|t| t.id)
                    .collect();
                for id in matching_ids {
                    self.push_internal_page_data(id, &page);
                }
            }
            UiCommand::NewTab { url, private } => {
                self.close_popup();
                let target = url.unwrap_or_else(|| self.settings.home_url.clone());
                self.create_tab(&target, private, true, false);
            }
            UiCommand::SwitchTab { tab_id } => {
                self.close_popup();
                self.switch_tab(tab_id);
            }
            UiCommand::CloseTab { tab_id } => {
                self.close_tab(tab_id);
            }
            UiCommand::ReopenClosedTab => {
                self.reopen_closed_tab();
            }
            UiCommand::DuplicateTab { tab_id } => {
                if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                    let u = t.url.clone();
                    let p = t.is_private;
                    self.create_tab(&u, p, true, false);
                }
            }
            UiCommand::PinTab { tab_id } => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    t.is_pinned = !t.is_pinned;
                }
                self.tabs.sort_by_key(|t| !t.is_pinned);
                self.session_dirty = true;
                self.mark_ui_dirty(true, true);
            }
            UiCommand::ToggleMuteTab { tab_id } => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    let next = !t.is_muted;
                    t.is_muted = next;
                    if let Some(wv) = &t.webview {
                        unsafe {
                            if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                                let _ = w8.SetIsMuted(next);
                            }
                        }
                    }
                }
                self.mark_ui_dirty(false, true);
            }
            UiCommand::SleepTab { tab_id } => {
                self.sleep_tab_by_id(tab_id);
            }
            UiCommand::ReorderTab { tab_id, to_index } => {
                if let Some(from) = self.tabs.iter().position(|t| t.id == tab_id) {
                    let item = self.tabs.remove(from);
                    let idx = to_index.min(self.tabs.len());
                    self.tabs.insert(idx, item);
                    self.session_dirty = true;
                    self.mark_ui_dirty(false, true);
                }
            }
            UiCommand::Navigate { input } => {
                self.close_popup();
                let resolved = self.resolve_omnibox_input(&input);
                self.navigate_active_tab(&resolved);
            }
            UiCommand::Back => self.go_back(),
            UiCommand::Forward => self.go_forward(),
            UiCommand::Reload => self.reload_active_tab(),
            UiCommand::Stop => self.stop_active_tab(),
            UiCommand::Home => {
                let home = self.settings.home_url.clone();
                self.navigate_active_tab(&home);
            }
            UiCommand::ToggleBookmark => {
                self.toggle_current_bookmark();
            }
            UiCommand::AddBookmark { title, url } => {
                let _ = self.storage.add_bookmark(&title, &url);
                self.refresh_bookmarks_cache();
                self.mark_ui_dirty(true, false);
                self.refresh_open_internal_pages("bookmarks");
            }
            UiCommand::DeleteBookmark { id } => {
                let _ = self.storage.delete_bookmark(id);
                self.refresh_bookmarks_cache();
                self.mark_ui_dirty(true, false);
                self.refresh_open_internal_pages("bookmarks");
            }
            UiCommand::ToggleBookmarksBar => {
                self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
                let _ = self.storage.save_settings(&self.settings);
                self.update_layout();
                self.mark_ui_dirty(true, false);
            }
            UiCommand::ToggleAdblockGlobal => {
                let next = !self.adblock.read().unwrap().is_enabled();
                self.adblock.write().unwrap().set_enabled(next);
                self.adblock_enabled_flag.store(next, Ordering::Relaxed);
                self.settings.adblock_enabled = next;
                let _ = self.storage.save_settings(&self.settings);
                self.sync_youtube_adblock_scripts();
                self.mark_ui_dirty(true, false);
                self.refresh_popup_if_open();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::ToggleAdblockSite { host } => {
                let currently = self.adblock.read().unwrap().is_host_whitelisted(&host);
                let next = !currently;
                self.adblock.write().unwrap().set_whitelisted(&host, next);
                let _ = self.storage.set_whitelisted(&host, next);
                self.sync_youtube_adblock_scripts();
                self.mark_ui_dirty(true, false);
                self.refresh_popup_if_open();
                self.refresh_open_internal_pages("adblock");
                self.reload_active_tab();
            }
            UiCommand::AddCustomFilter { rule } => {
                let _ = self.storage.add_custom_rule(&rule);
                let rules = self.storage.list_custom_rules();
                self.adblock.write().unwrap().set_custom_rules_no_rebuild(rules);
                self.spawn_adblock_rebuild();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::RemoveCustomFilter { id } => {
                let _ = self.storage.remove_custom_rule(id);
                let rules = self.storage.list_custom_rules();
                self.adblock.write().unwrap().set_custom_rules_no_rebuild(rules);
                self.spawn_adblock_rebuild();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::ToggleFilterList { id, enabled } => {
                let pref = self
                    .adblock
                    .write()
                    .unwrap()
                    .set_list_enabled_no_rebuild(&id, enabled);
                if let Some(p) = pref {
                    let _ = self.storage.save_filter_list_pref(&p);
                }
                self.spawn_adblock_rebuild();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::UpdateFilterLists => {
                self.start_filter_list_update();
            }
            UiCommand::ClearBlockedLog => {
                self.adblock.write().unwrap().clear_log();
                self.refresh_open_internal_pages("adblock");
            }
            UiCommand::OpenPopup {
                kind,
                anchor_x,
                anchor_y,
                width,
                height,
            } => {
                let top_inset = self.window.top_inset_css();
                let adj_y = if source_tag == "sidebar" {
                    let sb_top = if self.sidebar_hover_open {
                        self.floating_top_css()
                    } else {
                        top_inset + self.top_offset_for_content_css()
                    };
                    anchor_y + sb_top
                } else {
                    anchor_y + top_inset
                };
                self.open_ui_popup(&kind, anchor_x, adj_y, width, height);
            }
            UiCommand::ClosePopup => {
                self.close_popup();
            }
            UiCommand::ResizePopup { width, height } => {
                if self.popup_kind.is_some() && !self.popup_is_extension {
                    let (w, h) = self.window.resize_popup(width, height);
                    if let Some(ctrl) = &self.popup_ctrl {
                        set_controller_bounds(ctrl, w, h);
                    }
                }
            }
            UiCommand::OmniboxInput { query } => {
                let suggestions = self.build_omnibox_suggestions(&query);
                self.omnibox_suggestions = suggestions.clone();
                self.omnibox_selected = None;
                if let Some(wv) = &self.popup_wv {
                    if let Ok(json) = serde_json::to_string(&HostEvent::OmniboxSuggestions {
                        items: suggestions,
                        selected: None,
                    }) {
                        post_json(wv, &json);
                    }
                }
            }
            UiCommand::OmniboxMove { delta } => {
                if !self.omnibox_suggestions.is_empty() {
                    let len = self.omnibox_suggestions.len() as isize;
                    let next = match self.omnibox_selected {
                        Some(cur) => ((cur as isize + delta as isize).rem_euclid(len)) as usize,
                        None => {
                            if delta >= 0 { 0 } else { (len - 1) as usize }
                        }
                    };
                    self.omnibox_selected = Some(next);
                    if let Some(wv) = &self.popup_wv {
                        if let Ok(json) = serde_json::to_string(&HostEvent::OmniboxSuggestions {
                            items: self.omnibox_suggestions.clone(),
                            selected: self.omnibox_selected,
                        }) {
                            post_json(wv, &json);
                        }
                    }
                }
            }
            UiCommand::OmniboxSubmit { input } => {
                let selected_item = self
                    .omnibox_selected
                    .and_then(|idx| self.omnibox_suggestions.get(idx))
                    .cloned();
                self.close_popup();
                if let Some(item) = selected_item {
                    if let Some(tab_id) = item.tab_id {
                        self.switch_tab(tab_id);
                    } else {
                        let resolved = self.resolve_omnibox_input(&item.url);
                        self.navigate_active_tab(&resolved);
                    }
                } else {
                    let resolved = self.resolve_omnibox_input(&input);
                    self.navigate_active_tab(&resolved);
                }
            }
            UiCommand::OpenExtensionPopup {
                id,
                anchor_x,
                anchor_y,
            } => {
                self.open_extension_popup(&id, anchor_x, anchor_y);
            }
            UiCommand::InstallExtensionFolder => {
                self.close_popup();
                if let Some(folder) = self.window.pick_extension_folder() {
                    if !folder.join("manifest.json").exists() {
                        self.send_toast(
                            "Thư mục đã chọn không chứa manifest.json",
                            "error",
                        );
                    } else if let Some(p7) = &self.profile7 {
                        add_browser_extension(p7, &folder, self.tx.clone(), self.window.hwnd_main);
                    }
                }
            }
            UiCommand::InstallExtensionPackage => {
                self.close_popup();
                if let Some(pkg) = self.window.pick_extension_package() {
                    let ext_root = self.data_dir.join("extensions");
                    match unpack_extension_package(&pkg, &ext_root) {
                        Ok(unpacked_dir) => {
                            if let Some(p7) = &self.profile7 {
                                add_browser_extension(
                                    p7,
                                    &unpacked_dir,
                                    self.tx.clone(),
                                    self.window.hwnd_main,
                                );
                            }
                        }
                        Err(err) => self.send_toast(&err, "error"),
                    }
                }
            }
            UiCommand::ToggleExtension { id, enabled } => {
                if let Some(rt) = self.extensions_runtime.iter().find(|e| e.id == id) {
                    set_extension_enabled(&rt.com, enabled, self.tx.clone(), self.window.hwnd_main);
                }
            }
            UiCommand::RemoveExtension { id } => {
                if let Some(rt) = self.extensions_runtime.iter().find(|e| e.id == id) {
                    remove_extension(&rt.com, id, self.tx.clone(), self.window.hwnd_main);
                }
            }
            UiCommand::TogglePinExtension { id } => {
                if let Some(meta) = self.extensions_meta.get_mut(&id) {
                    meta.pinned = !meta.pinned;
                    let _ = self.storage.upsert_extension_meta(meta);
                } else {
                    let meta = ExtensionMeta {
                        id: id.clone(),
                        install_path: String::new(),
                        pinned: true,
                    };
                    let _ = self.storage.upsert_extension_meta(&meta);
                    self.extensions_meta.insert(id, meta);
                }
                self.refresh_extensions_cache();
                self.mark_ui_dirty(true, false);
                self.refresh_open_internal_pages("extensions");
            }
            UiCommand::OpenExtensionOptions { id } => {
                self.close_popup();
                if let Some(info) = self.extensions_cache.iter().find(|e| e.id == id) {
                    if let Some(opt) = &info.options_path {
                        let url = format!("chrome-extension://{}/{}", id, opt);
                        self.create_tab(&url, false, true, false);
                    }
                }
            }
            UiCommand::FindInPage {
                query,
                forward,
                match_case,
            } => {
                if query.trim().is_empty() {
                    self.send_chrome_event(&HostEvent::FindResult {
                        query,
                        found: true,
                    });
                } else if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                    if let Some(wv) = &tab.webview {
                        if let Ok(q_json) = serde_json::to_string(&query) {
                            let js = format!(
                                "window.find({}, {}, {}, true, false, true, false);",
                                q_json,
                                if match_case { "true" } else { "false" },
                                if forward { "false" } else { "true" }
                            );
                            execute_find_in_page(
                                wv,
                                &js,
                                query,
                                self.tx.clone(),
                                self.window.hwnd_main,
                            );
                        }
                    }
                }
            }
            UiCommand::CloseFindBar => {
                self.close_find_bar();
            }
            UiCommand::ZoomIn => self.adjust_zoom(0.1),
            UiCommand::ZoomOut => self.adjust_zoom(-0.1),
            UiCommand::ZoomReset => self.set_zoom(1.0),
            UiCommand::OpenDevTools => {
                self.close_popup();
                self.open_devtools();
            }
            UiCommand::PrintPage => {
                self.close_popup();
                self.print_active_tab();
            }
            UiCommand::ToggleFullscreen => {
                self.close_popup();
                if self.sidebar_hover_open || self.sidebar_anim.is_some() {
                    self.hide_floating_sidebar_immediately();
                }
                if self.top_chrome_hover_open || self.top_chrome_anim.is_some() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.window.toggle_fullscreen();
                self.update_layout();
            }
            UiCommand::PauseDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    unsafe {
                        let _ = op.Pause();
                    }
                }
            }
            UiCommand::ResumeDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    unsafe {
                        let _ = op.Resume();
                    }
                }
            }
            UiCommand::CancelDownload { id } => {
                if let Some(op) = self.download_ops.get(&id) {
                    unsafe {
                        let _ = op.Cancel();
                    }
                }
            }
            UiCommand::OpenDownloadFile { id } => {
                if let Some(item) = self.downloads.iter().find(|d| d.id == id) {
                    open_shell_path(&item.save_path);
                }
            }
            UiCommand::ShowDownloadInFolder { id } => {
                if let Some(item) = self.downloads.iter().find(|d| d.id == id) {
                    show_in_explorer(&item.save_path);
                }
            }
            UiCommand::ClearDownloads => {
                self.downloads.retain(|d| d.state == "in_progress");
                let _ = self.storage.clear_downloads();
                self.mark_ui_dirty(true, false);
                self.refresh_open_internal_pages("downloads");
            }
            UiCommand::DeleteHistoryItem { id } => {
                let _ = self.storage.delete_history_item(id);
                self.refresh_open_internal_pages("history");
            }
            UiCommand::ClearHistory => {
                let _ = self.storage.clear_history();
                self.refresh_open_internal_pages("history");
                self.send_toast("Đã xóa toàn bộ lịch sử duyệt web", "info");
            }
            UiCommand::SaveSettings { settings } => {
                let prev_adblock = self.settings.adblock_enabled;
                let prev_cosmetic = self.settings.cosmetic_filtering;
                let prev_cookie_banners = self.settings.block_cookie_banners;
                let prev_auto_hide = self.settings.auto_hide_top_bar;
                self.settings = settings.clone();
                let _ = self.storage.save_settings(&self.settings);

                if prev_adblock != self.settings.adblock_enabled
                    || prev_cosmetic != self.settings.cosmetic_filtering
                {
                    self.adblock_enabled_flag
                        .store(self.settings.adblock_enabled, Ordering::Relaxed);
                    let mut ab = self.adblock.write().unwrap();
                    ab.set_enabled(self.settings.adblock_enabled);
                    ab.set_cosmetic_enabled(self.settings.cosmetic_filtering);
                    drop(ab);
                    self.sync_youtube_adblock_scripts();
                }

                if prev_cookie_banners != self.settings.block_cookie_banners {
                    let pref = self
                        .adblock
                        .write()
                        .unwrap()
                        .set_list_enabled_no_rebuild(
                            "easylist_cookie",
                            self.settings.block_cookie_banners,
                        );
                    if let Some(p) = pref {
                        let _ = self.storage.save_filter_list_pref(&p);
                    }
                    self.spawn_adblock_rebuild();
                }

                if prev_auto_hide != self.settings.auto_hide_top_bar {
                    self.window.stop_top_chrome_anim_timer();
                    self.window.stop_top_chrome_hover_timer();
                    self.window.hide_floating_top_chrome();
                    self.top_chrome_anim = None;
                    self.top_chrome_hover_open = false;
                    self.top_chrome_leave_since = None;
                    self.top_chrome_progress = if self.settings.auto_hide_top_bar { 0.0 } else { 1.0 };
                }

                self.update_layout();
                self.mark_ui_dirty(true, true);
                self.refresh_open_internal_pages("settings");
                self.send_toast("Đã lưu cài đặt", "success");
            }
            UiCommand::OpenInternalPage { page } => {
                self.close_popup();
                let target = format!("ferox://{}", page);
                if source_tag == "tab" {
                    self.navigate_active_tab(&target);
                } else {
                    self.create_tab(&target, false, true, false);
                }
            }
            UiCommand::WindowMinimize => {
                self.close_popup();
                self.window.minimize();
            }
            UiCommand::WindowToggleMaximize => {
                self.close_popup();
                self.window.toggle_maximize();
                self.update_layout();
                self.mark_ui_dirty(true, false);
            }
            UiCommand::WindowClose => {
                self.window.close();
            }
            UiCommand::WindowStartDrag => {
                self.close_popup();
                if self.top_chrome_hover_open || self.top_chrome_anim.is_some() {
                    self.hide_floating_top_chrome_immediately();
                }
                self.window.start_drag();
            }
            UiCommand::SwitchWorkspace { id } => {
                self.close_popup();
                self.switch_workspace(&id);
            }
            UiCommand::CreateWorkspace {
                name,
                icon,
                color,
                isolated,
            } => {
                self.create_workspace(&name, &icon, &color, isolated);
                self.refresh_popup_if_open();
            }
            UiCommand::UpdateWorkspace {
                id,
                name,
                icon,
                color,
                isolated,
            } => {
                self.update_workspace(&id, &name, &icon, &color, isolated);
                self.refresh_popup_if_open();
            }
            UiCommand::DeleteWorkspace { id } => {
                self.delete_workspace(&id);
                self.refresh_popup_if_open();
            }
            UiCommand::MoveTabToWorkspace {
                tab_id,
                workspace_id,
            } => {
                self.close_popup();
                self.move_tab_to_workspace(tab_id, &workspace_id);
            }
            UiCommand::CopyCleanUrl { tab_id } => {
                self.close_popup();
                self.copy_clean_url(tab_id);
            }
            UiCommand::OpenGlance { url } => {
                self.close_popup();
                self.open_glance(&url);
            }
            UiCommand::ToggleSplitView => {
                self.close_popup();
                self.toggle_split_view();
            }
            UiCommand::SplitWithTab { tab_id } => {
                self.close_popup();
                self.split_with_tab(tab_id);
            }
            UiCommand::SwapSplitPanes => {
                self.close_popup();
                self.swap_split_panes();
            }
            UiCommand::ResetSplitRatio => {
                self.close_popup();
                self.split_ratio = 0.5;
                if self.active_split_pair().is_some() {
                    self.update_layout();
                }
            }
            UiCommand::CloseSplitView => {
                self.close_popup();
                self.close_split_view();
            }
            UiCommand::OpenCommandPalette => {
                self.open_command_palette();
            }
            UiCommand::PaletteAction { action } => {
                self.close_popup();
                self.handle_palette_action(&action);
            }
            UiCommand::SetSitePermission {
                origin,
                kind,
                state,
            } => {
                let clean_origin = origin.trim().to_ascii_lowercase();
                let clean_kind = kind.trim().to_ascii_lowercase();
                let _ = self
                    .storage
                    .set_site_permission(&clean_origin, &clean_kind, &state);
                {
                    let mut guard = self.site_permissions.write().unwrap();
                    if state == "allow" || state == "deny" {
                        guard.insert((clean_origin, clean_kind), state);
                    } else {
                        guard.remove(&(clean_origin, clean_kind));
                    }
                }
                self.mark_ui_dirty(true, false);
                self.refresh_popup_if_open();
            }
            UiCommand::ClearSiteCookies { host } => {
                if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
                    if let Some(wv) = &t.webview {
                        clear_site_cookies(wv, &host, self.tx.clone(), self.window.hwnd_main);
                    }
                }
            }
            UiCommand::ClearBrowsingData {
                history,
                downloads,
                cookies,
                cache,
                site_data,
            } => {
                if history {
                    let _ = self.storage.clear_history();
                    self.refresh_open_internal_pages("history");
                }
                if downloads {
                    self.downloads.retain(|d| d.state == "in_progress");
                    let _ = self.storage.clear_downloads();
                    self.mark_ui_dirty(true, false);
                    self.refresh_open_internal_pages("downloads");
                }
                if cookies || cache || site_data {
                    if let Some(p7) = &self.profile7 {
                        clear_browsing_data(
                            p7,
                            cookies,
                            cache,
                            site_data,
                            self.tx.clone(),
                            self.window.hwnd_main,
                        );
                    } else {
                        self.send_toast("Đã xóa dữ liệu đã chọn", "success");
                    }
                } else {
                    self.send_toast("Đã xóa dữ liệu đã chọn", "success");
                }
            }
            UiCommand::ImportBrowserData {
                browser_id,
                bookmarks,
                history,
                permission_granted,
            } => {
                self.import_browser_data(&browser_id, bookmarks, history, permission_granted);
            }
            UiCommand::RescanBrowsers => {
                let count = detect_installed_browsers().len();
                for page in ["settings", "bookmarks", "history"] {
                    self.refresh_open_internal_pages(page);
                }
                let msg = if self.settings.language == "en" {
                    format!("Detected {} browser profile(s) on this PC", count)
                } else {
                    format!("Đã quét thấy {} hồ sơ trình duyệt trên máy", count)
                };
                self.send_toast(&msg, "info");
            }
            UiCommand::ImportBookmarksHtml => {
                if let Some(path) = self.window.pick_bookmarks_html_file() {
                    match std::fs::read_to_string(&path) {
                        Ok(raw) => {
                            let items = parse_netscape_bookmarks_html(&raw);
                            let total_found = items.len();
                            let added = self.storage.import_bookmarks_batch(&items).unwrap_or(0);
                            self.refresh_bookmarks_cache();
                            self.mark_ui_dirty(true, false);
                            self.refresh_open_internal_pages("bookmarks");
                            self.send_toast(
                                &format!("Đã nhập {} dấu trang mới từ HTML (tổng {})", added, total_found),
                                "success",
                            );
                        }
                        Err(err) => self.send_toast(&format!("Không đọc được tệp HTML: {}", err), "error"),
                    }
                }
            }
            UiCommand::ExportBookmarksHtml => {
                let html = export_netscape_bookmarks_html(&self.bookmarks_cache);
                let dest = default_export_path();
                match std::fs::write(&dest, html) {
                    Ok(()) => {
                        show_in_explorer(&dest.to_string_lossy());
                        self.send_toast(
                            &format!("Đã xuất {} dấu trang ra {}", self.bookmarks_cache.len(), dest.display()),
                            "success",
                        );
                    }
                    Err(err) => self.send_toast(&format!("Xuất dấu trang thất bại: {}", err), "error"),
                }
            }
            UiCommand::RegisterDefaultBrowser => {
                match register_default_browser() {
                    Ok(()) => {
                        open_default_apps_settings();
                        self.refresh_open_internal_pages("settings");
                        self.send_toast(
                            "Đã đăng ký Ferox Browser — chọn Ferox trong Cài đặt Windows vừa mở",
                            "success",
                        );
                    }
                    Err(err) => self.send_toast(&err, "error"),
                }
            }
            UiCommand::MediaControl {
                tab_id,
                action,
                value,
            } => {
                self.handle_media_control(tab_id, &action, value);
            }
            UiCommand::OpenMiniplayer { tab_id } => {
                self.close_popup();
                self.enter_miniplayer(tab_id);
            }
            UiCommand::CloseMiniplayer { pause, focus_tab } => {
                self.close_popup();
                self.exit_miniplayer(pause, focus_tab);
            }
            UiCommand::ToggleMiniplayer { tab_id } => {
                self.close_popup();
                self.toggle_miniplayer(tab_id);
            }
            UiCommand::ToggleReaderMode => {
                self.close_popup();
                self.toggle_reader_mode();
            }
            UiCommand::CaptureScreenshot { full_page } => {
                self.close_popup();
                self.capture_screenshot(full_page);
            }
            UiCommand::OpenScreenshotsFolder => {
                self.close_popup();
                let dir = self.screenshots_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_shell_path(&dir.to_string_lossy());
            }
            UiCommand::ToggleSidePanel => {
                self.close_popup();
                self.toggle_side_panel();
            }
            UiCommand::OpenSidePanelUrl { url, title } => {
                self.close_popup();
                self.open_side_panel_url(&url, title.as_deref());
            }
            UiCommand::AddWebPanel { title, url } => {
                self.add_web_panel(&title, &url);
            }
            UiCommand::RemoveWebPanel { id, url } => {
                self.remove_web_panel(id.as_deref(), url.as_deref());
            }
            UiCommand::CheckForUpdates => {
                self.start_update_check();
            }
            UiCommand::DownloadAndInstallUpdate => {
                self.start_update_download();
            }
        }
    }

    fn create_tab(&mut self, url: &str, private: bool, activate: bool, pinned: bool) -> u64 {
        let ws = self.active_workspace_id.clone();
        self.create_tab_in_workspace(url, private, activate, pinned, &ws)
    }

    fn workspace_profile_name(&self, ws_id: &str) -> Option<String> {
        self.workspaces
            .iter()
            .find(|w| w.id == ws_id && w.isolated)
            .map(|w| {
                let clean: String = w
                    .id
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                format!("ws_{}", clean)
            })
    }

    fn warm_newtab_pool(&mut self) {
        if self.prewarm_newtab.is_some() {
            return;
        }
        if let Ok((ctrl, wv)) =
            create_controller_sync(&self.env, self.window.hwnd_content, false, None)
        {
            configure_virtual_host(&wv, &self.ui_dir);
            set_controller_visible(&ctrl, false);
            navigate(&wv, &to_real_url("ferox://newtab"));
            self.prewarm_newtab = Some((ctrl, wv));
        }
    }

    fn maybe_clean_url(&self, raw: &str) -> String {
        if self.settings.auto_clean_urls
            && (raw.starts_with("http://") || raw.starts_with("https://"))
        {
            clean_tracking_url(raw).cleaned
        } else {
            raw.to_string()
        }
    }

    fn create_tab_in_workspace(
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
        let actual_url = to_real_url(&display);
        let profile_name = if private || pinned {
            None
        } else {
            self.workspace_profile_name(workspace_id)
        };

        let mut used_prewarm = false;
        let (ctrl, wv) = if display == "ferox://newtab" && !private && !pinned && profile_name.is_none()
        {
            if let Some(pair) = self.prewarm_newtab.take() {
                used_prewarm = true;
                pair
            } else {
                match create_controller_sync(
                    &self.env,
                    self.window.hwnd_content,
                    private,
                    profile_name.as_deref(),
                ) {
                    Ok(pair) => pair,
                    Err(err) => {
                        self.send_toast(&err, "error");
                        return 0;
                    }
                }
            }
        } else {
            match create_controller_sync(
                &self.env,
                self.window.hwnd_content,
                private,
                profile_name.as_deref(),
            ) {
                Ok(pair) => pair,
                Err(err) => {
                    self.send_toast(&err, "error");
                    return 0;
                }
            }
        };

        configure_virtual_host(&wv, &self.ui_dir);
        wire_tab_events(
            id,
            &wv,
            &ctrl,
            &self.env,
            private,
            profile_name,
            self.window.hwnd_miniplayer_content,
            Arc::clone(&self.miniplayer_pending),
            self.adblock.clone(),
            self.adblock_enabled_flag.clone(),
            self.adblock_event_pending.clone(),
            self.site_permissions.clone(),
            self.tx.clone(),
            self.window.hwnd_main,
        );
        set_controller_visible(&ctrl, false);
        add_document_created_script_fire_and_forget(&wv, MEDIA_BRIDGE_SCRIPT);
        if self.should_enable_youtube_adblock() {
            add_document_created_script(
                &wv,
                YOUTUBE_ADBLOCK_SCRIPT,
                id,
                self.tx.clone(),
                self.window.hwnd_main,
            );
        }

        let tab = TabState {
            id,
            title: if display.starts_with("ferox://newtab") {
                "Tab mới".to_string()
            } else {
                display.clone()
            },
            url: display,
            favicon_url: String::new(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            is_pinned: pinned,
            is_muted: false,
            is_playing_audio: false,
            is_sleeping: false,
            is_suspended: false,
            is_private: private,
            zoom_factor: 1.0,
            workspace_id: workspace_id.to_string(),
            yt_adblock_script_id: None,
            media_snapshot: None,
            last_active: Instant::now(),
            controller: Some(ctrl),
            webview: Some(wv.clone()),
        };

        if pinned {
            let insert_at = self.tabs.iter().filter(|t| t.is_pinned).count();
            self.tabs.insert(insert_at, tab);
        } else {
            self.tabs.push(tab);
        }

        if used_prewarm {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                t.is_loading = false;
            }
            self.push_internal_page_data(id, "newtab");
        } else {
            navigate(&wv, &actual_url);
        }
        self.session_dirty = true;

        if activate || self.active_tab_id == 0 {
            self.switch_tab(id);
        } else {
            self.mark_ui_dirty(true, true);
        }
        if used_prewarm {
            self.warm_newtab_pool();
        }
        id
    }

    fn switch_tab(&mut self, tab_id: u64) {
        let prev_tab_id = self.active_tab_id;
        let Some((target_pinned, target_ws)) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.is_pinned, t.workspace_id.clone()))
        else {
            return;
        };

        if !target_pinned
            && target_ws != self.active_workspace_id
            && self.workspaces.iter().any(|w| w.id == target_ws)
        {
            self.active_workspace_id = target_ws.clone();
            self.settings.active_workspace_id = target_ws;
            let _ = self.storage.save_settings(&self.settings);
        }

        if self.settings.auto_pip
            && prev_tab_id != 0
            && prev_tab_id != tab_id
            && self.active_split_pair().is_none()
        {
            if self.miniplayer_tab_id == Some(tab_id) && self.miniplayer_auto_opened {
                self.exit_miniplayer(false, false);
            } else if self.miniplayer_tab_id.is_none() {
                let should_auto_pip = self.tabs.iter().any(|t| {
                    t.id == prev_tab_id
                        && !t.url.starts_with("ferox://")
                        && t.webview.is_some()
                        && t.media_snapshot
                            .as_ref()
                            .is_some_and(|s| s.has_video && s.is_playing)
                });
                if should_auto_pip {
                    self.enter_miniplayer(prev_tab_id);
                    self.miniplayer_auto_opened = true;
                }
            }
        }

        self.active_tab_id = tab_id;
        self.workspace_last_tab
            .insert(self.active_workspace_id.clone(), tab_id);
        self.session_dirty = true;

        let visible_pair = self.active_split_pair();
        let is_visible = |id: u64| -> bool {
            match visible_pair {
                Some((l, r)) => id == l || id == r,
                None => id == tab_id,
            }
        };

        for t in &mut self.tabs {
            if !is_visible(t.id) {
                if self.miniplayer_tab_id == Some(t.id) {
                    if !self.miniplayer_reparented {
                        if let Some(ctrl) = &t.controller {
                            set_controller_parent(ctrl, self.window.hwnd_miniplayer_bg);
                            let (cw, ch) = self.window.miniplayer_content_size();
                            set_controller_bounds(ctrl, cw, ch);
                            set_controller_visible(ctrl, true);
                        }
                    }
                    continue;
                }
                if let Some(ctrl) = &t.controller {
                    set_controller_visible(ctrl, false);
                }
                if !t.is_playing_audio {
                    if let Some(wv) = &t.webview {
                        set_memory_target_low(wv, true);
                    }
                }
            }
        }

        let wake_ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| is_visible(t.id) && (t.is_sleeping || t.controller.is_none()))
            .map(|t| t.id)
            .collect();
        for wid in wake_ids {
            self.wake_tab(wid);
        }

        let (_, _, _, content_w, content_h) = self.window.layout_panes(
            self.docked_chrome_height_css(),
            self.sidebar_width_css(),
            !self.sidebar_hover_open,
            self.settings.auto_hide_top_bar,
            self.panel_width_css(),
        );

        for t in &mut self.tabs {
            if is_visible(t.id) {
                if self.miniplayer_tab_id == Some(t.id) {
                    if self.miniplayer_reparented {
                        continue;
                    }
                    if let Some(ctrl) = &t.controller {
                        set_controller_parent(ctrl, self.window.hwnd_content);
                    }
                }
                t.last_active = Instant::now();
                if let Some(wv) = &t.webview {
                    if t.is_suspended {
                        resume_webview(wv);
                        t.is_suspended = false;
                    }
                    set_memory_target_low(wv, false);
                }
                if let Some(ctrl) = &t.controller {
                    set_controller_visible(ctrl, true);
                }
            }
        }

        self.layout_content_panes(content_w, content_h);
        if !(self.miniplayer_reparented && self.miniplayer_tab_id == Some(tab_id)) {
            if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                if let Some(ctrl) = &t.controller {
                    unsafe {
                        let _ = ctrl.MoveFocus(
                            webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                        );
                    }
                }
            }
        }

        self.mark_ui_dirty(true, true);
    }

    fn wake_tab(&mut self, tab_id: u64) {
        let Some((url, private, zoom, muted, pinned, ws_id)) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| {
                (
                    t.url.clone(),
                    t.is_private,
                    t.zoom_factor,
                    t.is_muted,
                    t.is_pinned,
                    t.workspace_id.clone(),
                )
            })
        else {
            return;
        };

        let profile_name = if private || pinned {
            None
        } else {
            self.workspace_profile_name(&ws_id)
        };
        let Ok((ctrl, wv)) = create_controller_sync(
            &self.env,
            self.window.hwnd_content,
            private,
            profile_name.as_deref(),
        ) else {
            return;
        };
        configure_virtual_host(&wv, &self.ui_dir);
        wire_tab_events(
            tab_id,
            &wv,
            &ctrl,
            &self.env,
            private,
            profile_name,
            self.window.hwnd_miniplayer_content,
            Arc::clone(&self.miniplayer_pending),
            self.adblock.clone(),
            self.adblock_enabled_flag.clone(),
            self.adblock_event_pending.clone(),
            self.site_permissions.clone(),
            self.tx.clone(),
            self.window.hwnd_main,
        );
        unsafe {
            let _ = ctrl.SetZoomFactor(zoom);
            if muted {
                if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                    let _ = w8.SetIsMuted(true);
                }
            }
        }
        if self.should_enable_youtube_adblock() {
            add_document_created_script(
                &wv,
                YOUTUBE_ADBLOCK_SCRIPT,
                tab_id,
                self.tx.clone(),
                self.window.hwnd_main,
            );
        }
        add_document_created_script_fire_and_forget(&wv, MEDIA_BRIDGE_SCRIPT);
        let real_url = to_real_url(&url);
        navigate(&wv, &real_url);

        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.controller = Some(ctrl);
            t.webview = Some(wv);
            t.is_sleeping = false;
            t.is_suspended = false;
            t.is_loading = true;
            t.yt_adblock_script_id = None;
            t.last_active = Instant::now();
        }
    }

    fn should_enable_youtube_adblock(&self) -> bool {
        self.settings.adblock_enabled
            && !self.adblock.read().unwrap().is_host_whitelisted("youtube.com")
    }

    fn sync_youtube_adblock_scripts(&mut self) {
        let enable = self.should_enable_youtube_adblock();
        for t in &mut self.tabs {
            let Some(wv) = &t.webview else {
                t.yt_adblock_script_id = None;
                continue;
            };
            if enable {
                if t.yt_adblock_script_id.is_none() {
                    add_document_created_script(
                        wv,
                        YOUTUBE_ADBLOCK_SCRIPT,
                        t.id,
                        self.tx.clone(),
                        self.window.hwnd_main,
                    );
                }
            } else if let Some(sid) = t.yt_adblock_script_id.take() {
                remove_document_created_script(wv, &sid);
            }
        }
    }

    fn is_tab_in_active_split(&self, tab_id: u64) -> bool {
        self.active_split_pair()
            .map(|(l, r)| tab_id == l || tab_id == r)
            .unwrap_or(false)
    }

    fn sleep_tab_by_id(&mut self, tab_id: u64) {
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
            if let Some(ctrl) = t.controller.take() {
                unsafe {
                    let _ = ctrl.Close();
                }
            }
            t.webview = None;
            t.yt_adblock_script_id = None;
            t.media_snapshot = None;
            t.is_sleeping = true;
            t.is_suspended = false;
            t.is_loading = false;
        }
        self.mark_ui_dirty(false, true);
    }

    fn sleep_idle_tabs(&mut self) {
        let split = self.active_split_pair();
        let mp_id = self.miniplayer_tab_id;
        let is_protected = |id: u64| -> bool {
            id == self.active_tab_id
                || mp_id == Some(id)
                || split.map(|(l, r)| id == l || id == r).unwrap_or(false)
        };

        // Tier 2: Soft-suspend background tabs idle >= 120s (keeps DOM/scroll instant-wake)
        for t in &mut self.tabs {
            if !is_protected(t.id)
                && !t.is_sleeping
                && !t.is_suspended
                && !t.is_playing_audio
                && !t.url.starts_with("ferox://")
                && t.last_active.elapsed().as_secs() >= 120
            {
                if let Some(wv) = &t.webview {
                    try_suspend_webview(wv);
                    t.is_suspended = true;
                }
            }
        }

        // Tier 3: Full controller close after configured tab_sleep_minutes
        let mins = self.settings.tab_sleep_minutes;
        if mins == 0 {
            return;
        }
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

    fn close_tab(&mut self, tab_id: u64) {
        if self.miniplayer_tab_id == Some(tab_id) {
            self.exit_miniplayer(true, false);
        }
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        self.session_dirty = true;
        let was_split_member = self
            .split_pair
            .map(|(l, r)| l == tab_id || r == tab_id)
            .unwrap_or(false);
        if was_split_member {
            self.split_pair = None;
        }

        let mut removed = self.tabs.remove(pos);
        self.sync_media_poll_timer();
        if let Some(ctrl) = removed.controller.take() {
            unsafe {
                let _ = ctrl.Close();
            }
        }
        self.adblock.write().unwrap().remove_tab_count(tab_id);

        if !removed.is_private && !removed.url.is_empty() {
            self.closed_tabs.push(ClosedTabEntry {
                url: removed.url,
                title: removed.title,
                is_pinned: removed.is_pinned,
                workspace_id: removed.workspace_id.clone(),
            });
            if self.closed_tabs.len() > 25 {
                self.closed_tabs.remove(0);
            }
        }

        if self.tabs.is_empty() {
            let home = self.settings.home_url.clone();
            self.create_tab(&home, false, true, false);
            return;
        }

        let active_ws_has_tabs = self
            .tabs
            .iter()
            .any(|t| t.is_pinned || t.workspace_id == self.active_workspace_id);
        if !active_ws_has_tabs {
            let home = self.settings.home_url.clone();
            self.create_tab(&home, false, true, false);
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
            self.mark_ui_dirty(true, true);
        }
    }

    fn reopen_closed_tab(&mut self) {
        if let Some(entry) = self.closed_tabs.pop() {
            let ws = if self.workspaces.iter().any(|w| w.id == entry.workspace_id) {
                entry.workspace_id
            } else {
                self.active_workspace_id.clone()
            };
            let id = self.create_tab_in_workspace(&entry.url, false, true, entry.is_pinned, &ws);
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                t.title = entry.title;
            }
            self.mark_ui_dirty(true, true);
        }
    }

    fn visible_tab_ids(&self) -> Vec<u64> {
        self.tabs
            .iter()
            .filter(|t| t.is_pinned || t.workspace_id == self.active_workspace_id)
            .map(|t| t.id)
            .collect()
    }

    fn cycle_tab(&mut self, delta: isize) {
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

    fn switch_tab_by_index(&mut self, index: usize) {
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

    fn switch_workspace(&mut self, id: &str) {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return;
        }
        if self.active_tab_id != 0 {
            self.workspace_last_tab
                .insert(self.active_workspace_id.clone(), self.active_tab_id);
        }
        self.active_workspace_id = id.to_string();
        self.settings.active_workspace_id = self.active_workspace_id.clone();
        let _ = self.storage.save_settings(&self.settings);
        self.session_dirty = true;

        let preferred = self
            .workspace_last_tab
            .get(id)
            .copied()
            .filter(|&tid| {
                self.tabs
                    .iter()
                    .any(|t| t.id == tid && (t.workspace_id == id || t.is_pinned))
            });
        let target = preferred.or_else(|| {
            self.tabs
                .iter()
                .find(|t| !t.is_pinned && t.workspace_id == id)
                .map(|t| t.id)
        });

        if let Some(tid) = target {
            self.switch_tab(tid);
        } else {
            let home = self.settings.home_url.clone();
            self.create_tab_in_workspace(&home, false, true, false, id);
        }
    }

    fn cycle_workspace(&mut self, delta: isize) {
        if self.workspaces.len() <= 1 {
            return;
        }
        let Some(idx) = self
            .workspaces
            .iter()
            .position(|w| w.id == self.active_workspace_id)
        else {
            return;
        };
        let len = self.workspaces.len() as isize;
        let next = ((idx as isize + delta).rem_euclid(len)) as usize;
        let next_id = self.workspaces[next].id.clone();
        self.switch_workspace(&next_id);
    }

    fn create_workspace(&mut self, name: &str, icon: &str, color: &str, isolated: bool) {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return;
        }
        let id = format!("ws_{}", Utc::now().timestamp_millis());
        let ws = WorkspaceInfo {
            id: id.clone(),
            name: clean_name.to_string(),
            icon: if icon.trim().is_empty() {
                "layers".to_string()
            } else {
                icon.trim().to_string()
            },
            color: if color.trim().is_empty() {
                "#3b82f6".to_string()
            } else {
                color.trim().to_string()
            },
            isolated,
        };
        let pos = self.workspaces.len() as i64;
        let _ = self.storage.upsert_workspace(&ws, pos);
        self.workspaces.push(ws);
        self.switch_workspace(&id);
    }

    fn update_workspace(
        &mut self,
        id: &str,
        name: &str,
        icon: &str,
        color: &str,
        isolated: bool,
    ) {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return;
        }
        if let Some((idx, ws)) = self
            .workspaces
            .iter_mut()
            .enumerate()
            .find(|(_, w)| w.id == id)
        {
            ws.name = clean_name.to_string();
            if !icon.trim().is_empty() {
                ws.icon = icon.trim().to_string();
            }
            if !color.trim().is_empty() {
                ws.color = color.trim().to_string();
            }
            ws.isolated = isolated;
            let _ = self.storage.upsert_workspace(ws, idx as i64);
        }
        self.update_layout();
        self.mark_ui_dirty(true, true);
    }

    fn delete_workspace(&mut self, id: &str) {
        if self.workspaces.len() <= 1 {
            self.send_toast("Cần giữ ít nhất 1 không gian làm việc", "info");
            return;
        }
        let Some(pos) = self.workspaces.iter().position(|w| w.id == id) else {
            return;
        };
        self.workspaces.remove(pos);
        let fallback_id = self
            .workspaces
            .iter()
            .find(|w| w.id == "default")
            .or_else(|| self.workspaces.first())
            .map(|w| w.id.clone())
            .unwrap_or_else(|| "default".to_string());

        for t in &mut self.tabs {
            if t.workspace_id == id {
                t.workspace_id = fallback_id.clone();
            }
        }
        let _ = self.storage.delete_workspace(id);
        self.session_dirty = true;
        if self.active_workspace_id == id {
            self.switch_workspace(&fallback_id);
        } else {
            self.mark_ui_dirty(true, true);
        }
    }

    fn move_tab_to_workspace(&mut self, tab_id: u64, workspace_id: &str) {
        if !self.workspaces.iter().any(|w| w.id == workspace_id) {
            return;
        }
        if self
            .split_pair
            .map(|(l, r)| l == tab_id || r == tab_id)
            .unwrap_or(false)
        {
            self.split_pair = None;
        }
        let mut changed = false;
        let mut prev_ws = String::new();
        let mut is_priv = false;
        let mut was_pinned = false;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if t.workspace_id != workspace_id {
                prev_ws = t.workspace_id.clone();
                is_priv = t.is_private;
                was_pinned = t.is_pinned;
                t.workspace_id = workspace_id.to_string();
                t.is_pinned = false;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let prev_profile = if is_priv || was_pinned {
            None
        } else {
            self.workspace_profile_name(&prev_ws)
        };
        let next_profile = if is_priv {
            None
        } else {
            self.workspace_profile_name(workspace_id)
        };
        if prev_profile != next_profile {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                if let Some(ctrl) = t.controller.take() {
                    unsafe {
                        let _ = ctrl.Close();
                    }
                }
                t.webview = None;
                t.is_sleeping = true;
            }
            if self.active_tab_id == tab_id && workspace_id == self.active_workspace_id {
                self.wake_tab(tab_id);
            }
        }
        self.session_dirty = true;
        if self.active_tab_id == tab_id && workspace_id != self.active_workspace_id {
            if let Some(stay_id) = self
                .tabs
                .iter()
                .find(|t| t.id != tab_id && (t.is_pinned || t.workspace_id == self.active_workspace_id))
                .map(|t| t.id)
            {
                self.switch_tab(stay_id);
            } else {
                self.switch_workspace(workspace_id);
            }
        } else {
            self.update_layout();
            self.mark_ui_dirty(true, true);
        }
    }

    fn toggle_split_view(&mut self) {
        if self.active_split_pair().is_some() {
            self.close_split_view();
            return;
        }
        let left_id = self.active_tab_id;
        let sibling_id = self
            .tabs
            .iter()
            .find(|t| {
                t.id != left_id && !t.is_pinned && t.workspace_id == self.active_workspace_id
            })
            .map(|t| t.id);

        let right_id = match sibling_id {
            Some(id) => id,
            None => {
                let home = self.settings.home_url.clone();
                let new_id = self.create_tab(&home, false, false, false);
                if new_id == 0 {
                    return;
                }
                new_id
            }
        };
        self.split_pair = Some((left_id, right_id));
        self.switch_tab(left_id);
    }

    fn split_with_tab(&mut self, tab_id: u64) {
        if tab_id == self.active_tab_id {
            self.toggle_split_view();
            return;
        }
        if !self.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if !t.is_pinned {
                t.workspace_id = self.active_workspace_id.clone();
            }
        }
        self.split_pair = Some((self.active_tab_id, tab_id));
        self.switch_tab(self.active_tab_id);
    }

    fn swap_split_panes(&mut self) {
        if let Some((l, r)) = self.active_split_pair() {
            self.split_pair = Some((r, l));
            self.update_layout();
            self.mark_ui_dirty(true, true);
        }
    }

    fn close_split_view(&mut self) {
        if self.split_pair.is_some() {
            self.split_pair = None;
            self.switch_tab(self.active_tab_id);
        }
    }

    fn open_command_palette(&mut self) {
        let (cw, _) = self.window.client_size();
        let scale = self.window.dpi_scale();
        let client_w_css = (cw as f64) / scale;
        let width = 560.0_f64.min((client_w_css - 24.0).max(300.0));
        let anchor_x = ((client_w_css - width) / 2.0).max(8.0);
        let anchor_y = self.window.top_inset_css() + self.top_offset_for_content_css() + 14.0;
        self.open_ui_popup("palette", anchor_x, anchor_y, width, 400.0);
    }

    fn handle_palette_action(&mut self, action: &str) {
        match action {
            "split_toggle" => self.toggle_split_view(),
            "split_swap" => self.swap_split_panes(),
            "split_close" => self.close_split_view(),
            "new_workspace" => {
                let (cw, _) = self.window.client_size();
                let scale = self.window.dpi_scale();
                let client_w_css = (cw as f64) / scale;
                let anchor_x = if self.settings.sidebar_collapsed { 12.0 } else { 18.0 };
                let anchor_y = self.window.top_inset_css() + self.top_offset_for_content_css() + 16.0;
                let w = 310.0_f64.min((client_w_css - 24.0).max(260.0));
                self.open_ui_popup("workspaces", anchor_x, anchor_y, w, 390.0);
            }
            "toggle_sidebar" => self.toggle_sidebar(),
            "toggle_auto_hide_top" => self.toggle_auto_hide_top_bar(),
            "open_media" => self.open_media_controls_popup(),
            "toggle_miniplayer" => self.toggle_miniplayer(None),
            "toggle_bookmarks_bar" => {
                self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
                let _ = self.storage.save_settings(&self.settings);
                self.update_layout();
                self.mark_ui_dirty(true, false);
            }
            "private_tab" => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, true, true, false);
            }
            "new_tab" => {
                let home = self.settings.home_url.clone();
                self.create_tab(&home, false, true, false);
            }
            "sleep_idle" => {
                let ids: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.id != self.active_tab_id
                            && !self.is_tab_in_active_split(t.id)
                            && !t.is_pinned
                            && !t.is_sleeping
                            && !t.is_playing_audio
                    })
                    .map(|t| t.id)
                    .collect();
                let count = ids.len();
                for id in ids {
                    self.sleep_tab_by_id(id);
                }
                self.send_toast(&format!("Đã ngủ đông {} tab nền", count), "info");
            }
            "toggle_theme" => {
                self.settings.theme = if self.settings.theme == "light" {
                    "dark".to_string()
                } else {
                    "light".to_string()
                };
                let _ = self.storage.save_settings(&self.settings);
                self.update_layout();
                self.mark_ui_dirty(true, true);
                self.refresh_open_internal_pages("settings");
            }
            "open_settings" => {
                self.create_tab("ferox://settings", false, true, false);
            }
            "open_bookmarks" => {
                self.create_tab("ferox://bookmarks", false, true, false);
            }
            "open_history" => {
                self.create_tab("ferox://history", false, true, false);
            }
            "open_downloads" => {
                self.create_tab("ferox://downloads", false, true, false);
            }
            "open_extensions" => {
                self.create_tab("ferox://extensions", false, true, false);
            }
            "open_adblock" => {
                self.create_tab("ferox://adblock", false, true, false);
            }
            "devtools" => self.open_devtools(),
            "fullscreen" => {
                if self.sidebar_hover_open || self.sidebar_anim.is_some() {
                    self.hide_floating_sidebar_immediately();
                }
                self.window.toggle_fullscreen();
                self.update_layout();
            }
            "reopen_tab" => self.reopen_closed_tab(),
            "copy_clean_url" => self.copy_clean_url(None),
            "toggle_reader" => self.toggle_reader_mode(),
            "capture_visible" => self.capture_screenshot(false),
            "capture_full" => self.capture_screenshot(true),
            "toggle_side_panel" => self.toggle_side_panel(),
            _ => {}
        }
    }

    fn toggle_reader_mode(&mut self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
            return;
        };
        if !tab.url.starts_with("http://") && !tab.url.starts_with("https://") {
            self.send_toast(
                "Chế độ đọc chỉ hỗ trợ trang web http/https",
                "info",
            );
            return;
        }
        if let Some(wv) = &tab.webview {
            execute_simple_script(wv, READER_MODE_TOGGLE_SCRIPT);
        }
    }

    fn screenshots_dir(&self) -> PathBuf {
        if let Some(ud) = UserDirs::new() {
            if let Some(pic) = ud.picture_dir() {
                return pic.join("Ferox Screenshots");
            }
            if let Some(dl) = ud.download_dir() {
                return dl.join("Ferox Screenshots");
            }
        }
        self.data_dir.join("screenshots")
    }

    fn capture_screenshot(&mut self, full_page: bool) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active_tab_id) else {
            return;
        };
        if let Some(wv) = &tab.webview {
            capture_screenshot_cdp(
                wv,
                full_page,
                self.tx.clone(),
                self.window.hwnd_main,
            );
        }
    }

    fn ensure_side_panel_webview(&mut self) -> bool {
        if self.side_panel_ctrl.is_some() && self.side_panel_wv.is_some() {
            return true;
        }
        let Ok((ctrl, wv)) =
            create_controller_sync(&self.env, self.window.hwnd_panel_content, false, None)
        else {
            return false;
        };
        configure_virtual_host(&wv, &self.ui_dir);
        wire_side_panel_events(
            &wv,
            &ctrl,
            &self.env,
            self.adblock.clone(),
            self.adblock_enabled_flag.clone(),
            self.adblock_event_pending.clone(),
            self.tx.clone(),
            self.window.hwnd_main,
        );
        self.side_panel_ctrl = Some(ctrl);
        self.side_panel_wv = Some(wv);
        self.side_panel_suspended = false;
        true
    }

    fn toggle_side_panel(&mut self) {
        if self.side_panel_open {
            self.close_side_panel();
        } else {
            let target = self.side_panel_url.clone();
            let title = self.side_panel_title.clone();
            self.open_side_panel_url(&target, Some(&title));
        }
    }

    fn open_side_panel_url(&mut self, raw_url: &str, title_opt: Option<&str>) {
        let clean_raw = raw_url.trim();
        if !clean_raw.starts_with("http://") && !clean_raw.starts_with("https://") {
            self.send_toast("Bảng web chỉ hỗ trợ liên kết http/https", "info");
            return;
        }
        let target = self.maybe_clean_url(clean_raw);
        let needs_nav = self.side_panel_wv.is_none() || self.side_panel_url != target;
        self.side_panel_url = target.clone();
        if let Some(t) = title_opt {
            if !t.trim().is_empty() {
                self.side_panel_title = t.trim().to_string();
            }
        } else if needs_nav {
            self.side_panel_title = extract_host(&target);
        }
        if !self.ensure_side_panel_webview() {
            self.send_toast("Không khởi tạo được Bảng web bên phải", "error");
            return;
        }
        if let Some(wv) = &self.side_panel_wv {
            if self.side_panel_suspended {
                resume_webview(wv);
                self.side_panel_suspended = false;
            }
            set_memory_target_low(wv, false);
            if needs_nav {
                navigate(wv, &target);
            }
        }
        self.side_panel_open = true;
        self.window.update_panel_chrome(
            &self.side_panel_title,
            &self.side_panel_url,
            self.settings.theme == "light",
            self.settings.language == "en",
        );
        self.update_layout();
        self.mark_ui_dirty(true, false);
    }

    fn close_side_panel(&mut self) {
        if !self.side_panel_open {
            return;
        }
        self.side_panel_open = false;
        if let Some(ctrl) = &self.side_panel_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.side_panel_wv {
            set_memory_target_low(wv, true);
            try_suspend_webview(wv);
            self.side_panel_suspended = true;
        }
        self.update_layout();
        self.mark_ui_dirty(true, false);
    }

    fn add_web_panel(&mut self, title: &str, raw_url: &str) {
        let clean_url = raw_url.trim();
        if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
            return;
        }
        let id = format!(
            "wp_{}",
            Utc::now().timestamp_millis()
        );
        let sort_order = self
            .web_panels
            .iter()
            .map(|p| p.sort_order)
            .max()
            .unwrap_or(0)
            + 1;
        let stored = StoredWebPanel {
            id,
            title: title.trim().to_string(),
            url: clean_url.to_string(),
            sort_order,
        };
        let _ = self.storage.upsert_web_panel(&stored);
        self.web_panels = self
            .storage
            .list_web_panels()
            .unwrap_or_default()
            .into_iter()
            .map(|p| WebPanelItem {
                id: p.id,
                title: p.title,
                url: p.url,
                sort_order: p.sort_order,
            })
            .collect();
        self.mark_ui_dirty(true, false);
        self.refresh_popup_if_open();
        self.send_toast(&format!("Đã ghim {} vào Bảng web", stored.title), "success");
    }

    fn remove_web_panel(&mut self, id: Option<&str>, url: Option<&str>) {
        let target_id = id
            .map(|s| s.to_string())
            .or_else(|| {
                url.and_then(|u| {
                    self.web_panels
                        .iter()
                        .find(|p| p.url == u)
                        .map(|p| p.id.clone())
                })
            });
        if let Some(pid) = target_id {
            let _ = self.storage.remove_web_panel(&pid);
            self.web_panels = self
                .storage
                .list_web_panels()
                .unwrap_or_default()
                .into_iter()
                .map(|p| WebPanelItem {
                    id: p.id,
                    title: p.title,
                    url: p.url,
                    sort_order: p.sort_order,
                })
                .collect();
            self.mark_ui_dirty(true, false);
            self.refresh_popup_if_open();
        }
    }

    fn start_update_check(&mut self) {
        self.update_status.state = "checking".to_string();
        self.update_status.message = "Đang kiểm tra bản phát hành mới trên GitHub...".to_string();
        self.refresh_open_internal_pages("settings");

        let utx = self.update_check_tx.clone();
        let hwnd_raw = self.window.hwnd_main.0 as isize;
        let current = env!("CARGO_PKG_VERSION").to_string();
        std::thread::spawn(move || {
            let res = updater::check_latest_release(&current);
            let _ = utx.send(res);
            unsafe {
                let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    crate::window::WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
        });
    }

    fn start_update_download(&mut self) {
        let Some(info) = self.last_release_info.clone() else {
            self.send_toast("Hãy kiểm tra cập nhật trước khi tải", "info");
            return;
        };
        if info.download_url.is_none() {
            self.send_toast("Bản phát hành mới chưa có tệp cài đặt .exe", "error");
            return;
        }
        self.update_status.state = "downloading".to_string();
        self.update_status.message = "Đang tải bộ cài & xác minh SHA-256...".to_string();
        self.refresh_open_internal_pages("settings");

        let dtx = self.update_dl_tx.clone();
        let hwnd_raw = self.window.hwnd_main.0 as isize;
        std::thread::spawn(move || {
            let res = updater::download_and_verify_installer(&info);
            let _ = dtx.send(res);
            unsafe {
                let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    crate::window::WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
        });
    }

    fn copy_clean_url(&mut self, explicit_tab_id: Option<u64>) {
        let tid = explicit_tab_id.unwrap_or(self.active_tab_id);
        let Some(url) = self.tabs.iter().find(|t| t.id == tid).map(|t| t.url.clone()) else {
            return;
        };
        self.copy_clean_url_str(&url);
    }

    fn copy_clean_url_str(&mut self, raw_url: &str) {
        let res = clean_tracking_url(raw_url);
        if copy_text_to_clipboard(self.window.hwnd_main, &res.cleaned) {
            let msg = if self.settings.language == "en" {
                if res.removed_count > 0 {
                    format!("Copied clean URL (stripped {} tracking param(s))", res.removed_count)
                } else {
                    "Copied clean URL".to_string()
                }
            } else if res.removed_count > 0 {
                format!("Đã sao chép URL sạch (bỏ {} mã theo dõi)", res.removed_count)
            } else {
                "Đã sao chép URL sạch".to_string()
            };
            self.send_toast(&msg, "success");
        }
    }

    fn ensure_glance_webview(&mut self) -> bool {
        let profile_name = self.workspace_profile_name(&self.active_workspace_id);
        if self.glance_ctrl.is_some()
            && self.glance_wv.is_some()
            && self.glance_profile == profile_name
        {
            return true;
        }
        if let Some(prev) = self.glance_ctrl.take() {
            unsafe {
                let _ = prev.Close();
            }
        }
        self.glance_wv = None;
        let Ok((ctrl, wv)) = create_controller_sync(
            &self.env,
            self.window.hwnd_glance_content,
            false,
            profile_name.as_deref(),
        ) else {
            return false;
        };
        configure_virtual_host(&wv, &self.ui_dir);
        wire_glance_events(
            &wv,
            &ctrl,
            &self.env,
            self.adblock.clone(),
            self.adblock_enabled_flag.clone(),
            self.adblock_event_pending.clone(),
            self.tx.clone(),
            self.window.hwnd_main,
        );
        self.glance_ctrl = Some(ctrl);
        self.glance_wv = Some(wv);
        self.glance_profile = profile_name;
        true
    }

    fn open_glance(&mut self, raw_url: &str) {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://"))
        {
            return;
        }
        let cleaned = self.maybe_clean_url(trimmed);
        let clean = cleaned.as_str();
        self.close_popup();
        if !self.ensure_glance_webview() {
            self.create_tab(clean, false, true, false);
            return;
        }
        self.glance_url = clean.to_string();
        self.glance_title = clean.to_string();
        self.glance_open = true;

        if let Some(wv) = &self.glance_wv {
            resume_webview(wv);
            set_memory_target_low(wv, false);
            navigate(wv, clean);
        }
        let (gw, gh) = self.window.show_glance(
            &self.glance_title,
            &self.glance_url,
            self.settings.theme == "light",
            self.settings.language == "en",
        );
        if let Some(ctrl) = &self.glance_ctrl {
            set_controller_bounds(ctrl, gw, gh);
            set_controller_visible(ctrl, true);
        }
    }

    fn close_glance(&mut self) {
        if !self.glance_open {
            return;
        }
        self.glance_open = false;
        self.window.hide_glance();
        if let Some(ctrl) = &self.glance_ctrl {
            set_controller_visible(ctrl, false);
        }
        if let Some(wv) = &self.glance_wv {
            navigate(wv, "about:blank");
            set_memory_target_low(wv, true);
            try_suspend_webview(wv);
        }
    }

    fn promote_glance_to_tab(&mut self) {
        let url = self.glance_url.clone();
        self.close_glance();
        if !url.is_empty() && url != "about:blank" {
            self.create_tab(&url, false, true, false);
        }
    }

    fn navigate_active_tab(&mut self, raw_url: &str) {
        let cleaned = self.maybe_clean_url(raw_url);
        let display = to_display_url(&cleaned);
        let real = to_real_url(&display);
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            t.url = display;
            if let Some(wv) = &t.webview {
                navigate(wv, &real);
            }
        }
        self.session_dirty = true;
        self.mark_ui_dirty(true, true);
    }

    fn go_back(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                unsafe {
                    let _ = wv.GoBack();
                }
            }
        }
    }

    fn go_forward(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                unsafe {
                    let _ = wv.GoForward();
                }
            }
        }
    }

    fn reload_active_tab(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                unsafe {
                    let _ = wv.Reload();
                }
            }
        }
    }

    fn stop_active_tab(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                unsafe {
                    let _ = wv.Stop();
                }
            }
        }
    }

    fn adjust_zoom(&mut self, delta: f64) {
        let current = self
            .tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .map(|t| t.zoom_factor)
            .unwrap_or(1.0);
        self.set_zoom((current + delta).clamp(0.25, 3.0));
    }

    fn set_zoom(&mut self, zoom: f64) {
        let rounded = (zoom * 100.0).round() / 100.0;
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            t.zoom_factor = rounded;
            if let Some(ctrl) = &t.controller {
                unsafe {
                    let _ = ctrl.SetZoomFactor(rounded);
                }
            }
        }
        self.mark_ui_dirty(true, false);
    }

    fn open_devtools(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                unsafe {
                    let _ = wv.OpenDevToolsWindow();
                }
            }
        }
    }

    fn print_active_tab(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            if let Some(wv) = &t.webview {
                execute_script(wv, "window.print();");
            }
        }
    }

    fn refresh_bookmarks_cache(&mut self) {
        self.bookmarks_cache = self.storage.list_bookmarks();
    }

    fn toggle_current_bookmark(&mut self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active_tab_id) {
            let _ = self.storage.toggle_bookmark(&t.title, &t.url);
            self.refresh_bookmarks_cache();
            self.mark_ui_dirty(true, false);
            self.refresh_open_internal_pages("bookmarks");
        }
    }

    fn close_find_bar(&mut self) {
        if self.find_bar_open {
            self.find_bar_open = false;
            self.update_layout();
            self.mark_ui_dirty(true, false);
        }
    }

    fn ensure_popup_webview(&mut self) -> bool {
        if self.popup_ctrl.is_some() && self.popup_wv.is_some() {
            return true;
        }
        let Ok((ctrl, wv)) = create_controller_sync(&self.env, self.window.hwnd_popup, false, None) else {
            return false;
        };
        configure_virtual_host(&wv, &self.ui_dir);
        attach_accelerator_handler(&ctrl, self.tx.clone(), self.window.hwnd_main);
        attach_internal_message_handler(&wv, self.tx.clone(), self.window.hwnd_main, "popup");
        set_memory_target_low(&wv, true);
        unsafe {
            if let Ok(s) = wv.Settings() {
                let _ = s.SetAreDefaultContextMenusEnabled(false);
                let _ = s.SetIsStatusBarEnabled(false);
            }
        }
        navigate(&wv, &format!("https://{}/popup.html", VIRTUAL_HOST));
        self.popup_ctrl = Some(ctrl);
        self.popup_wv = Some(wv);
        true
    }

    fn open_ui_popup(
        &mut self,
        kind: &str,
        anchor_x: f64,
        anchor_y: f64,
        width: f64,
        height: f64,
    ) {
        if self.popup_kind.as_deref() == Some(kind) && kind != "omnibox" {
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

        let focus_popup = kind != "omnibox";
        let (w, h) = self
            .window
            .show_popup(anchor_x, anchor_y, width, height, focus_popup);
        if let Some(ctrl) = &self.popup_ctrl {
            set_controller_bounds(ctrl, w, h);
        }

        self.popup_kind = Some(kind.to_string());
        self.popup_is_extension = false;

        if kind == "media" {
            self.poll_media_states();
            self.sync_media_poll_timer();
        }

        let suggestions = if kind == "omnibox" {
            let list = self.build_omnibox_suggestions("");
            self.omnibox_suggestions = list.clone();
            self.omnibox_selected = None;
            list
        } else {
            Vec::new()
        };
        self.send_popup_mode(kind, suggestions);
    }

    fn open_extension_popup(&mut self, ext_id: &str, mut anchor_x: f64, mut anchor_y: f64) {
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
            // If no popup, open options page if available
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
            if let Ok((ctrl, wv)) = create_controller_sync(&self.env, self.window.hwnd_popup, false, None)
            {
                attach_accelerator_handler(&ctrl, self.tx.clone(), self.window.hwnd_main);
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
        self.popup_kind = Some(format!("ext:{}", ext_id));
        self.popup_is_extension = true;
    }

    fn close_popup(&mut self) {
        if self.popup_kind.is_some() || self.popup_is_extension {
            self.window.hide_popup();
            self.popup_kind = None;
            self.popup_is_extension = false;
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
    }

    fn push_popup_state_update(&self) {
        if let Some(kind) = &self.popup_kind {
            if !self.popup_is_extension && kind != "palette" && kind != "workspaces" && kind != "omnibox" {
                if let Some(wv) = &self.popup_wv {
                    let ev = HostEvent::StateUpdate(self.build_state_snapshot(true));
                    if let Ok(json) = serde_json::to_string(&ev) {
                        post_json(wv, &json);
                    }
                }
            }
        }
    }

    fn refresh_popup_if_open(&self) {
        if let Some(kind) = &self.popup_kind {
            if !self.popup_is_extension {
                self.send_popup_mode(kind, Vec::new());
            }
        }
    }

    fn send_popup_mode(&self, kind: &str, suggestions: Vec<OmniboxSuggestion>) {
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
            kind: kind.to_string(),
            state,
            adblock,
            suggestions,
        }) {
            post_json(wv, &json);
        }
    }

    fn build_omnibox_suggestions(&self, query: &str) -> Vec<OmniboxSuggestion> {
        let q = query.trim();
        let ql = q.to_ascii_lowercase();
        let mut out = Vec::new();
        let mut seen = HashSet::new();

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

        let internal_pages = [
            ("ferox://newtab", "Tab mới"),
            ("ferox://adblock", "Ferox AdBlock — Thống kê & Bộ lọc"),
            ("ferox://extensions", "Tiện ích mở rộng (Extensions)"),
            ("ferox://history", "Lịch sử duyệt web"),
            ("ferox://bookmarks", "Dấu trang (Bookmarks)"),
            ("ferox://downloads", "Tệp đã tải xuống"),
            ("ferox://settings", "Cài đặt trình duyệt"),
        ];
        for (url, title) in internal_pages {
            if (q.is_empty() || url.contains(&ql) || title.to_ascii_lowercase().contains(&ql))
                && seen.insert(url.to_string())
                && q.starts_with("ferox")
            {
                out.push(OmniboxSuggestion {
                    kind: "internal".into(),
                    title: title.into(),
                    url: url.into(),
                    tab_id: None,
                    workspace_name: None,
                });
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

        if !q.is_empty() && !looks_like_url(q) {
            out.push(OmniboxSuggestion {
                kind: "search".into(),
                title: format!(
                    "Tìm kiếm \"{}\" trên {}",
                    q,
                    search_engine_label(&self.settings.search_engine)
                ),
                url: q.to_string(),
                tab_id: None,
                workspace_name: None,
            });
        }

        out
    }

    fn resolve_omnibox_input(&self, raw: &str) -> String {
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
        if looks_like_url(trimmed) {
            return format!("https://{}", trimmed);
        }
        let encoded = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect::<String>();
        match self.settings.search_engine.as_str() {
            "duckduckgo" => format!("https://duckduckgo.com/?q={}", encoded),
            "bing" => format!("https://www.bing.com/search?q={}", encoded),
            "brave" => format!("https://search.brave.com/search?q={}", encoded),
            "startpage" => format!("https://www.startpage.com/do/search?q={}", encoded),
            _ => format!("https://www.google.com/search?q={}", encoded),
        }
    }

    fn refresh_extensions_cache(&mut self) {
        self.extensions_cache = self
            .extensions_runtime
            .iter()
            .map(|rt| {
                build_extension_info(
                    rt.id.clone(),
                    rt.wv_name.clone(),
                    rt.enabled,
                    self.extensions_meta.get(&rt.id),
                )
            })
            .collect();
    }

    fn build_state_snapshot(&self, include_auxiliary: bool) -> BrowserStateSnapshot {
        let ab = self.adblock.read().unwrap();
        let tabs: Vec<TabSummary> = self
            .tabs
            .iter()
            .map(|t| TabSummary {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
                display_url: t.url.clone(),
                host: extract_host(&t.url),
                favicon_url: t.favicon_url.clone(),
                is_loading: t.is_loading,
                can_go_back: t.can_go_back,
                can_go_forward: t.can_go_forward,
                is_pinned: t.is_pinned,
                is_muted: t.is_muted,
                is_playing_audio: t.is_playing_audio,
                is_sleeping: t.is_sleeping,
                is_private: t.is_private,
                zoom_factor: t.zoom_factor,
                blocked_count: ab.tab_blocked_count(t.id),
                workspace_id: t.workspace_id.clone(),
                in_miniplayer: self.miniplayer_tab_id == Some(t.id),
            })
            .collect();

        let media_sessions = self.collect_media_sessions();

        let (
            active_host,
            current_is_bookmarked,
            current_site_whitelisted,
            active_site_permissions,
            bookmarks,
            extensions,
            downloads,
            favicon_cache,
        ) = if include_auxiliary {
            let active_url = self
                .tabs
                .iter()
                .find(|t| t.id == self.active_tab_id)
                .map(|t| t.url.as_str())
                .unwrap_or("");
            let host = extract_host(active_url);
            let origin = url_origin(active_url);
            let bookmarked = !active_url.is_empty()
                && self.bookmarks_cache.iter().any(|b| b.url == active_url);
            let whitelisted = ab.is_host_whitelisted(&host);
            let perms = self.storage.get_site_permissions_for_origin(&origin);
            (
                host,
                bookmarked,
                whitelisted,
                perms,
                self.bookmarks_cache.clone(),
                self.extensions_cache.clone(),
                self.downloads.clone(),
                self.favicon_cache.clone(),
            )
        } else {
            (
                String::new(),
                false,
                false,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                HashMap::new(),
            )
        };
        let _ = active_host;
        let split = self.active_split_pair();

        BrowserStateSnapshot {
            tabs,
            active_tab_id: self.active_tab_id,
            settings: self.settings.clone(),
            bookmarks,
            current_is_bookmarked,
            extensions,
            downloads,
            adblock_enabled: ab.is_enabled(),
            current_site_whitelisted,
            total_blocked_count: ab.total_blocked_count(),
            find_bar_open: self.find_bar_open,
            is_maximized: self.window.is_maximized(),
            sidebar_floating: self.sidebar_hover_open,
            chrome_floating: self.top_chrome_hover_open,
            workspaces: self.workspaces.clone(),
            active_workspace_id: self.active_workspace_id.clone(),
            split_left_id: split.map(|(l, _)| l),
            split_right_id: split.map(|(_, r)| r),
            is_split_active: split.is_some(),
            active_site_permissions,
            media_sessions,
            miniplayer_tab_id: self.miniplayer_tab_id,
            side_panel_open: self.side_panel_open,
            side_panel_url: self.side_panel_url.clone(),
            web_panels: self.web_panels.clone(),
            favicon_cache,
        }
    }

    fn collect_media_sessions(&self) -> Vec<MediaSessionInfo> {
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

    fn query_tab_media(&self, tab_id: u64) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
            if t.is_sleeping || t.url.starts_with("ferox://") {
                return;
            }
            if let Some(wv) = &t.webview {
                execute_media_script(
                    wv,
                    MEDIA_SNAPSHOT_SCRIPT,
                    tab_id,
                    self.tx.clone(),
                    self.window.hwnd_main,
                );
            }
        }
    }

    fn poll_media_states(&self) {
        let popup_open = self.popup_kind.as_deref() == Some("media");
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

    fn sync_media_poll_timer(&self) {
        let any_playing = self.tabs.iter().any(|t| {
            !t.is_sleeping
                && (t.is_playing_audio || t.media_snapshot.as_ref().is_some_and(|s| s.is_playing))
        });
        if self.miniplayer_tab_id.is_some()
            || self.popup_kind.as_deref() == Some("media")
            || any_playing
        {
            self.window.start_media_poll_timer();
        } else {
            self.window.stop_media_poll_timer();
        }
    }

    fn open_media_controls_popup(&mut self) {
        let (cw, _) = self.window.client_size();
        let scale = self.window.dpi_scale();
        let client_w_css = (cw as f64) / scale;
        let anchor_x = (client_w_css - 420.0).max(12.0);
        let anchor_y = self.window.top_inset_css() + self.full_chrome_height_css() + 2.0;
        self.open_ui_popup("media", anchor_x, anchor_y, 380.0, 280.0);
    }

    fn handle_media_control(&mut self, tab_id: u64, action: &str, value: f64) {
        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        if action == "toggle_mute" {
            let next_muted = !self.tabs[pos].is_muted;
            self.tabs[pos].is_muted = next_muted;
            if let Some(wv) = &self.tabs[pos].webview {
                unsafe {
                    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                        let _ = w8.SetIsMuted(next_muted);
                    }
                }
            }
            if let Some(snap) = self.tabs[pos].media_snapshot.as_mut() {
                snap.is_muted = next_muted;
            }
        } else if action == "set_volume" {
            let next_muted = value <= 0.001;
            self.tabs[pos].is_muted = next_muted;
            if let Some(wv) = &self.tabs[pos].webview {
                unsafe {
                    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                        let _ = w8.SetIsMuted(next_muted);
                    }
                }
            }
        }
        if let Some(wv) = &self.tabs[pos].webview {
            let script = build_media_action_script(action, value);
            execute_media_script(wv, &script, tab_id, self.tx.clone(), self.window.hwnd_main);
        }
        self.sync_media_poll_timer();
        self.mark_ui_dirty(true, true);
    }

    fn enter_miniplayer(&mut self, tab_id: u64) {
        if let Some(prev_id) = self.miniplayer_tab_id {
            if prev_id == tab_id {
                return;
            }
            self.exit_miniplayer(false, false);
        }

        let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        if self.tabs[pos].url.starts_with("ferox://") {
            let msg = if self.settings.language == "en" {
                "Miniplayer works on web tabs with video"
            } else {
                "Miniplayer chỉ hỗ trợ tab web có video"
            };
            self.send_toast(msg, "info");
            return;
        }
        if self.tabs[pos].is_sleeping || self.tabs[pos].controller.is_none() {
            self.wake_tab(tab_id);
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        tab.last_active = Instant::now();
        if let Some(wv) = &tab.webview {
            if tab.is_suspended {
                resume_webview(wv);
                tab.is_suspended = false;
            }
            set_memory_target_low(wv, false);
        }

        if let Some(prev) = self.miniplayer_popup_ctrl.take() {
            unsafe {
                let _ = prev.Close();
            }
        }
        self.miniplayer_popup_wv = None;
        self.miniplayer_reparented = false;
        self.miniplayer_auto_opened = false;

        self.miniplayer_nonce_seq = self.miniplayer_nonce_seq.wrapping_add(1).max(1);
        let nonce = self.miniplayer_nonce_seq;
        self.miniplayer_nonce = nonce;
        *self.miniplayer_pending.lock().unwrap() = Some((tab_id, nonce));

        let (_cw, _ch, is_pinned) = self.window.show_miniplayer();
        let lang_en = self.settings.language == "en";

        self.miniplayer_tab_id = Some(tab_id);
        self.sync_miniplayer_tab_hosting();

        if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
            if let Some(wv) = &tab.webview {
                let script = build_enter_miniplayer_script(nonce, is_pinned, lang_en);
                execute_media_script(wv, &script, tab_id, self.tx.clone(), self.window.hwnd_main);
            }
        }

        self.update_layout();
        self.sync_media_poll_timer();
        self.mark_ui_dirty(true, true);
        self.push_popup_state_update();
    }

    fn exit_miniplayer(&mut self, pause: bool, focus_tab: bool) {
        let Some(tab_id) = self.miniplayer_tab_id.take() else {
            return;
        };
        self.miniplayer_nonce = 0;
        *self.miniplayer_pending.lock().unwrap() = None;
        self.miniplayer_reparented = false;
        self.miniplayer_auto_opened = false;
        let popup_ctrl = self.miniplayer_popup_ctrl.take();
        self.miniplayer_popup_wv = None;

        self.window.hide_miniplayer();

        let visible = if let Some((l, r)) = self.active_split_pair() {
            tab_id == l || tab_id == r
        } else {
            tab_id == self.active_tab_id
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let Some(ctrl) = &tab.controller {
                set_controller_parent(ctrl, self.window.hwnd_content);
                set_controller_visible(ctrl, visible);
            }
            if let Some(wv) = &tab.webview {
                if pause {
                    let pause_script = build_media_action_script("pause", 0.0);
                    execute_script(wv, &pause_script);
                    tab.is_playing_audio = false;
                    if let Some(snap) = tab.media_snapshot.as_mut() {
                        snap.is_playing = false;
                    }
                }
                execute_media_exit_script_and_close(
                    wv,
                    MEDIA_EXIT_MINIPLAYER_SCRIPT,
                    tab_id,
                    self.tx.clone(),
                    self.window.hwnd_main,
                    popup_ctrl,
                );
            } else if let Some(ctrl) = popup_ctrl {
                unsafe {
                    let _ = ctrl.Close();
                }
            }
        } else if let Some(ctrl) = popup_ctrl {
            unsafe {
                let _ = ctrl.Close();
            }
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
        self.mark_ui_dirty(true, true);
        self.push_popup_state_update();
    }

    fn toggle_miniplayer(&mut self, explicit_tab_id: Option<u64>) {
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
                    .find(|t| !t.url.starts_with("ferox://") && !t.is_sleeping)
                    .map(|t| t.id)
            });

        if let Some(tid) = target {
            self.enter_miniplayer(tid);
        } else {
            let msg = if self.settings.language == "en" {
                "No video tab found for Miniplayer"
            } else {
                "Không có tab video nào để mở Miniplayer"
            };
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

    fn open_floating_sidebar(&mut self) {
        if !self.settings.sidebar_collapsed || self.window.is_fullscreen() {
            return;
        }
        self.sidebar_leave_since = None;
        if let Some(anim) = self.sidebar_anim {
            if anim.kind == SidebarAnimKind::FloatingOpen {
                return;
            }
        } else if self.sidebar_hover_open && self.sidebar_progress >= 0.999 {
            return;
        }

        let from = self.sidebar_progress.clamp(0.0, 1.0);
        let duration_ms = (240.0 * (1.0 - from)).max(85.0);
        set_controller_parent(&self.sidebar_ctrl, self.window.hwnd_sidebar_float);
        set_controller_visible(&self.sidebar_ctrl, true);

        self.sidebar_hover_open = true;
        self.sidebar_anim = Some(SidebarAnim {
            kind: SidebarAnimKind::FloatingOpen,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 1.0,
        });
        self.window.start_sidebar_hover_timer();
        self.window.start_sidebar_anim_timer();
        if self.sidebar_pending_while_hidden {
            self.sidebar_state_dirty = true;
        }
        self.mark_ui_dirty(true, true);
        self.flush_ui_updates();
        self.step_sidebar_animation();
    }

    fn start_closing_floating_sidebar(&mut self) {
        if let Some(anim) = self.sidebar_anim {
            if anim.kind == SidebarAnimKind::FloatingClose {
                return;
            }
        } else if !self.sidebar_hover_open {
            return;
        }

        let from = self.sidebar_progress.clamp(0.0, 1.0);
        let duration_ms = (170.0 * from).max(70.0);
        self.sidebar_anim = Some(SidebarAnim {
            kind: SidebarAnimKind::FloatingClose,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 0.0,
        });
        self.window.start_sidebar_anim_timer();
        self.step_sidebar_animation();
    }

    fn hide_floating_sidebar_immediately(&mut self) {
        self.window.stop_sidebar_anim_timer();
        self.window.stop_sidebar_hover_timer();
        self.window.hide_floating_sidebar();
        self.sidebar_anim = None;
        self.sidebar_hover_open = false;
        self.sidebar_leave_since = None;
        self.sidebar_progress = if self.settings.sidebar_collapsed { 0.0 } else { 1.0 };
        if self.settings.sidebar_collapsed {
            self.prewarm_floating_sidebar();
        }
        self.mark_ui_dirty(true, true);
    }

    fn poll_floating_sidebar_hover(&mut self) {
        if !self.sidebar_hover_open {
            self.window.stop_sidebar_hover_timer();
            return;
        }
        let ctx_open = self
            .popup_kind
            .as_deref()
            .map(|k| k.starts_with("tabctx:") || k == "workspaces")
            .unwrap_or(false);
        let in_target = ctx_open
            || self.window.is_cursor_in_floating_sidebar_target(
                self.floating_top_css(),
                FLOATING_SIDEBAR_BOTTOM_CSS,
                232.0,
                16,
            );
        if in_target {
            self.sidebar_leave_since = None;
            if let Some(anim) = self.sidebar_anim {
                if anim.kind == SidebarAnimKind::FloatingClose {
                    self.open_floating_sidebar();
                }
            }
            return;
        }
        match self.sidebar_leave_since {
            None => {
                self.sidebar_leave_since = Some(Instant::now());
            }
            Some(since) if since.elapsed().as_millis() >= 140 => {
                self.start_closing_floating_sidebar();
            }
            _ => {}
        }
    }

    fn step_sidebar_animation(&mut self) {
        let Some(anim) = self.sidebar_anim else {
            self.window.stop_sidebar_anim_timer();
            return;
        };

        let raw_t = (anim.started_at.elapsed().as_secs_f64() * 1000.0 / anim.duration_ms).clamp(0.0, 1.0);
        let eased = match anim.kind {
            SidebarAnimKind::FloatingOpen | SidebarAnimKind::DockedOpen => {
                1.0 - (1.0 - raw_t).powi(4)
            }
            SidebarAnimKind::FloatingClose | SidebarAnimKind::DockedClose => {
                1.0 - (1.0 - raw_t).powi(3)
            }
        };
        let p = (anim.from_progress + (anim.to_progress - anim.from_progress) * eased).clamp(0.0, 1.0);
        self.sidebar_progress = p;

        match anim.kind {
            SidebarAnimKind::FloatingOpen
            | SidebarAnimKind::FloatingClose
            | SidebarAnimKind::DockedClose => {
                let top_css = self.floating_top_css();
                let (_, _, full_w, _) = self.window.floating_sidebar_metrics(
                    top_css,
                    FLOATING_SIDEBAR_BOTTOM_CSS,
                    232.0,
                );
                let vis_w = (full_w as f64 * p).round() as i32;
                if vis_w <= 0 {
                    self.window.hide_floating_sidebar();
                } else {
                    let float_h = self.window.position_floating_sidebar(
                        top_css,
                        FLOATING_SIDEBAR_BOTTOM_CSS,
                        vis_w,
                    );
                    set_controller_bounds_rect(&self.sidebar_ctrl, vis_w - full_w, 0, vis_w, float_h);
                }
            }
            SidebarAnimKind::DockedOpen => {
                let (w, _) = self.window.client_size();
                let scale = self.window.dpi_scale();
                let full_w = ((232.0 * scale).round() as i32).min((w - 200).max(0));
                let vis_w = (full_w as f64 * p).round().max(1.0) as i32;
                let (_, content_h) = self.window.position_docked_slide(
                    self.docked_chrome_height_css(),
                    self.settings.auto_hide_top_bar,
                    vis_w,
                );
                if full_w > 0 {
                    set_controller_bounds_rect(
                        &self.sidebar_ctrl,
                        vis_w - full_w,
                        0,
                        vis_w,
                        content_h.max(1),
                    );
                }
            }
        }

        if raw_t >= 1.0 {
            self.window.stop_sidebar_anim_timer();
            self.sidebar_anim = None;
            match anim.kind {
                SidebarAnimKind::FloatingClose | SidebarAnimKind::DockedClose => {
                    self.window.stop_sidebar_hover_timer();
                    self.window.hide_floating_sidebar();
                    self.sidebar_hover_open = false;
                    self.sidebar_leave_since = None;
                    self.sidebar_progress = 0.0;
                    self.update_layout();
                    self.mark_ui_dirty(true, true);
                }
                SidebarAnimKind::DockedOpen => {
                    self.sidebar_progress = 1.0;
                    self.update_layout();
                    self.mark_ui_dirty(true, true);
                }
                SidebarAnimKind::FloatingOpen => {
                    self.sidebar_progress = 1.0;
                }
            }
        }
    }

    fn toggle_sidebar(&mut self) {
        self.window.stop_sidebar_anim_timer();
        self.window.stop_sidebar_hover_timer();
        self.sidebar_anim = None;
        self.sidebar_leave_since = None;

        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        let _ = self.storage.save_settings(&self.settings);

        if self.settings.sidebar_collapsed {
            self.sidebar_hover_open = true;
            self.sidebar_progress = 1.0;
            self.sidebar_anim = Some(SidebarAnim {
                kind: SidebarAnimKind::DockedClose,
                started_at: Instant::now(),
                duration_ms: 190.0,
                from_progress: 1.0,
                to_progress: 0.0,
            });
            self.update_layout();
            set_controller_parent(&self.sidebar_ctrl, self.window.hwnd_sidebar_float);
            set_controller_visible(&self.sidebar_ctrl, true);
            self.window.start_sidebar_anim_timer();
            self.mark_ui_dirty(true, true);
            self.flush_ui_updates();
            self.step_sidebar_animation();
        } else {
            let was_floating_open = self.sidebar_hover_open && self.sidebar_progress >= 0.85;
            self.window.hide_floating_sidebar();
            self.sidebar_hover_open = false;
            set_controller_parent(&self.sidebar_ctrl, self.window.hwnd_sidebar);
            set_controller_visible(&self.sidebar_ctrl, true);
            if self.sidebar_pending_while_hidden {
                self.sidebar_state_dirty = true;
            }

            if was_floating_open {
                self.sidebar_progress = 1.0;
                self.update_layout();
                self.mark_ui_dirty(true, true);
                self.flush_ui_updates();
            } else {
                let from = self.sidebar_progress.clamp(0.0, 1.0);
                self.sidebar_anim = Some(SidebarAnim {
                    kind: SidebarAnimKind::DockedOpen,
                    started_at: Instant::now(),
                    duration_ms: (220.0 * (1.0 - from)).max(90.0),
                    from_progress: from,
                    to_progress: 1.0,
                });
                self.window.start_sidebar_anim_timer();
                self.mark_ui_dirty(true, true);
                self.flush_ui_updates();
                self.step_sidebar_animation();
            }
        }
    }

    fn open_floating_top_chrome(&mut self, activate: bool) {
        if !self.settings.auto_hide_top_bar || self.window.is_fullscreen() {
            return;
        }
        self.top_chrome_leave_since = None;
        if let Some(anim) = self.top_chrome_anim {
            if anim.kind == TopChromeAnimKind::Open {
                return;
            }
        } else if self.top_chrome_hover_open && self.top_chrome_progress >= 0.999 {
            return;
        }

        let from = self.top_chrome_progress.clamp(0.0, 1.0);
        let duration_ms = (200.0 * (1.0 - from)).max(75.0);
        set_controller_parent(&self.chrome_ctrl, self.window.hwnd_chrome_float);
        set_controller_visible(&self.chrome_ctrl, true);

        self.top_chrome_hover_open = true;
        self.top_chrome_anim = Some(TopChromeAnim {
            kind: TopChromeAnimKind::Open,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 1.0,
        });
        self.window.start_top_chrome_hover_timer();
        self.window.start_top_chrome_anim_timer();
        if self.chrome_pending_while_hidden {
            self.chrome_state_dirty = true;
        }
        self.mark_ui_dirty(true, false);
        self.flush_ui_updates();
        self.step_top_chrome_animation_with_activate(activate);
    }

    fn start_closing_floating_top_chrome(&mut self) {
        if let Some(anim) = self.top_chrome_anim {
            if anim.kind == TopChromeAnimKind::Close {
                return;
            }
        } else if !self.top_chrome_hover_open {
            return;
        }

        let from = self.top_chrome_progress.clamp(0.0, 1.0);
        let duration_ms = (155.0 * from).max(65.0);
        self.top_chrome_anim = Some(TopChromeAnim {
            kind: TopChromeAnimKind::Close,
            started_at: Instant::now(),
            duration_ms,
            from_progress: from,
            to_progress: 0.0,
        });
        self.window.start_top_chrome_anim_timer();
        self.step_top_chrome_animation();
    }

    fn hide_floating_top_chrome_immediately(&mut self) {
        self.window.stop_top_chrome_anim_timer();
        self.window.stop_top_chrome_hover_timer();
        self.window.hide_floating_top_chrome();
        self.top_chrome_anim = None;
        self.top_chrome_hover_open = false;
        self.top_chrome_leave_since = None;
        self.chrome_input_focused = false;
        self.top_chrome_progress = if self.settings.auto_hide_top_bar { 0.0 } else { 1.0 };
        if self.settings.auto_hide_top_bar {
            self.prewarm_floating_top_chrome();
        }
        self.mark_ui_dirty(true, false);
    }

    fn poll_floating_top_chrome_hover(&mut self) {
        if !self.top_chrome_hover_open {
            self.window.stop_top_chrome_hover_timer();
            return;
        }
        let keep_open = self.chrome_input_focused
            || self.find_bar_open
            || self.popup_kind.is_some()
            || self.popup_is_extension
            || self
                .window
                .is_cursor_in_floating_top_chrome_target(self.full_chrome_height_css(), 16);
        if keep_open {
            self.top_chrome_leave_since = None;
            if let Some(anim) = self.top_chrome_anim {
                if anim.kind == TopChromeAnimKind::Close {
                    self.open_floating_top_chrome(false);
                }
            }
            return;
        }
        match self.top_chrome_leave_since {
            None => {
                self.top_chrome_leave_since = Some(Instant::now());
            }
            Some(since) if since.elapsed().as_millis() >= 180 => {
                self.start_closing_floating_top_chrome();
            }
            _ => {}
        }
    }

    fn step_top_chrome_animation(&mut self) {
        self.step_top_chrome_animation_with_activate(false);
    }

    fn step_top_chrome_animation_with_activate(&mut self, activate: bool) {
        let Some(anim) = self.top_chrome_anim else {
            self.window.stop_top_chrome_anim_timer();
            return;
        };
        let raw_t = (anim.started_at.elapsed().as_secs_f64() * 1000.0 / anim.duration_ms).clamp(0.0, 1.0);
        let eased = match anim.kind {
            TopChromeAnimKind::Open => 1.0 - (1.0 - raw_t).powi(4),
            TopChromeAnimKind::Close => 1.0 - (1.0 - raw_t).powi(3),
        };
        let p = (anim.from_progress + (anim.to_progress - anim.from_progress) * eased).clamp(0.0, 1.0);
        self.top_chrome_progress = p;

        let full_css = self.full_chrome_height_css();
        let (_, _, w, full_h) = self.window.floating_top_chrome_metrics(full_css);
        let vis_h = (full_h as f64 * p).round() as i32;
        if vis_h <= 0 {
            self.window.hide_floating_top_chrome();
        } else {
            self.window
                .position_floating_top_chrome(full_css, vis_h, activate);
            set_controller_bounds_rect(&self.chrome_ctrl, 0, vis_h - full_h, w, vis_h);
        }

        if raw_t >= 1.0 {
            self.window.stop_top_chrome_anim_timer();
            self.top_chrome_anim = None;
            match anim.kind {
                TopChromeAnimKind::Close => {
                    self.window.stop_top_chrome_hover_timer();
                    self.window.hide_floating_top_chrome();
                    self.top_chrome_hover_open = false;
                    self.top_chrome_leave_since = None;
                    self.top_chrome_progress = 0.0;
                    self.update_layout();
                    self.mark_ui_dirty(true, false);
                }
                TopChromeAnimKind::Open => {
                    self.top_chrome_progress = 1.0;
                }
            }
        }
    }

    fn toggle_auto_hide_top_bar(&mut self) {
        self.window.stop_top_chrome_anim_timer();
        self.window.stop_top_chrome_hover_timer();
        self.window.hide_floating_top_chrome();
        self.top_chrome_anim = None;
        self.top_chrome_hover_open = false;
        self.top_chrome_leave_since = None;
        self.chrome_input_focused = false;

        self.settings.auto_hide_top_bar = !self.settings.auto_hide_top_bar;
        let _ = self.storage.save_settings(&self.settings);
        self.top_chrome_progress = if self.settings.auto_hide_top_bar { 0.0 } else { 1.0 };

        if !self.settings.auto_hide_top_bar {
            set_controller_parent(&self.chrome_ctrl, self.window.hwnd_chrome);
            set_controller_visible(&self.chrome_ctrl, true);
        }
        self.update_layout();
        if self.settings.auto_hide_top_bar {
            self.chrome_pending_while_hidden = true;
        } else {
            self.chrome_state_dirty = true;
        }
        self.mark_ui_dirty(!self.settings.auto_hide_top_bar, true);
        self.flush_ui_updates();
        self.refresh_open_internal_pages("settings");
    }

    fn mark_ui_dirty(&mut self, chrome: bool, sidebar: bool) {
        if chrome {
            self.chrome_state_dirty = true;
        }
        if sidebar {
            self.sidebar_state_dirty = true;
        }
    }

    fn compute_sidebar_sig(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let feed = |hash: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *hash ^= b as u64;
                *hash = hash.wrapping_mul(0x100000001b3);
            }
            *hash ^= 0xff;
            *hash = hash.wrapping_mul(0x100000001b3);
        };
        feed(&mut h, self.settings.theme.as_bytes());
        feed(&mut h, self.settings.language.as_bytes());
        feed(&mut h, &[self.sidebar_hover_open as u8]);
        feed(&mut h, &self.active_tab_id.to_le_bytes());
        feed(&mut h, self.active_workspace_id.as_bytes());
        if let Some((l, r)) = self.active_split_pair() {
            feed(&mut h, &l.to_le_bytes());
            feed(&mut h, &r.to_le_bytes());
        }
        for ws in &self.workspaces {
            feed(&mut h, ws.id.as_bytes());
            feed(&mut h, ws.name.as_bytes());
            feed(&mut h, ws.icon.as_bytes());
            feed(&mut h, ws.color.as_bytes());
        }
        for tab in &self.tabs {
            feed(&mut h, &tab.id.to_le_bytes());
            let in_mp = self.miniplayer_tab_id == Some(tab.id);
            let flags = (tab.is_pinned as u8)
                | ((tab.is_sleeping as u8) << 1)
                | ((tab.is_private as u8) << 2)
                | ((tab.is_loading as u8) << 3)
                | ((tab.is_muted as u8) << 4)
                | ((tab.is_playing_audio as u8) << 5)
                | ((in_mp as u8) << 6);
            feed(&mut h, &[flags]);
            feed(&mut h, tab.workspace_id.as_bytes());
            feed(&mut h, tab.favicon_url.as_bytes());
            feed(&mut h, tab.title.as_bytes());
            feed(&mut h, tab.url.as_bytes());
            if let Some(ref snap) = tab.media_snapshot {
                feed(&mut h, &[1, snap.has_video as u8, snap.is_playing as u8, snap.is_muted as u8]);
                feed(&mut h, &(snap.current_time as u32).to_le_bytes());
                feed(&mut h, &(snap.duration as u32).to_le_bytes());
                feed(&mut h, &((snap.volume * 100.0).round() as u8).to_le_bytes());
                feed(&mut h, &((snap.playback_rate * 100.0).round() as u16).to_le_bytes());
                feed(&mut h, snap.title.as_bytes());
            } else {
                feed(&mut h, &[0]);
            }
        }
        h
    }

    pub fn flush_ui_updates(&mut self) {
        if self.chrome_state_dirty {
            self.chrome_state_dirty = false;
            if self.settings.auto_hide_top_bar
                && !self.top_chrome_hover_open
                && self.top_chrome_anim.is_none()
            {
                self.chrome_pending_while_hidden = true;
            } else {
                let snapshot = self.build_state_snapshot(true);
                let ev = HostEvent::StateUpdate(snapshot);
                if let Ok(json) = serde_json::to_string(&ev) {
                    post_json(&self.chrome_wv, &json);
                }
                self.chrome_pending_while_hidden = false;
            }
        }
        if self.sidebar_state_dirty {
            self.sidebar_state_dirty = false;
            if self.settings.sidebar_collapsed
                && !self.sidebar_hover_open
                && self.sidebar_anim.is_none()
            {
                self.sidebar_pending_while_hidden = true;
                return;
            }
            let sig = self.compute_sidebar_sig();
            if sig != self.last_sidebar_sig {
                let snapshot = self.build_state_snapshot(false);
                let ev = HostEvent::StateUpdate(snapshot);
                if let Ok(json) = serde_json::to_string(&ev) {
                    post_json(&self.sidebar_wv, &json);
                }
                self.last_sidebar_sig = sig;
            }
            self.sidebar_pending_while_hidden = false;
        }
    }

    fn spawn_adblock_rebuild(&mut self) {
        self.adblock_rebuild_gen = self.adblock_rebuild_gen.wrapping_add(1);
        let generation = self.adblock_rebuild_gen;
        let inputs = self.adblock.read().unwrap().prepare_rebuild_inputs();
        let etx = self.engine_tx.clone();
        let hwnd_raw = self.window.hwnd_main.0 as isize;
        std::thread::spawn(move || {
            let compiled = compile_engine_off_thread(inputs);
            let _ = etx.send((generation, compiled));
            unsafe {
                let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    crate::window::WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
        });
    }

    fn send_chrome_event(&self, ev: &HostEvent) {
        if let Ok(json) = serde_json::to_string(ev) {
            post_json(&self.chrome_wv, &json);
        }
    }

    fn send_toast(&self, message: &str, level: &str) {
        self.send_chrome_event(&HostEvent::Toast {
            message: message.to_string(),
            level: level.to_string(),
        });
    }

    fn push_internal_page_data(&self, tab_id: u64, page: &str) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let Some(wv) = &tab.webview else { return };

        let active_host = extract_host(&tab.url);
        let ev = HostEvent::PageData {
            page: page.to_string(),
            settings: self.settings.clone(),
            adblock: if page == "adblock" || page == "newtab" {
                Some(self.adblock.read().unwrap().snapshot(tab_id, &active_host))
            } else {
                None
            },
            extensions: if page == "extensions" {
                Some(self.extensions_cache.clone())
            } else {
                None
            },
            history: if page == "history" {
                Some(self.storage.list_history(250))
            } else {
                None
            },
            bookmarks: if page == "bookmarks" || page == "newtab" {
                Some(self.bookmarks_cache.clone())
            } else {
                None
            },
            downloads: if page == "downloads" {
                Some(self.downloads.clone())
            } else {
                None
            },
            is_default_browser_registered: if page == "settings" {
                Some(crate::os_integration::is_registered_browser())
            } else {
                None
            },
            detected_browsers: if page == "bookmarks" || page == "history" || page == "settings" {
                Some(
                    detect_installed_browsers()
                        .into_iter()
                        .map(|b| crate::ipc::DetectedBrowserInfo {
                            id: b.id,
                            name: b.name,
                            browser_name: b.browser_name,
                            profile_name: b.profile_name,
                            engine: match b.kind {
                                BrowserEngineKind::Chromium => "Chromium".to_string(),
                                BrowserEngineKind::Gecko => "Gecko".to_string(),
                            },
                            detected_via: b.detected_via,
                            exe_path: b.exe_path,
                            profile_dir: b.profile_dir,
                            has_bookmarks: b.bookmarks_path.is_some(),
                            has_history: b.history_path.is_some(),
                            bookmarks_path: b.bookmarks_path,
                            bookmarks_size: b.bookmarks_size,
                            history_path: b.history_path,
                            history_size: b.history_size,
                        })
                        .collect(),
                )
            } else {
                None
            },
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            update_status: if page == "settings" {
                Some(self.update_status.clone())
            } else {
                None
            },
            favicon_cache: if page == "newtab" || page == "bookmarks" || page == "history" {
                Some(self.favicon_cache.clone())
            } else {
                None
            },
        };
        if let Ok(json) = serde_json::to_string(&ev) {
            post_json(wv, &json);
        }
    }

    fn import_browser_data(
        &mut self,
        browser_id: &str,
        want_bookmarks: bool,
        want_history: bool,
        permission_granted: bool,
    ) {
        if !permission_granted {
            self.send_toast("Chưa được cấp quyền đọc dữ liệu trình duyệt nguồn", "error");
            return;
        }
        if !want_bookmarks && !want_history {
            return;
        }
        let detected = detect_installed_browsers();
        let Some(browser) = detected.into_iter().find(|x| x.id == browser_id) else {
            self.send_toast("Không tìm thấy hồ sơ trình duyệt đã chọn", "error");
            return;
        };
        match import_from_detected_browser(&browser, want_bookmarks, want_history) {
            Ok((bms, hist)) => {
                let added_bm = if want_bookmarks {
                    self.storage.import_bookmarks_batch(&bms).unwrap_or(0)
                } else {
                    0
                };
                let added_hist = if want_history {
                    self.storage.import_history_batch(&hist).unwrap_or(0)
                } else {
                    0
                };
                if want_bookmarks {
                    self.refresh_bookmarks_cache();
                    self.mark_ui_dirty(true, false);
                    self.refresh_open_internal_pages("bookmarks");
                }
                if want_history {
                    self.refresh_open_internal_pages("history");
                }
                let msg = match (want_bookmarks, want_history) {
                    (true, true) => format!(
                        "Đã nhập {} dấu trang mới và {} mục lịch sử từ {}",
                        added_bm, added_hist, browser.name
                    ),
                    (true, false) => format!(
                        "Đã nhập {} dấu trang mới từ {} (tổng {})",
                        added_bm,
                        browser.name,
                        bms.len()
                    ),
                    (false, true) => format!(
                        "Đã nhập {} mục lịch sử từ {}",
                        added_hist, browser.name
                    ),
                    (false, false) => unreachable!(),
                };
                self.send_toast(&msg, "success");
            }
            Err(err) => self.send_toast(&err, "error"),
        }
    }

    fn refresh_open_internal_pages(&self, page: &str) {
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| internal_page_name(&t.url).as_deref() == Some(page))
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.push_internal_page_data(id, page);
        }
    }

    fn start_filter_list_update(&mut self) {
        let targets = {
            let mut ab = self.adblock.write().unwrap();
            if ab.is_updating {
                return;
            }
            ab.is_updating = true;
            ab.enabled_list_targets()
        };
        self.refresh_open_internal_pages("adblock");

        let ftx = self.filter_tx.clone();
        let hwnd_raw = self.window.hwnd_main.0 as isize;
        std::thread::spawn(move || {
            let results = download_filter_lists(targets);
            let _ = ftx.send(results);
            unsafe {
                let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    crate::window::WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
        });
    }

    fn save_session(&mut self) {
        self.session_dirty = false;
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
            })
            .collect();
        let _ = self.storage.save_session_tabs(&session);
    }
}

pub fn to_display_url(raw: &str) -> String {
    let prefix = format!("https://{}/", VIRTUAL_HOST);
    if let Some(rest) = raw.strip_prefix(&prefix) {
        let page = rest.strip_suffix(".html").unwrap_or(rest);
        return format!("ferox://{}", page);
    }
    raw.to_string()
}

pub fn to_real_url(display_or_url: &str) -> String {
    if let Some(rest) = display_or_url.strip_prefix("ferox://") {
        let page = rest.trim_matches('/');
        let page = if page.is_empty() { "newtab" } else { page };
        let allowed = [
            "newtab",
            "adblock",
            "extensions",
            "history",
            "bookmarks",
            "downloads",
            "settings",
        ];
        let safe_page = if allowed.contains(&page) {
            page
        } else {
            "newtab"
        };
        return format!("https://{}/{}.html", VIRTUAL_HOST, safe_page);
    }
    display_or_url.to_string()
}

fn internal_page_name(display_url: &str) -> Option<String> {
    display_url
        .strip_prefix("ferox://")
        .map(|p| p.trim_matches('/').to_string())
        .filter(|p| !p.is_empty())
}

fn looks_like_url(input: &str) -> bool {
    if input.contains(' ') {
        return false;
    }
    if input.starts_with("localhost") || input.starts_with("127.0.0.1") {
        return true;
    }
    if let Ok(u) = Url::parse(&format!("https://{}", input)) {
        if let Some(host) = u.host_str() {
            return host.contains('.');
        }
    }
    false
}

fn search_engine_label(engine: &str) -> &'static str {
    match engine {
        "duckduckgo" => "DuckDuckGo",
        "bing" => "Bing",
        "brave" => "Brave Search",
        "startpage" => "Startpage",
        _ => "Google",
    }
}
