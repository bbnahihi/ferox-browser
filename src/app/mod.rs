mod commands;
mod events;
mod features;
mod layout;
mod media;
mod overlay_anim;
mod panels;
mod popups;
mod tabs;
mod workspaces;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Deferral, ICoreWebView2DownloadOperation,
    ICoreWebView2Environment, ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Profile7,
    ICoreWebView2ScriptDialogOpeningEventArgs,
};

use crate::adblock_engine::AdblockEngine;
use crate::events::{BgEvent, BgEventSender, EventSender, ExtensionRuntime};
use crate::importer::DetectedBrowser;
use crate::ipc::{
    BookmarkItem, BrowserSettings, DownloadItem, ExtensionInfo, MemorySnapshot, OmniboxSuggestion,
    UpdateStatusInfo, WebPanelItem, WorkspaceInfo,
};
use crate::security::generate_session_seed;
use crate::storage::{ExtensionMeta, Storage, StoredPassword};
use crate::updater::{UpdateReleaseInfo, VerifiedInstaller};
use crate::url_cleaner::clean_tracking_url;
use crate::util::{DEFAULT_WORKSPACE_ID, VIRTUAL_HOST};
use crate::vault::PasswordVault;
use crate::webview::{
    apply_tracking_prevention, attach_accelerator_handler, attach_internal_message_handler,
    attach_shell_identity_probe, build_fallback_browser_identity, configure_chrome_webview_settings,
    configure_virtual_host, create_controller_sync, get_browser_version, get_profile7,
    measure_browser_memory, navigate, refresh_extensions, set_memory_target_low, AdblockEventRefs,
    BrowserIdentity, RuntimeSecurityState,
};
use crate::window::BrowserWindow;

use self::overlay_anim::FloatingOverlayState;
use self::panels::load_web_panel_items;
use self::popups::PopupKind;
use self::tabs::TabState;

pub(super) struct PendingPasswordSave {
    pub tab_id: u64,
    pub origin: String,
    pub host: String,
    pub username: String,
    pub password: String,
    pub is_update: bool,
}

pub(super) struct PendingPermissionPrompt {
    pub id: u64,
    pub tab_id: u64,
    pub origin: String,
    pub host: String,
    pub kind: String,
    pub is_private: bool,
    pub args: ICoreWebView2PermissionRequestedEventArgs,
    pub deferral: ICoreWebView2Deferral,
}

/// Set for the replacement process when the engine crashes while Ferox is locked. It can only add a
/// lock, never remove one.
pub(super) const START_LOCKED_ENV: &str = "FEROX_START_LOCKED";

pub(super) struct PendingScriptDialog {
    pub id: u64,
    pub tab_id: u64,
    pub origin: String,
    pub host: String,
    pub kind: String,
    pub message: String,
    pub default_text: String,
    /// `None` for the hung-page prompt (`kind == "unresponsive"`), which no script is waiting on.
    pub reply: Option<(ICoreWebView2ScriptDialogOpeningEventArgs, ICoreWebView2Deferral)>,
}

impl PendingScriptDialog {
    pub fn finish(self, accepted: bool, prompt_text: &str) {
        let Some((args, deferral)) = self.reply else {
            return;
        };
        unsafe {
            if accepted {
                if self.kind == "prompt" {
                    let text_w = windows_core::HSTRING::from(prompt_text);
                    let _ = args.SetResultText(windows_core::PCWSTR(text_w.as_ptr()));
                }
                let _ = args.Accept();
            }
            let _ = deferral.Complete();
        }
    }

    pub fn dismiss(self) {
        let accept = self.kind == "alert";
        self.finish(accept, "");
    }
}

pub struct BrowserApp {
    pub(super) data_dir: PathBuf,
    pub(super) ui_dir: PathBuf,
    pub(super) window: BrowserWindow,
    pub(super) env: ICoreWebView2Environment,
    pub(super) browser_version: Option<String>,
    pub(super) browser_identity: BrowserIdentity,
    pub(super) profile7: Option<ICoreWebView2Profile7>,
    pub(super) shell_ctrl: ICoreWebView2Controller,
    pub(super) shell_wv: ICoreWebView2,
    pub(super) popup_ctrl: Option<ICoreWebView2Controller>,
    pub(super) popup_wv: Option<ICoreWebView2>,
    pub(super) ext_popup_ctrl: Option<ICoreWebView2Controller>,
    pub(super) ext_popup_wv: Option<ICoreWebView2>,

