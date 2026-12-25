use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2BrowserExtension, ICoreWebView2Controller,
    ICoreWebView2Deferral, ICoreWebView2DownloadOperation, ICoreWebView2DownloadStartingEventArgs,
    ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2ScriptDialogOpeningEventArgs,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::adblock_engine::CompiledEngine;
use crate::media_bridge::RawMediaSnapshot;
use crate::updater::{UpdateReleaseInfo, VerifiedInstaller};

const WM_APP_EVENT: u32 = WM_APP + 1;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageContextAction {
    OpenLinkBgTab,
    OpenLinkPrivateTab,
    OpenLinkSidePanel,
    OpenImageNewTab,
    CopyCleanLink,
    GoToUrlNewTab,
    BookmarkPage,
    CopyPageCleanUrl,
    CopyPageMarkdown,
    ToggleReaderMode,
    CaptureScreenshot,
    DuplicateTab,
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
    WindowGeometryChanged,
    BrowserMouseNav {
        forward: bool,
    },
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
    NativeBrowserIdentityDetected(String),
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
        is_success: bool,
        error_status: i32,
        http_status: i32,
        /// See `should_show_network_error_page`.
        network_error: bool,
    },
    EngineProcessExited,
    TabProcessFailed {
        tab_id: u64,
        kind: String,
        code: String,
        url: String,
    },
    InternalSchemeRedirect {
        tab_id: u64,
        target_url: String,
    },
    ContextMenuSearch {
        query: String,
        from_tab_id: u64,
    },
    PageContextCommand {
        action: PageContextAction,
        url: String,
        tab_id: u64,
    },
    TriggerSystemPrint {
        tab_id: u64,
    },
    PermissionPromptRequested {
        tab_id: u64,
        origin: String,
        kind: String,
        args: ICoreWebView2PermissionRequestedEventArgs,
        deferral: ICoreWebView2Deferral,
    },
    ScriptDialogRequested {
        tab_id: u64,
        uri: String,
        kind: String,
        message: String,
        default_text: String,
        args: ICoreWebView2ScriptDialogOpeningEventArgs,
        deferral: ICoreWebView2Deferral,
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
    TabZoomChanged {
        tab_id: u64,
        zoom: f64,
    },
    OpenUrlInNewTab {
        url: String,
        from_tab_id: u64,
    },
    HtmlFullscreenChanged(bool),
    DownloadSavePromptRequested {
        is_private: bool,
        url: String,
        default_name: String,
        initial_dir: String,
        operation: ICoreWebView2DownloadOperation,
        args: ICoreWebView2DownloadStartingEventArgs,
        deferral: ICoreWebView2Deferral,
    },
    DownloadStarted {
        id: u64,
        url: String,
        save_path: String,
        total_bytes: i64,
        is_private: bool,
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
        compiled: Box<CompiledEngine>,
    },
    UpdateCheckCompleted(Result<UpdateReleaseInfo, String>),
    UpdateDownloadCompleted(Result<VerifiedInstaller, String>),
    WebstoreExtensionDownloaded(Result<PathBuf, String>),
    ExtensionUpdatesFound(Vec<crate::extensions::ExtensionUpdate>),
    ExtensionAdded(Result<(String, String, String), String>),
    ExtensionsRefreshed(Vec<ExtensionRuntime>),
    ExtensionRemoved(String),
    RequestRefreshExtensions,
    FindResult {
        query: String,
        found: bool,
        active_match: u32,
        total_matches: u32,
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
    },
    AuthPopupCreated {
        popup_id: u64,
        hwnd: HWND,
        controller: ICoreWebView2Controller,
    },
    AuthPopupResized {
        popup_id: u64,
        width: i32,
        height: i32,
    },
    AuthPopupClosed {
        popup_id: u64,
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
    PrewarmReady(Result<(ICoreWebView2Controller, ICoreWebView2), String>),
    TabControllerReady {
        tab_id: u64,
        gen: u64,
        result: Result<(ICoreWebView2Controller, ICoreWebView2), String>,
    },
    TabPrivacyScriptRegistered {
        tab_id: u64,
        script_id: String,
    },
    HttpsUpgradeRedirect {
        tab_id: u64,
        https_url: String,
    },
    SecurityWarningTriggered {
        tab_id: u64,
        kind: String,
        url: String,
        reason: String,
        issuer: String,
    },
    CertErrorDetected {
        tab_id: u64,
        url: String,
        error_status: String,
        issuer: String,
    },
    PopupBlocked {
        tab_id: u64,
        source_host: String,
        url: String,
    },
    ReaderModeState {
        tab_id: u64,
        active: bool,
    },
    PasswordCaptureCandidate {
        tab_id: u64,
        origin: String,
        username: String,
        password: String,
    },
    PasswordAutofillQuery {
        tab_id: u64,
        origin: String,
    },
    PasswordAutofillRequest {
        tab_id: u64,
        origin: String,
        id: i64,
        auto: bool,
    },
    OpenTabMiniplayer {
        tab_id: u64,
    },
    ClearPasswordClipboard(u64),
}

pub enum BgEvent {
    FilterListsDownloaded(Vec<(String, usize, i64)>),
    AdblockEngineCompiled {
        generation: u64,
        compiled: Box<CompiledEngine>,
    },
    UpdateCheckCompleted(Result<UpdateReleaseInfo, String>),
    UpdateDownloadCompleted(Result<VerifiedInstaller, String>),
    WebstoreExtensionDownloaded(Result<PathBuf, String>),
    ExtensionUpdatesFound(Vec<crate::extensions::ExtensionUpdate>),
    ClearPasswordClipboard(u64),
}

impl From<BgEvent> for AppEvent {
    fn from(ev: BgEvent) -> Self {
        match ev {
            BgEvent::FilterListsDownloaded(v) => Self::FilterListsDownloaded(v),
            BgEvent::AdblockEngineCompiled {
                generation,
                compiled,
            } => Self::AdblockEngineCompiled {
                generation,
                compiled,
            },
            BgEvent::UpdateCheckCompleted(res) => Self::UpdateCheckCompleted(res),
            BgEvent::UpdateDownloadCompleted(res) => Self::UpdateDownloadCompleted(res),
            BgEvent::WebstoreExtensionDownloaded(res) => Self::WebstoreExtensionDownloaded(res),
            BgEvent::ExtensionUpdatesFound(list) => Self::ExtensionUpdatesFound(list),
            BgEvent::ClearPasswordClipboard(seq) => Self::ClearPasswordClipboard(seq),
        }
    }
}

#[derive(Clone)]
pub struct BgEventSender {
    tx: Sender<BgEvent>,
    hwnd_main: Arc<AtomicIsize>,
}

impl BgEventSender {
    pub fn emit(&self, event: BgEvent) {
        let _ = self.tx.send(event);
        wake_hwnd_main(&self.hwnd_main);
    }
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<AppEvent>,
    hwnd_main: Arc<AtomicIsize>,
}

impl EventSender {
    pub fn new(tx: Sender<AppEvent>) -> Self {
        Self {
            tx,
            hwnd_main: Arc::new(AtomicIsize::new(0)),
        }
    }

    pub fn background_channel(&self) -> (BgEventSender, Receiver<BgEvent>) {
        let (bg_tx, bg_rx) = mpsc::channel();
        (
            BgEventSender {
                tx: bg_tx,
                hwnd_main: Arc::clone(&self.hwnd_main),
            },
            bg_rx,
        )
    }

    pub fn set_hwnd_main(&self, hwnd: HWND) {
        self.hwnd_main.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn emit(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        self.wake_only();
    }

    pub fn emit_no_wake(&self, event: AppEvent) {
        let _ = self.tx.send(event);
    }

    fn wake_only(&self) {
        wake_hwnd_main(&self.hwnd_main);
    }
}

fn wake_hwnd_main(hwnd_main: &AtomicIsize) {
    let raw = hwnd_main.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut _);
            let _ = PostMessageW(Some(hwnd), WM_APP_EVENT, Default::default(), Default::default());
        }
    }
}
