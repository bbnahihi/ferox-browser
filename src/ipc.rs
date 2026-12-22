use std::collections::HashMap;

use serde::{Deserialize, Serialize};

fn default_workspace_id() -> String {
    "default".to_string()
}

fn default_true() -> bool {
    true
}

fn default_accent_color() -> String {
    "cobalt".to_string()
}

fn default_doh_mode() -> String {
    "default".to_string()
}

fn default_doh_provider() -> String {
    "cloudflare".to_string()
}

fn default_tracking_prevention() -> String {
    "balanced".to_string()
}

fn default_anti_fingerprint() -> String {
    "standard".to_string()
}

fn default_newtab_wallpaper() -> String {
    "none".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    #[serde(default)]
    pub isolated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SitePermissionItem {
    pub kind: String,
    pub state: String, // "ask" | "allow" | "deny"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBrowserInfo {
    pub id: String,
    pub name: String,
    pub browser_name: String,
    pub profile_name: String,
    pub engine: String,
    pub detected_via: String,
    pub exe_path: Option<String>,
    pub profile_dir: String,
    pub has_bookmarks: bool,
    pub has_history: bool,
    pub bookmarks_path: Option<String>,
    pub bookmarks_size: u64,
    pub history_path: Option<String>,
    pub history_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSettings {
    pub language: String,          // "vi" | "en"
    pub theme: String,             // "dark" | "light"
    #[serde(default = "default_accent_color", alias = "accentColor")]
    pub accent_color: String,
    pub search_engine: String,     // "google" | "duckduckgo" | "bing" | "brave" | "startpage"
    pub home_url: String,          // default "ferox://newtab"
    pub restore_session: bool,     // restore open tabs on startup
    pub show_bookmarks_bar: bool,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub auto_hide_top_bar: bool,
    #[serde(default = "default_true")]
    pub block_cookie_banners: bool,
    #[serde(default = "default_true", alias = "autoCleanUrls")]
    pub auto_clean_urls: bool,
    #[serde(default = "default_workspace_id")]
    pub active_workspace_id: String,
    pub tab_sleep_minutes: u32,    // 0 = disabled, otherwise minutes before idle tab sleeps
    pub adblock_enabled: bool,
    pub block_trackers: bool,
    pub cosmetic_filtering: bool,
    pub auto_update_lists: bool,
    #[serde(default = "default_doh_mode")]
    pub doh_mode: String, // "off" | "default" | "increased" | "max"
    #[serde(default = "default_doh_provider")]
    pub doh_provider: String, // "cloudflare" | "quad9" | "nextdns" | "adguard" | "google" | "mullvad" | "custom"
    #[serde(default)]
    pub doh_custom_url: String,
    #[serde(default = "default_true")]
    pub https_only_mode: bool,
    #[serde(default = "default_true")]
    pub phishing_protection: bool,
    #[serde(default = "default_true")]
    pub download_guard_enabled: bool,
    #[serde(default = "default_true")]
    pub popup_blocker_enabled: bool,
    #[serde(default = "default_tracking_prevention")]
    pub tracking_prevention: String, // "off" | "basic" | "balanced" | "strict"
    #[serde(default = "default_true")]
    pub gpc_enabled: bool,
    #[serde(default = "default_anti_fingerprint")]
    pub anti_fingerprint: String, // "off" | "standard" | "strict"
    #[serde(default)]
    pub webrtc_ip_protection: bool,
    #[serde(default = "default_true")]
    pub autofill_enabled: bool,
    #[serde(default = "default_true")]
    pub password_autosave_enabled: bool,
    #[serde(default)]
    pub clear_on_exit: bool,
    #[serde(default)]
    pub pin_lock_on_startup: bool,
    #[serde(default = "default_true")]
    pub auto_update_app: bool,
    #[serde(default)]
    pub sync_folder_path: String,
    #[serde(default)]
    pub sync_auto_enabled: bool,
    #[serde(default)]
    pub last_sync_at: i64,
    #[serde(default)]
    pub auto_pip_on_tab_switch: bool,
    #[serde(default = "default_true")]
    pub hover_miniplayer_btn: bool,
    #[serde(default = "default_true")]
    pub miniplayer_pause_on_close: bool,
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_w: Option<i32>,
    #[serde(default)]
    pub window_h: Option<i32>,
    #[serde(default)]
    pub window_maximized: bool,
    #[serde(default)]
    pub download_dir: String,
    #[serde(default = "default_true")]
    pub ask_where_to_save: bool,
    #[serde(default)]
    pub custom_search_url: String,
    #[serde(default)]
    pub memory_limit_mb: u32,
    #[serde(default = "default_true")]
    pub show_memory_meter: bool,
    #[serde(default = "default_newtab_wallpaper")]
    pub newtab_wallpaper: String,
    #[serde(default)]
    pub newtab_wallpaper_file: String,
    #[serde(default)]
    pub newtab_wallpaper_rev: u64,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: "dark".to_string(),
            accent_color: default_accent_color(),
            search_engine: "google".to_string(),
            home_url: "ferox://newtab".to_string(),
            restore_session: true,
            show_bookmarks_bar: true,
            sidebar_collapsed: false,
            auto_hide_top_bar: true,
            block_cookie_banners: true,
            auto_clean_urls: true,
            active_workspace_id: default_workspace_id(),
            tab_sleep_minutes: 15,
            adblock_enabled: true,
            block_trackers: true,
            cosmetic_filtering: true,
            auto_update_lists: true,
            doh_mode: default_doh_mode(),
            doh_provider: default_doh_provider(),
            doh_custom_url: String::new(),
            https_only_mode: true,
            phishing_protection: true,
            download_guard_enabled: true,
            popup_blocker_enabled: true,
            tracking_prevention: default_tracking_prevention(),
            gpc_enabled: true,
            anti_fingerprint: default_anti_fingerprint(),
            webrtc_ip_protection: false,
            autofill_enabled: true,
            password_autosave_enabled: true,
            clear_on_exit: false,
            pin_lock_on_startup: false,
            auto_update_app: true,
            sync_folder_path: String::new(),
            sync_auto_enabled: false,
            last_sync_at: 0,
            auto_pip_on_tab_switch: false,
            hover_miniplayer_btn: true,
            miniplayer_pause_on_close: true,
            window_x: None,
            window_y: None,
            window_w: None,
            window_h: None,
            window_maximized: false,
            download_dir: String::new(),
            ask_where_to_save: true,
            custom_search_url: String::new(),
            memory_limit_mb: 0,
            show_memory_meter: true,
            newtab_wallpaper: default_newtab_wallpaper(),
            newtab_wallpaper_file: String::new(),
            newtab_wallpaper_rev: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabSummary {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub display_url: String,
    pub host: String,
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
    pub blocked_count: u64,
    #[serde(default = "default_workspace_id")]
    pub workspace_id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub group_color: String,
    #[serde(default)]
    pub in_miniplayer: bool,
    #[serde(default)]
    pub is_spoof_warning: bool,
    #[serde(default)]
    pub spoof_punycode: String,
    #[serde(default)]
    pub cert_error: Option<String>,
    #[serde(default)]
    pub blocked_popups: Vec<String>,
    #[serde(default)]
    pub js_disabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSessionInfo {
    pub tab_id: u64,
    pub tab_title: String,
    pub host: String,
    pub favicon_url: String,
    pub title: String,
    pub artist: String,
    pub has_video: bool,
    pub is_playing: bool,
    pub is_muted: bool,
    pub volume: f64,
    pub playback_rate: f64,
    pub current_time: f64,
    pub duration: f64,
    pub is_live: bool,
    pub in_miniplayer: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub visited_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentlyClosedTabItem {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub closed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadItem {
    pub id: u64,
    pub filename: String,
    pub url: String,
    pub save_path: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub state: String, // "in_progress" | "paused" | "completed" | "interrupted" | "pending_confirm"
    pub can_resume: bool,
    pub started_at: i64,
    #[serde(default)]
    pub risk_level: String, // "safe" | "warn" | "danger"
    #[serde(default)]
    pub risk_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockedLogEntry {
    pub timestamp: i64,
    pub tab_id: u64,
    pub url: String,
    pub source_host: String,
    pub resource_type: String,
    pub filter: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterListInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub url: String,
    pub enabled: bool,
    pub rule_count: usize,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomRuleItem {
    pub id: i64,
    pub rule: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdblockStatePayload {
    pub enabled: bool,
    pub current_host: String,
    pub site_whitelisted: bool,
    pub tab_blocked_count: u64,
    pub total_blocked_count: u64,
    pub compiled_rules_count: usize,
    pub is_updating: bool,
    pub whitelist: Vec<String>,
    pub custom_rules: Vec<CustomRuleItem>,
    pub filter_lists: Vec<FilterListInfo>,
    pub recent_blocked: Vec<BlockedLogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub pinned: bool,
    pub install_path: String,
    pub popup_path: Option<String>,
    pub options_path: Option<String>,
    pub icon_data_url: Option<String>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmniboxSuggestion {
    pub kind: String, // "tab" | "bookmark" | "history" | "search" | "internal"
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub tab_id: Option<u64>,
    #[serde(default)]
    pub workspace_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autocomplete: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebPanelItem {
    pub id: String,
    pub title: String,
    pub url: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateStatusInfo {
    pub state: String, // "idle" | "checking" | "up_to_date" | "available" | "downloading" | "verifying" | "ready" | "error"
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
    pub message: String,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPasswordItem {
    pub id: i64,
    pub origin: String,
    pub host: String,
    pub username: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteCredentialSummary {
    pub id: i64,
    pub origin: String,
    pub username: String,
    #[serde(default = "default_true")]
    pub exact: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPasswordPrompt {
    pub origin: String,
    pub host: String,
    pub username: String,
    pub is_update: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultStatusInfo {
    pub protection: String,
    pub tpm_backed: bool,
    pub pin_protected: bool,
    pub unlocked: bool,
}

impl Default for UpdateStatusInfo {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            latest_version: None,
            release_notes: None,
            download_url: None,
            message: String::new(),
            update_available: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessMemoryEntry {
    pub kind: String,
    pub count: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub process_count: u32,
    pub entries: Vec<ProcessMemoryEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PopupPromptPayload {
    pub id: u64,
    pub kind: String,
    pub origin: String,
    pub host: String,
    pub message: String,
    pub default_text: String,
    pub is_private: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserStateSnapshot {
    pub tabs: Vec<TabSummary>,
    pub active_tab_id: u64,
    pub settings: BrowserSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookmarks: Option<Vec<BookmarkItem>>,
    pub current_is_bookmarked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Vec<ExtensionInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<Vec<DownloadItem>>,
    pub adblock_enabled: bool,
    pub current_site_whitelisted: bool,
    pub total_blocked_count: u64,
    pub find_bar_open: bool,
    #[serde(default)]
    pub reader_mode_active: bool,
    pub is_maximized: bool,
    pub sidebar_floating: bool,
    pub chrome_floating: bool,
    pub shell_chrome_height: f64,
    pub workspaces: Vec<WorkspaceInfo>,
    pub active_workspace_id: String,
    pub split_left_id: Option<u64>,
    pub split_right_id: Option<u64>,
    pub is_split_active: bool,
    pub active_site_permissions: Vec<SitePermissionItem>,
    pub media_sessions: Vec<MediaSessionInfo>,
    pub miniplayer_tab_id: Option<u64>,
    pub side_panel_open: bool,
    pub side_panel_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_panels: Option<Vec<WebPanelItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon_cache: Option<HashMap<String, String>>,
    #[serde(default)]
    pub is_locked: bool,
    #[serde(default)]
    pub has_pin: bool,
    #[serde(default)]
    pub restart_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_update_version: Option<String>,
    #[serde(default)]
    pub active_site_passwords: Vec<SiteCredentialSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_password_prompt: Option<PendingPasswordPrompt>,
    #[serde(default)]
    pub has_sync_passphrase: bool,
    #[serde(default)]
    pub vault_status: VaultStatusInfo,
    #[serde(default)]
    pub memory: MemorySnapshot,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum UiCommand {
    ShellReady,
    PopupReady,
    PageReady { page: String },
    ToggleSidebar,
    ToggleAutoHideTopBar,
    ChromeFocusChanged { focused: bool },

    NewTab {
        url: Option<String>,
        #[serde(default)]
        private: bool,
        #[serde(default = "default_true")]
        active: bool,
    },
    SwitchTab { tab_id: u64 },
    CloseTab { tab_id: u64 },
    CloseOtherTabs { tab_id: u64 },
    CloseTabsBelow { tab_id: u64 },
    CloseDuplicateTabs,
    ReopenClosedTab,
    ReopenClosedTabItem { id: i64 },
    ClearClosedTabs,
    DuplicateTab { tab_id: u64 },
    ReloadTab { tab_id: u64 },
    PinTab { tab_id: u64 },
    ToggleMuteTab { tab_id: u64 },
    SleepTab { tab_id: u64 },
    ReorderTab { tab_id: u64, to_index: usize },

    Navigate { input: String },
    Back,
    Forward,
    Reload,
    HardReload,
    Stop,
    Home,

    ToggleBookmark,
    BookmarkAllTabs,
    AddBookmark {
        title: String,
        url: String,
        #[serde(default)]
        folder: String,
    },
    UpdateBookmark {
        id: i64,
        title: String,
        url: String,
        #[serde(default)]
        folder: String,
    },
    DeleteBookmark { id: i64 },
    DeleteBookmarksBatch { ids: Vec<i64> },
    RenameBookmarkFolder {
        old_folder: String,
        new_folder: String,
    },
    DeleteBookmarkFolder { folder: String },
    OpenBookmarkFolder { folder: String },
    ToggleBookmarksBar,

    ToggleAdblockGlobal,
    ToggleAdblockSite { host: String },
    AddCustomFilter { rule: String },
    RemoveCustomFilter { id: i64 },
    ToggleFilterList { id: String, enabled: bool },
    UpdateFilterLists,
    ClearBlockedLog,

    OpenPopup {
        kind: String,
        anchor_x: f64,
        anchor_y: f64,
        width: f64,
        height: f64,
        #[serde(default)]
        query: Option<String>,
    },
    ClosePopup,
    ResizePopup { width: f64, height: f64 },
    OmniboxInput { query: String },
    OmniboxMove { delta: i32 },
    OmniboxSubmit { input: String },

    OpenExtensionPopup {
        id: String,
        anchor_x: f64,
        anchor_y: f64,
    },
    InstallExtensionFolder,
    InstallExtensionPackage,
    ToggleExtension { id: String, enabled: bool },
    RemoveExtension { id: String },
    TogglePinExtension { id: String },
    OpenExtensionOptions { id: String },

    FindInPage {
        query: String,
        forward: bool,
        match_case: bool,
    },
    CloseFindBar,

    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenDevTools,
    PrintPage,
    ToggleFullscreen,

    PauseDownload { id: u64 },
    ResumeDownload { id: u64 },
    CancelDownload { id: u64 },
    RemoveDownload { id: u64 },
    RetryDownload { id: u64 },
    OpenDownloadsFolder,
    SetAskWhereToSave { enabled: bool },
    OpenDownloadFile { id: u64 },
    ShowDownloadInFolder { id: u64 },
    ClearDownloads,

    DeleteHistoryItem { id: i64 },
    ClearHistory,

    SaveSettings { settings: Box<BrowserSettings> },
    OpenInternalPage { page: String },

    WindowMinimize,
    WindowToggleMaximize,
    WindowClose,
    WindowStartDrag,

    SwitchWorkspace { id: String },
    CreateWorkspace {
        name: String,
        icon: String,
        color: String,
        #[serde(default)]
        isolated: bool,
    },
    DeleteWorkspace { id: String },
    MoveTabToWorkspace { tab_id: u64, workspace_id: String },

    CopyCleanUrl {
        #[serde(default)]
        tab_id: Option<u64>,
    },
    CopyMarkdownLink {
        #[serde(default)]
        tab_id: Option<u64>,
    },

    ToggleSplitView,
    SplitWithTab { tab_id: u64 },
    SwapSplitPanes,
    ResetSplitRatio,
    CloseSplitView,

    OpenCommandPalette,
    PaletteAction { action: String },

    SetSitePermission { origin: String, kind: String, state: String },
    ClearBrowsingData {
        history: bool,
        downloads: bool,
        cookies: bool,
        cache: bool,
        site_data: bool,
    },

    ImportBrowserData {
        browser_id: String,
        bookmarks: bool,
        history: bool,
        #[serde(default)]
        permission_granted: bool,
    },
    RescanBrowsers,
    ImportBookmarksHtml,
    ExportBookmarksHtml,
    RegisterDefaultBrowser,

    MediaControl {
        tab_id: u64,
        action: String,
        #[serde(default)]
        value: f64,
    },
    CloseMiniplayer {
        #[serde(default)]
        pause: bool,
        #[serde(default)]
        focus_tab: bool,
    },
    ToggleMiniplayer {
        #[serde(default)]
        tab_id: Option<u64>,
    },

    ToggleReaderMode,
    CaptureScreenshot {
        #[serde(default)]
        full_page: bool,
    },
    OpenScreenshotsFolder,

    ToggleSidePanel,
    OpenSidePanelUrl {
        url: String,
        #[serde(default)]
        title: Option<String>,
    },
    AddWebPanel {
        title: String,
        url: String,
    },
    RemoveWebPanel {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        url: Option<String>,
    },

    CheckForUpdates,
    DownloadAndInstallUpdate,
    ApplyPendingUpdate,

    BypassSecurityWarning {
        kind: String,
        url: String,
        #[serde(default)]
        host: String,
    },
    ApproveDownload { id: u64 },
    OpenBlockedPopup {
        url: String,
        #[serde(default)]
        allow_host: Option<String>,
    },
    ToggleSiteJs {
        origin: String,
        enabled: bool,
    },
    ClearSiteData {
        origin: String,
        host: String,
    },
    BurnSession,
    SavePassword {
        origin: String,
        username: String,
        password: String,
    },
    UpdatePassword {
        id: i64,
        origin: String,
        username: String,
        password: String,
    },
    DeletePassword { id: i64 },
    RevealSavedPassword { id: i64, purpose: String },
    CopySavedPassword { id: i64 },
    FillSavedPassword { id: i64 },
    ConfirmPendingPasswordSave { save: bool },
    NewWindow {
        url: Option<String>,
    },
    MoveTabToNewWindow { tab_id: u64 },
    SetTabGroup {
        tab_id: u64,
        group_name: String,
        group_color: String,
    },
    UngroupTab { tab_id: u64 },
    InstallExtensionFromWebstore {
        input: String,
    },
    ExportPasswordsEncrypted {
        passphrase: String,
    },
    ImportPasswordsEncrypted {
        passphrase: String,
    },
    ImportPasswordsCsv,
    ExportPasswordsCsv,
    PickDownloadFolder,
    PickSyncFolder,
    SetSyncPassphrase {
        passphrase: String,
    },
    ClearSyncPassphrase,
    SyncNow,
    SetPinLock {
        #[serde(default)]
        current_pin: String,
        new_pin: String,
    },
    RemovePinLock {
        current_pin: String,
    },
    LockBrowser,
    UnlockBrowser {
        pin: String,
    },
    LockVault,
    UnlockVault {
        pin: String,
    },
    RestartBrowser,
    RespondPermissionPrompt {
        id: u64,
        allow: bool,
        #[serde(default)]
        remember: bool,
    },
    RespondScriptDialog {
        id: u64,
        accepted: bool,
        #[serde(default)]
        result_text: String,
    },
    CopyText {
        text: String,
        #[serde(default)]
        clean_url: bool,
        #[serde(default)]
        toast: Option<String>,
    },
    OpenGlance {
        url: String,
    },
    OpenBookmarksBarAll,
    ReloadAllWorkspaceTabs,
    ReloadTabGroup {
        group_name: String,
    },
    UngroupTabGroup {
        group_name: String,
    },
    CloseTabGroup {
        group_name: String,
    },
    NewTabInGroup {
        group_name: String,
        group_color: String,
    },
    WakeTab {
        tab_id: u64,
    },
    BookmarkTab {
        tab_id: u64,
    },
    PasteAndGo,
    OmniboxContextAction {
        action: String,
    },
    SleepAllBackgroundTabs,
    RefreshMemoryStats,
    PickNewTabWallpaper,
    ClearNewTabWallpaper,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "payload")]
pub enum HostEvent {
    StateUpdate(BrowserStateSnapshot),
    PopupMode {
        kind: String,
        state: Box<BrowserStateSnapshot>,
        adblock: Box<AdblockStatePayload>,
        suggestions: Vec<OmniboxSuggestion>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        popup_width: Option<f64>,
        #[serde(default)]
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<PopupPromptPayload>,
    },
    OmniboxSuggestions {
        items: Vec<OmniboxSuggestion>,
        selected: Option<usize>,
        #[serde(default)]
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        popup_width: Option<f64>,
    },
    OmniboxInlineHint {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completion: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_url: Option<String>,
    },
    FindResult {
        query: String,
        found: bool,
        #[serde(default)]
        active_match: u32,
        #[serde(default)]
        total_matches: u32,
    },
    PageData {
        page: String,
        settings: BrowserSettings,
        adblock: Option<AdblockStatePayload>,
        extensions: Option<Vec<ExtensionInfo>>,
        history: Option<Vec<HistoryItem>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recently_closed: Option<Vec<RecentlyClosedTabItem>>,
        bookmarks: Option<Vec<BookmarkItem>>,
        downloads: Option<Vec<DownloadItem>>,
        is_default_browser_registered: Option<bool>,
        detected_browsers: Option<Vec<DetectedBrowserInfo>>,
        app_version: String,
        update_status: Option<UpdateStatusInfo>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        passwords: Option<Vec<SavedPasswordItem>>,
        favicon_cache: Option<HashMap<String, String>>,
        has_pin: bool,
        #[serde(default)]
        has_sync_passphrase: bool,
        #[serde(default)]
        vault_status: VaultStatusInfo,
        restart_required: bool,
    },
    FocusOmnibox,
    OmniboxEdit {
        action: String,
        #[serde(default)]
        text: String,
    },
    EscapeChrome,
    OpenFindBar,
    Toast { message: String, level: String },
    UnlockResult { ok: bool, message: String },
    VaultUnlockResult { ok: bool, message: String },
    PasswordRevealed {
        id: i64,
        password: String,
        purpose: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_import_browser_data_permission_defaults_false() {
        let json = r#"{"type":"ImportBrowserData","payload":{"browser_id":"chrome:default","bookmarks":true,"history":false}}"#;
        let cmd: UiCommand = serde_json::from_str(json).unwrap();
        match cmd {
            UiCommand::ImportBrowserData {
                browser_id,
                bookmarks,
                history,
                permission_granted,
            } => {
                assert_eq!(browser_id, "chrome:default");
                assert!(bookmarks);
                assert!(!history);
                assert!(!permission_granted);
            }
            _ => panic!("Expected ImportBrowserData"),
        }
    }

    #[test]
    fn test_browser_settings_accent_color_default_and_alias() {
        let json_default = r#"{
            "language":"en",
            "theme":"light",
            "search_engine":"google",
            "home_url":"ferox://newtab",
            "restore_session":true,
            "show_bookmarks_bar":true,
            "tab_sleep_minutes":15,
            "adblock_enabled":true,
            "block_trackers":true,
            "cosmetic_filtering":true,
            "auto_update_lists":true
        }"#;
        let parsed: BrowserSettings = serde_json::from_str(json_default).unwrap();
        assert_eq!(parsed.accent_color, "cobalt");
        assert_eq!(BrowserSettings::default().language, "en");
        assert!(!parsed.auto_pip_on_tab_switch);
        assert!(parsed.hover_miniplayer_btn);
        assert!(parsed.miniplayer_pause_on_close);

        let json_alias = r#"{
            "language":"en",
            "theme":"dark",
            "accentColor":"grad_aurora",
            "search_engine":"google",
            "home_url":"ferox://newtab",
            "restore_session":true,
            "show_bookmarks_bar":true,
            "tab_sleep_minutes":15,
            "adblock_enabled":true,
            "block_trackers":true,
            "cosmetic_filtering":true,
            "auto_update_lists":true
        }"#;
        let parsed2: BrowserSettings = serde_json::from_str(json_alias).unwrap();
        assert_eq!(parsed2.accent_color, "grad_aurora");
    }

    #[test]
    fn test_context_menu_ui_commands_deserialize() {
        let copy_cmd: UiCommand = serde_json::from_str(
            r#"{"type":"CopyText","payload":{"text":"https://example.com?utm_source=x","clean_url":true,"toast":"Copied"}}"#,
        )
        .unwrap();
        assert!(matches!(
            copy_cmd,
            UiCommand::CopyText {
                clean_url: true,
                toast: Some(_),
                ..
            }
        ));

        let paste_go: UiCommand = serde_json::from_str(r#"{"type":"PasteAndGo"}"#).unwrap();
        assert!(matches!(paste_go, UiCommand::PasteAndGo));

        let omni_act: UiCommand = serde_json::from_str(
            r#"{"type":"OmniboxContextAction","payload":{"action":"paste"}}"#,
        )
        .unwrap();
        assert!(matches!(
            omni_act,
            UiCommand::OmniboxContextAction { ref action } if action == "paste"
        ));

        let group_cmd: UiCommand = serde_json::from_str(
            r##"{"type":"NewTabInGroup","payload":{"group_name":"Work","group_color":"#3b82f6"}}"##,
        )
        .unwrap();
        assert!(matches!(
            group_cmd,
            UiCommand::NewTabInGroup { ref group_name, .. } if group_name == "Work"
        ));
    }
}