    pub(super) storage: Storage,
    pub(super) adblock: Arc<RwLock<AdblockEngine>>,
    pub(super) settings: BrowserSettings,
    pub(super) bookmarks_cache: Vec<BookmarkItem>,

    tabs: Vec<TabState>,
    active_tab_id: u64,
    next_tab_id: u64,
    pub(super) site_zooms: HashMap<String, f64>,
    pub(super) saved_passwords_cache: Vec<StoredPassword>,
    pub(super) detected_browsers_cache: RefCell<Option<Vec<DetectedBrowser>>>,
    pub(super) filter_update_manual: bool,
    pub(super) last_find_query: String,
    pub(super) last_find_match_case: bool,

    pub(super) workspaces: Vec<WorkspaceInfo>,
    pub(super) active_workspace_id: String,
    pub(super) workspace_last_tab: HashMap<String, u64>,
    pub(super) split_pair: Option<(u64, u64)>,
    pub(super) split_ratio: f64,
    pub(super) site_permissions: Arc<RwLock<HashMap<(String, String), String>>>,

    pub(super) downloads: Vec<DownloadItem>,
    pub(super) private_download_ids: std::collections::HashSet<u64>,
    pub(super) download_ops: HashMap<u64, ICoreWebView2DownloadOperation>,
    pub(super) auth_popups: HashMap<u64, (windows::Win32::Foundation::HWND, ICoreWebView2Controller)>,

    pub(super) extensions_runtime: Vec<ExtensionRuntime>,
    pub(super) extensions_meta: HashMap<String, ExtensionMeta>,
    pub(super) extensions_cache: Vec<ExtensionInfo>,

