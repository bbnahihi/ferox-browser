use std::collections::HashMap;

use serde::{Deserialize, Serialize};

fn default_workspace_id() -> String {
    "default".to_string()
}

fn default_true() -> bool {
    true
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
    pub search_engine: String,     // "google" | "duckduckgo" | "bing" | "brave" | "startpage"
    pub home_url: String,          // default "ferox://newtab"
    pub restore_session: bool,     // restore open tabs on startup
    pub show_bookmarks_bar: bool,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub auto_hide_top_bar: bool,
    #[serde(default = "default_true")]
    pub auto_pip: bool,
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
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            language: "vi".to_string(),
            theme: "dark".to_string(),
            search_engine: "google".to_string(),
            home_url: "ferox://newtab".to_string(),
            restore_session: true,
            show_bookmarks_bar: true,
            sidebar_collapsed: false,
            auto_hide_top_bar: true,
            auto_pip: true,
            block_cookie_banners: true,
            auto_clean_urls: true,
            active_workspace_id: default_workspace_id(),
            tab_sleep_minutes: 15,
            adblock_enabled: true,
            block_trackers: true,
            cosmetic_filtering: true,
            auto_update_lists: true,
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
    pub in_miniplayer: bool,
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
pub struct DownloadItem {
    pub id: u64,
    pub filename: String,
    pub url: String,
    pub save_path: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub state: String, // "in_progress" | "paused" | "completed" | "interrupted"
    pub can_resume: bool,
    pub started_at: i64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserStateSnapshot {
    pub tabs: Vec<TabSummary>,
    pub active_tab_id: u64,
    pub settings: BrowserSettings,
    pub bookmarks: Vec<BookmarkItem>,
    pub current_is_bookmarked: bool,
    pub extensions: Vec<ExtensionInfo>,
    pub downloads: Vec<DownloadItem>,
    pub adblock_enabled: bool,
    pub current_site_whitelisted: bool,
    pub total_blocked_count: u64,
    pub find_bar_open: bool,
    pub is_maximized: bool,
    pub sidebar_floating: bool,
    pub chrome_floating: bool,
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
    pub web_panels: Vec<WebPanelItem>,
    pub favicon_cache: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum UiCommand {
    ChromeReady,
    SidebarReady,
    PopupReady,
    PageReady { page: String },
    ToggleSidebar,
    ToggleAutoHideTopBar,
    ChromeFocusChanged { focused: bool },

    NewTab {
        url: Option<String>,
        #[serde(default)]
        private: bool,
    },
    SwitchTab { tab_id: u64 },
    CloseTab { tab_id: u64 },
    ReopenClosedTab,
    DuplicateTab { tab_id: u64 },
    PinTab { tab_id: u64 },
    ToggleMuteTab { tab_id: u64 },
    SleepTab { tab_id: u64 },
    ReorderTab { tab_id: u64, to_index: usize },

    Navigate { input: String },
    Back,
    Forward,
    Reload,
    Stop,
    Home,

    ToggleBookmark,
    AddBookmark { title: String, url: String },
    DeleteBookmark { id: i64 },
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
    OpenDownloadFile { id: u64 },
    ShowDownloadInFolder { id: u64 },
    ClearDownloads,

    DeleteHistoryItem { id: i64 },
    ClearHistory,

    SaveSettings { settings: BrowserSettings },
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
    UpdateWorkspace {
        id: String,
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
    OpenGlance { url: String },

    ToggleSplitView,
    SplitWithTab { tab_id: u64 },
    SwapSplitPanes,
    ResetSplitRatio,
    CloseSplitView,

    OpenCommandPalette,
    PaletteAction { action: String },

    SetSitePermission { origin: String, kind: String, state: String },
    ClearSiteCookies { host: String },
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
    OpenMiniplayer { tab_id: u64 },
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
        #[serde(default, alias = "fullPage")]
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "payload")]
pub enum HostEvent {
    StateUpdate(BrowserStateSnapshot),
    PopupMode {
        kind: String,
        state: BrowserStateSnapshot,
        adblock: AdblockStatePayload,
        suggestions: Vec<OmniboxSuggestion>,
    },
    OmniboxSuggestions {
        items: Vec<OmniboxSuggestion>,
        selected: Option<usize>,
    },
    FindResult {
        query: String,
        found: bool,
    },
    PageData {
        page: String,
        settings: BrowserSettings,
        adblock: Option<AdblockStatePayload>,
        extensions: Option<Vec<ExtensionInfo>>,
        history: Option<Vec<HistoryItem>>,
        bookmarks: Option<Vec<BookmarkItem>>,
        downloads: Option<Vec<DownloadItem>>,
        is_default_browser_registered: Option<bool>,
        detected_browsers: Option<Vec<DetectedBrowserInfo>>,
        app_version: String,
        update_status: Option<UpdateStatusInfo>,
        favicon_cache: Option<HashMap<String, String>>,
    },
    FocusOmnibox,
    OpenFindBar,
    Toast { message: String, level: String },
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
}