    find_bar_open: bool,
    popup_kind: Option<PopupKind>,
    sidebar_overlay: FloatingOverlayState,
    top_chrome_overlay: FloatingOverlayState,
    pub(super) chrome_input_focused: bool,
    pub(super) miniplayer_tab_id: Option<u64>,
    pub(super) miniplayer_nonce: u64,
    pub(super) miniplayer_popup_ctrl: Option<ICoreWebView2Controller>,
    pub(super) miniplayer_reparented: bool,
    pub(super) miniplayer_auto_opened: bool,
    pub(super) miniplayer_pending: Arc<Mutex<Option<(u64, u64)>>>,
    pub(super) glance_ctrl: Option<ICoreWebView2Controller>,
    pub(super) glance_wv: Option<ICoreWebView2>,
    pub(super) glance_profile: Option<String>,
    pub(super) glance_url: String,
    pub(super) glance_title: String,
    pub(super) glance_open: bool,
    pub(super) favicon_cache: HashMap<String, String>,
    pub(super) web_panels: Vec<WebPanelItem>,
    pub(super) side_panel_open: bool,
    pub(super) side_panel_url: String,
    pub(super) side_panel_title: String,
    pub(super) side_panel_ctrl: Option<ICoreWebView2Controller>,
    pub(super) side_panel_wv: Option<ICoreWebView2>,
    pub(super) prewarm_newtab: Option<(ICoreWebView2Controller, ICoreWebView2)>,
    pub(super) prewarm_in_flight: bool,
    pub(super) update_status: UpdateStatusInfo,
    pub(super) last_release_info: Option<UpdateReleaseInfo>,
    pub(super) pending_update_installer: Option<VerifiedInstaller>,
    pub(super) update_check_is_auto: bool,
    pub(super) update_download_is_auto: bool,
    pub(super) update_installer_launched: bool,
    pub(super) last_maximized: bool,
    pub(super) last_shell_bounds: Cell<(i32, i32)>,
    pub(super) omnibox_suggestions: Vec<OmniboxSuggestion>,
    pub(super) omnibox_selected: Option<usize>,
    pub(super) omnibox_last_query: String,
    pub(super) omnibox_popup_width: f64,
    pub(super) last_adblock_chrome_push: Instant,
    pub(super) adblock_push_dirty: bool,
    pub(super) last_adblock_counter_save: Instant,
    pub(super) adblock_enabled_flag: Arc<AtomicBool>,
    pub(super) adblock_event_pending: Arc<AtomicBool>,
    pub(super) shell_state_dirty: bool,
    pub(super) shell_dirty_bookmarks: bool,
    pub(super) shell_dirty_extensions: bool,
    pub(super) shell_dirty_downloads: bool,
    pub(super) shell_dirty_web_panels: bool,
    pub(super) shell_dirty_favicons: bool,
    pub(super) session_dirty: bool,
    pub(super) last_download_persist: Instant,
    pub(super) last_download_ui_push: Instant,
    pub(super) tx: EventSender,
    pub(super) bg_tx: BgEventSender,
    pub(super) bg_rx: Receiver<BgEvent>,
    pub(super) adblock_rebuild_gen: u64,
    pub(super) security_state: Arc<RwLock<RuntimeSecurityState>>,
    pub(super) gpc_enabled_flag: Arc<AtomicBool>,
    pub(super) privacy_seed: u64,
    pub(super) pin_hash: Option<String>,
    pub(super) pin_failed_attempts: u32,
    pub(super) pin_locked_until: Option<Instant>,
    pub(super) pending_password_save: Option<PendingPasswordSave>,
    pub(super) pending_permission_prompts: VecDeque<PendingPermissionPrompt>,
    pub(super) pending_script_dialogs: VecDeque<PendingScriptDialog>,
    pub(super) next_prompt_id: u64,
    pub(super) last_popup_toast_at: Option<Instant>,
    pub(super) pending_external_urls: Vec<String>,
    pub(super) clipboard_clear_secret: Option<(u64, String)>,
    pub(super) clipboard_clear_seq: u64,
    pub(super) has_sync_passphrase: bool,
    pub(super) vault: PasswordVault,
    pub(super) is_locked: bool,
    pub(super) esc_intercept_active: Arc<AtomicBool>,
    pub(super) html_fullscreen: bool,
    pub(super) restart_required: bool,
    pub(super) restart_requested: Arc<AtomicBool>,
    pub(super) pending_installer_on_exit: Arc<Mutex<Option<(VerifiedInstaller, bool)>>>,
    pub(super) dev_mode: bool,
    pub(super) is_secondary_window: bool,
    pub(super) start_private: bool,
    pub(super) closing_started: bool,
    pub(super) engine_exited: bool,
    pub(super) started_at: Instant,
    pub(super) memory_snapshot: MemorySnapshot,
    pub(super) last_mem_ceiling_sleep_at: Option<Instant>,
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
        tx: EventSender,
        restart_requested: Arc<AtomicBool>,
        pending_installer_on_exit: Arc<Mutex<Option<(VerifiedInstaller, bool)>>>,
        dev_mode: bool,
        is_secondary_window: bool,
        start_private: bool,
    ) -> Result<Self, String> {
        let mut downloads = storage.list_downloads();
        // Persisted active/paused/pending downloads have no live COM operation after restart.
        for d in &mut downloads {
            if matches!(d.state.as_str(), "in_progress" | "paused" | "pending_confirm") {
                d.state = "interrupted".to_string();
                d.can_resume = false;
                let _ = storage.upsert_download(d);
            }
        }
        let max_dl_id = downloads
            .iter()
            .map(|d| d.id)
            .max()
            .unwrap_or(0)
            .max(storage.max_download_id());
        crate::webview::seed_next_download_id(max_dl_id.saturating_add(1));
        let bookmarks_cache = storage.list_bookmarks();
        let site_zooms = storage.list_site_zooms();
        let mut saved_passwords_cache = storage.list_saved_passwords();
        let favicon_cache: HashMap<String, String> =
            storage.list_favicons(500).unwrap_or_default().into_iter().collect();
        let web_panels = load_web_panel_items(&storage);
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
                .unwrap_or_else(|| DEFAULT_WORKSPACE_ID.to_string());
            settings.active_workspace_id = fallback.clone();
            fallback
        };
        let site_permissions = Arc::new(RwLock::new(storage.list_all_site_permissions()));
        let extensions_meta: HashMap<String, ExtensionMeta> = storage
            .list_extension_meta()
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();

        let browser_version = get_browser_version(&env);
        let browser_identity = build_fallback_browser_identity(browser_version.as_deref());

        let (shell_ctrl, shell_wv) = create_controller_sync(&env, window.hwnd_shell, false, None)?;
        if settings.newtab_wallpaper == "custom" && !settings.newtab_wallpaper_file.is_empty() {
            crate::ui_assets::sync_custom_wallpaper_to_ui(
                &data_dir,
                &ui_dir,
                &settings.newtab_wallpaper_file,
            );
        }
        configure_virtual_host(&shell_wv, &ui_dir);
        attach_accelerator_handler(&shell_ctrl, tx.clone(), None);
        attach_internal_message_handler(&shell_wv, tx.clone(), "shell");
        attach_shell_identity_probe(&shell_wv);
        set_memory_target_low(&shell_wv, true);
        configure_chrome_webview_settings(&shell_wv);
        navigate(&shell_wv, &format!("https://{}/shell.html", VIRTUAL_HOST));

        let profile7 = get_profile7(&shell_wv);
        apply_tracking_prevention(&shell_wv, &settings.tracking_prevention);
        window.set_window_theme(settings.theme == "light");
        if !is_secondary_window {
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                settings.window_x,
                settings.window_y,
                settings.window_w,
                settings.window_h,
            ) {
                window.apply_saved_window_placement(x, y, w, h, settings.window_maximized);
            }
        }
        let pin_hash = storage.get_pin_hash();
        let vault = match PasswordVault::init_or_load(&storage, pin_hash.is_some()) {
            Ok(v) => v,
            Err(err) => {
                eprintln!("[Ferox] Password vault init failed: {}", err);
                PasswordVault::fallback_locked(pin_hash.is_some())
            }
        };
        if vault.is_unlocked() && vault.migrate_legacy_records(&storage) > 0 {
            saved_passwords_cache = storage.list_saved_passwords();
        }
        let has_sync_passphrase = storage.get_sync_passphrase_enc().is_some();
        let was_locked = std::env::var_os(START_LOCKED_ENV).is_some();
        // Windows opened from this process later must not inherit it.
        std::env::remove_var(START_LOCKED_ENV);
        let initial_locked = (settings.pin_lock_on_startup || was_locked) && pin_hash.is_some();
        let security_state = Arc::new(RwLock::new(RuntimeSecurityState::from_settings(&settings)));
        let gpc_enabled_flag = Arc::new(AtomicBool::new(settings.gpc_enabled));
        let privacy_seed = generate_session_seed();
        let (bg_tx, bg_rx) = tx.background_channel();
        let initial_maximized = window.is_maximized();
        let sidebar_overlay = FloatingOverlayState::new(!settings.sidebar_collapsed);
        let top_chrome_overlay = FloatingOverlayState::new(!settings.auto_hide_top_bar);
        let adblock_enabled_flag = Arc::new(AtomicBool::new(settings.adblock_enabled));
        let adblock_event_pending = Arc::new(AtomicBool::new(false));
        let memory_snapshot = measure_browser_memory(&env);

        let mut app = Self {
            data_dir,
            ui_dir,
            window,
            env,
            browser_version,
            browser_identity,
            profile7,
            shell_ctrl,
            shell_wv,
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
            site_zooms,
            saved_passwords_cache,
            detected_browsers_cache: RefCell::new(None),
            filter_update_manual: false,
            last_find_query: String::new(),
            last_find_match_case: false,
            workspaces,
            active_workspace_id,
            workspace_last_tab: HashMap::new(),
            split_pair: None,
            split_ratio: 0.5,
            site_permissions,
            downloads,
            private_download_ids: std::collections::HashSet::new(),
            download_ops: HashMap::new(),
            auth_popups: HashMap::new(),
            extensions_runtime: Vec::new(),
            extensions_meta,
            extensions_cache: Vec::new(),
            find_bar_open: false,
            popup_kind: None,
            sidebar_overlay,
            top_chrome_overlay,
            chrome_input_focused: false,
            miniplayer_tab_id: None,
            miniplayer_nonce: 0,
            miniplayer_popup_ctrl: None,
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
            prewarm_newtab: None,
            prewarm_in_flight: false,
            update_status: UpdateStatusInfo::default(),
            last_release_info: None,
            pending_update_installer: None,
            update_check_is_auto: false,
            update_download_is_auto: false,
            update_installer_launched: false,
            last_maximized: initial_maximized,
            last_shell_bounds: Cell::new((0, 0)),
            omnibox_suggestions: Vec::new(),
            omnibox_selected: None,
            omnibox_last_query: String::new(),
            omnibox_popup_width: 520.0,
            last_adblock_chrome_push: Instant::now(),
            adblock_push_dirty: false,
            last_adblock_counter_save: Instant::now(),
            adblock_enabled_flag,
            adblock_event_pending,
            shell_state_dirty: false,
            shell_dirty_bookmarks: true,
            shell_dirty_extensions: true,
            shell_dirty_downloads: true,
            shell_dirty_web_panels: true,
            shell_dirty_favicons: true,
            session_dirty: false,
            last_download_persist: Instant::now(),
            last_download_ui_push: Instant::now(),
            tx,
            bg_tx,
            bg_rx,
            adblock_rebuild_gen: 0,
            security_state,
            gpc_enabled_flag,
            privacy_seed,
            pin_hash,
            pin_failed_attempts: 0,
            pin_locked_until: None,
            pending_password_save: None,
            pending_permission_prompts: VecDeque::new(),
            pending_script_dialogs: VecDeque::new(),
            next_prompt_id: 1,
            last_popup_toast_at: None,
            pending_external_urls: Vec::new(),
            clipboard_clear_secret: None,
            clipboard_clear_seq: 0,
            has_sync_passphrase,
            vault,
            is_locked: initial_locked,
            esc_intercept_active: Arc::new(AtomicBool::new(false)),
            html_fullscreen: false,
            restart_required: false,
            restart_requested,
            pending_installer_on_exit,
            dev_mode,
            is_secondary_window,
            start_private,
            closing_started: false,
            engine_exited: false,
            started_at: Instant::now(),
            memory_snapshot,
            last_mem_ceiling_sleep_at: None,
        };

        app.update_layout();
        if app.is_locked {
            app.window.set_lock_screen(true);
        }
        if start_private {
            if startup_urls.is_empty() {
                let home = app.settings.home_url.clone();
                app.create_tab(&home, true, true, false);
            } else {
                for u in &startup_urls {
                    app.create_tab(u, true, true, false);
                }
            }
        } else {
            app.restore_or_open_initial_tabs(&startup_urls);
        }

        if let Some(p7) = &app.profile7 {
            refresh_extensions(p7, app.tx.clone());
        }
        crate::webview::attach_browser_exit_handler(&app.env, app.tx.clone());

        if !app.is_secondary_window {
            let should_fetch = {
                let guard = app.adblock.read().unwrap_or_else(|e| e.into_inner());
                app.settings.auto_update_lists
                    && (!guard.has_cached_lists() || guard.has_stale_lists(86_400))
            };
            if should_fetch {
                app.start_filter_list_update();
            }
            if app.settings.auto_update_app {
                app.window.start_auto_update_timer(8_000);
            }
            if app.vault.is_unlocked()
                && app.settings.sync_auto_enabled
                && !app.settings.sync_folder_path.trim().is_empty()
                && app.has_sync_passphrase
            {
                app.run_sync_now(true);
            }
        }

        Ok(app)
    }

    pub(super) fn is_en(&self) -> bool {
        self.settings.language != "vi"
    }

    pub(super) fn tr<'a>(&self, vi: &'a str, en: &'a str) -> &'a str {
        if self.is_en() {
            en
        } else {
            vi
        }
    }

    pub(super) fn maybe_clean_url(&self, raw: &str) -> String {
        if self.settings.auto_clean_urls
            && (raw.starts_with("http://") || raw.starts_with("https://"))
        {
            clean_tracking_url(raw).cleaned
        } else {
            raw.to_string()
        }
    }

    pub(super) fn adblock_event_refs(&self) -> AdblockEventRefs {
        AdblockEventRefs {
            adblock: self.adblock.clone(),
            adblock_enabled_flag: self.adblock_enabled_flag.clone(),
            adblock_event_pending: self.adblock_event_pending.clone(),
            gpc_enabled_flag: self.gpc_enabled_flag.clone(),
        }
    }
}
