mod events;
mod extensions_privacy;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, RwLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2DownloadOperation,
    ICoreWebView2Environment, ICoreWebView2Environment10, ICoreWebView2Environment5,
    ICoreWebView2Environment8,
    ICoreWebView2EnvironmentOptions, ICoreWebView2Settings7, ICoreWebView2_16, ICoreWebView2_19,
    ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS,
    COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM, COREWEBVIEW2_PROCESS_KIND_BROWSER,
    COREWEBVIEW2_PROCESS_KIND_GPU, COREWEBVIEW2_PROCESS_KIND_RENDERER,
    COREWEBVIEW2_PROCESS_KIND_UTILITY,
};
use webview2_com::{
    take_pwstr, wait_with_pump, BrowserProcessExitedEventHandler, CallDevToolsProtocolMethodCompletedHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler,
    NavigationCompletedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, RECT};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_core::{w, HSTRING, Interface, PCWSTR, PWSTR};

use crate::events::{AppEvent, EventSender};
use crate::ipc::BrowserSettings;
use crate::security::{apply_doh_to_local_state, build_browser_security_args};
use crate::util::{is_virtual_host_url, VIRTUAL_HOST};

pub use self::events::{
    attach_accelerator_handler, attach_download_operation_handlers,
    attach_internal_message_handler, seed_next_download_id, wire_auxiliary_events,
    wire_tab_events, AdblockEventRefs, AuxWebViewTarget, TabEventContext,
};
pub use self::extensions_privacy::{
    add_browser_extension, add_document_created_script,
    add_document_created_script_fire_and_forget, apply_tab_security_settings,
    apply_tracking_prevention, capture_screenshot_cdp, clear_browsing_data,
    clear_origin_storage_cdp, clear_site_cookies, execute_media_exit_script_and_close,
    execute_media_script, get_profile7, hard_reload, refresh_extensions,
    remove_document_created_script, remove_extension, set_extension_enabled, url_origin,
    TabScriptKind,
};

pub struct RuntimeSecurityState {
    pub https_only_mode: bool,
    pub phishing_protection: bool,
    pub popup_blocker_enabled: bool,
    pub download_guard_enabled: bool,
    pub gpc_enabled: bool,
    pub autofill_enabled: bool,
    pub password_autosave_enabled: bool,
    pub language_en: bool,
    pub search_engine: String,
    pub download_dir: String,
    pub ask_where_to_save: bool,
    pub https_exceptions: HashSet<String>,
    pub threat_bypass_hosts: HashSet<String>,
    pub cert_bypass_hosts: HashSet<String>,
    pub popup_allowed_hosts: HashSet<String>,
    pub pending_https_upgrades: HashMap<u64, String>,
    pub allowed_internal_nav: HashMap<u64, String>,
    pub last_top_nav_url: HashMap<u64, String>,
}

impl RuntimeSecurityState {
    pub fn from_settings(s: &BrowserSettings) -> Self {
        Self {
            https_only_mode: s.https_only_mode,
            phishing_protection: s.phishing_protection,
            popup_blocker_enabled: s.popup_blocker_enabled,
            download_guard_enabled: s.download_guard_enabled,
            gpc_enabled: s.gpc_enabled,
            autofill_enabled: s.autofill_enabled,
            password_autosave_enabled: s.password_autosave_enabled,
            language_en: s.language == "en",
            search_engine: s.search_engine.clone(),
            download_dir: s.download_dir.clone(),
            ask_where_to_save: s.ask_where_to_save,
            https_exceptions: HashSet::new(),
            threat_bypass_hosts: HashSet::new(),
            cert_bypass_hosts: HashSet::new(),
            popup_allowed_hosts: HashSet::new(),
            pending_https_upgrades: HashMap::new(),
            allowed_internal_nav: HashMap::new(),
            last_top_nav_url: HashMap::new(),
        }
    }

    pub fn update_from_settings(&mut self, s: &BrowserSettings) {
        self.https_only_mode = s.https_only_mode;
        self.phishing_protection = s.phishing_protection;
        self.popup_blocker_enabled = s.popup_blocker_enabled;
        self.download_guard_enabled = s.download_guard_enabled;
        self.gpc_enabled = s.gpc_enabled;
        self.autofill_enabled = s.autofill_enabled;
        self.password_autosave_enabled = s.password_autosave_enabled;
        self.language_en = s.language == "en";
        self.search_engine = s.search_engine.clone();
        self.download_dir = s.download_dir.clone();
        self.ask_where_to_save = s.ask_where_to_save;
    }
}

pub fn allow_tab_internal_nav(
    security_state: &Arc<RwLock<RuntimeSecurityState>>,
    tab_id: u64,
    real_url: &str,
) {
    if is_virtual_host_url(real_url) {
        let mut sec = security_state.write().unwrap_or_else(|e| e.into_inner());
        sec.allowed_internal_nav
            .insert(tab_id, real_url.to_string());
    }
}

pub fn get_browser_version(env: &ICoreWebView2Environment) -> Option<String> {
    unsafe {
        let mut pw = PWSTR::null();
        if env.BrowserVersionString(&mut pw).is_ok() {
            let raw = take_pwstr(pw);
            let token = raw.split_whitespace().next().unwrap_or("").trim();
            if !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && token.contains('.')
            {
                return Some(token.to_string());
            }
        }
        None
    }
}

/// CDP `Emulation.setUserAgentOverride` payload presenting authentic Microsoft Edge Client Hints
/// without the `"Microsoft Edge WebView2"` brand that triggers unsupported-browser checks (e.g. Twitch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserIdentity {
    pub cdp_params_json: String,
}

fn read_windows_build_number() -> Option<u32> {
    unsafe {
        let subkey = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey, None, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let val_name = w!("CurrentBuildNumber");
        let mut val_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let query_ok = RegQueryValueExW(
            hkey,
            val_name,
            None,
            Some(&mut val_type),
            None,
            Some(&mut size),
        ) == ERROR_SUCCESS
            && size > 0;
        let result = if query_ok {
            let mut buf = vec![0u8; size as usize + 2];
            let mut actual = buf.len() as u32;
            if RegQueryValueExW(
                hkey,
                val_name,
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut actual),
            ) == ERROR_SUCCESS
            {
                let u16_len = (actual as usize / 2).min(buf.len() / 2);
                let wide: Vec<u16> = buf[..u16_len * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .take_while(|&w| w != 0)
                    .collect();
                String::from_utf16(&wide).ok().and_then(|s| s.trim().parse::<u32>().ok())
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        result
    }
}

fn windows_platform_version_from_build(build: Option<u32>) -> &'static str {
    match build.unwrap_or(0) {
        26100.. => "19.0.0",
        22621.. => "15.0.0",
        22000.. => "14.0.0",
        _ => "10.0.0",
    }
}

pub fn build_fallback_browser_identity(browser_version: Option<&str>) -> BrowserIdentity {
    let full_ver = browser_version
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.') && s.contains('.'))
        .unwrap_or("134.0.0.0");
    let major = full_ver.split('.').next().unwrap_or("134");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm"
    } else {
        "x86"
    };
    let platform_ver = windows_platform_version_from_build(read_windows_build_number());
    let ua = format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36 Edg/{}.0.0.0",
        major, major
    );
    let payload = serde_json::json!({
        "userAgent": ua,
        "platform": "Win32",
        "userAgentMetadata": {
            "brands": [
                { "brand": "Chromium", "version": major },
                { "brand": "Not/A)Brand", "version": "8" },
                { "brand": "Microsoft Edge", "version": major }
            ],
            "fullVersionList": [
                { "brand": "Chromium", "version": full_ver },
                { "brand": "Not/A)Brand", "version": "8.0.0.0" },
                { "brand": "Microsoft Edge", "version": full_ver }
            ],
            "fullVersion": full_ver,
            "platform": "Windows",
            "platformVersion": platform_ver,
            "architecture": arch,
            "model": "",
            "mobile": false,
            "bitness": "64",
            "wow64": false
        }
    });
    BrowserIdentity {
        cdp_params_json: payload.to_string(),
    }
}

fn filter_webview_brands(arr: Option<&Vec<serde_json::Value>>) -> Vec<serde_json::Value> {
    arr.map(|items| {
        items
            .iter()
            .filter(|entry| {
                entry
                    .get("brand")
                    .and_then(|b| b.as_str())
                    .is_some_and(|b| !b.is_empty() && !b.to_ascii_lowercase().contains("webview"))
            })
            .cloned()
            .collect()
    })
    .unwrap_or_default()
}

pub fn build_browser_identity_from_native_json(
    raw_json: &str,
    fallback_full_ver: Option<&str>,
) -> Option<BrowserIdentity> {
    let val: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let ua = val.get("userAgent")?.as_str()?.trim();
    if ua.is_empty() || ua.len() > 1024 {
        return None;
    }
    let brands = filter_webview_brands(val.get("brands").and_then(|v| v.as_array()));
    if brands.is_empty() {
        return None;
    }
    let full_list = filter_webview_brands(val.get("fullVersionList").and_then(|v| v.as_array()));
    let full_ver = full_list
        .iter()
        .find(|b| b.get("brand").and_then(|s| s.as_str()) == Some("Microsoft Edge"))
        .and_then(|b| b.get("version").and_then(|s| s.as_str()))
        .or(fallback_full_ver)
        .unwrap_or("134.0.0.0");
    let platform = val
        .get("platform")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Windows");
    let platform_version = val
        .get("platformVersion")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("15.0.0");
    let architecture = val
        .get("architecture")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("x86");
    let bitness = val
        .get("bitness")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("64");
    let model = val.get("model").and_then(|v| v.as_str()).unwrap_or("");
    let mobile = val.get("mobile").and_then(|v| v.as_bool()).unwrap_or(false);
    let wow64 = val.get("wow64").and_then(|v| v.as_bool()).unwrap_or(false);

    let mut metadata = serde_json::json!({
        "brands": brands,
        "fullVersion": full_ver,
        "platform": platform,
        "platformVersion": platform_version,
        "architecture": architecture,
        "model": model,
        "mobile": mobile,
        "bitness": bitness,
        "wow64": wow64
    });
    if !full_list.is_empty() {
        if let Some(obj) = metadata.as_object_mut() {
            obj.insert(
                "fullVersionList".to_string(),
                serde_json::Value::Array(full_list),
            );
        }
    }

    let payload = serde_json::json!({
        "userAgent": ua,
        "platform": "Win32",
        "userAgentMetadata": metadata
    });
    Some(BrowserIdentity {
        cdp_params_json: payload.to_string(),
    })
}

pub fn apply_browser_identity(webview: &ICoreWebView2, identity: &BrowserIdentity) {
    let params_w = HSTRING::from(identity.cdp_params_json.as_str());
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = webview.CallDevToolsProtocolMethod(
            w!("Emulation.setUserAgentOverride"),
            PCWSTR(params_w.as_ptr()),
            &handler,
        );
    }
}

pub fn attach_browser_exit_handler(env: &ICoreWebView2Environment, tx: EventSender) {
    let handler = BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
        tx.emit(AppEvent::EngineProcessExited);
        Ok(())
    }));
    if let Ok(env5) = env.cast::<ICoreWebView2Environment5>() {
        let mut tok = 0i64;
        unsafe {
            let _ = env5.add_BrowserProcessExited(&handler, &mut tok);
        }
    }
}

pub fn attach_shell_identity_probe(shell_wv: &ICoreWebView2) {
    const PROBE_JS: &str = r#"(() => {
  try {
    const wv = window.chrome && window.chrome.webview;
    if (!wv || typeof wv.postMessage !== 'function') return;
    const ua = navigator.userAgent || '';
    const uad = navigator.userAgentData;
    if (uad && typeof uad.getHighEntropyValues === 'function') {
      uad.getHighEntropyValues([
        'architecture', 'bitness', 'brands', 'fullVersionList',
        'mobile', 'model', 'platform', 'platformVersion', 'wow64'
      ]).then((hi) => {
        wv.postMessage({ __feroxNativeIdentity: true, userAgent: ua, ...hi });
      }).catch(() => {});
    }
  } catch (_) {}
})();"#;
    let probed = Arc::new(AtomicBool::new(false));
    let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, _| {
        if probed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        if let Some(wv) = sender {
            execute_script(&wv, PROBE_JS);
        }
        Ok(())
    }));
    unsafe {
        let mut tok = 0i64;
        let _ = shell_wv.add_NavigationCompleted(&handler, &mut tok);
    }
}

pub fn create_environment(
    user_data_dir: &Path,
    settings: &BrowserSettings,
) -> Result<ICoreWebView2Environment, String> {
    let _ = std::fs::create_dir_all(user_data_dir);
    let _ = apply_doh_to_local_state(
        user_data_dir,
        &settings.doh_mode,
        &settings.doh_provider,
        &settings.doh_custom_url,
    );
    let options_impl = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options_impl.set_are_browser_extensions_enabled(true);
        options_impl.set_enable_tracking_prevention(settings.tracking_prevention != "off");
        options_impl.set_additional_browser_arguments(build_browser_security_args(settings));
    }
    let options: ICoreWebView2EnvironmentOptions = options_impl.into();

    let (tx, rx) = mpsc::channel();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |res, env| {
            let _ = tx.send(res.and_then(|()| env.ok_or_else(windows_core::Error::empty)));
            Ok(())
        },
    ));

    let user_data_wide = HSTRING::from(user_data_dir.to_string_lossy().as_ref());
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(user_data_wide.as_ptr()),
            &options,
            &handler,
        )
        .map_err(|e| format!("Không thể khởi tạo Edge WebView2 Environment: {:?}", e))?;
    }

    wait_with_pump(rx)
        .map_err(|e| format!("Chờ WebView2 Environment thất bại: {:?}", e))?
        .map_err(|e| format!("WebView2 Environment lỗi: {:?}", e))
}

unsafe fn create_controller_raw(
    env: &ICoreWebView2Environment,
    parent: HWND,
    private: bool,
    profile_name: Option<&str>,
    handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> windows_core::Result<()> {
    if private || profile_name.is_some() {
        let env10 = env.cast::<ICoreWebView2Environment10>()?;
        let opts = env10.CreateCoreWebView2ControllerOptions()?;
        if private {
            opts.SetIsInPrivateModeEnabled(true)?;
        }
        if let Some(pname) = profile_name {
            let pw = HSTRING::from(pname);
            let _ = opts.SetProfileName(PCWSTR(pw.as_ptr()));
        }
        return env10.CreateCoreWebView2ControllerWithOptions(parent, &opts, handler);
    }
    env.CreateCoreWebView2Controller(parent, handler)
}

pub fn create_controller_sync(
    env: &ICoreWebView2Environment,
    parent: HWND,
    private: bool,
    profile_name: Option<&str>,
) -> Result<(ICoreWebView2Controller, ICoreWebView2), String> {
    let (tx, rx) = mpsc::channel();
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |res, ctrl| {
            let _ = tx.send(res.and_then(|()| ctrl.ok_or_else(windows_core::Error::empty)));
            Ok(())
        },
    ));

    unsafe {
        create_controller_raw(env, parent, private, profile_name, &handler)
            .map_err(|e| format!("CreateController lỗi: {:?}", e))?;
    }

    let controller = wait_with_pump(rx)
        .map_err(|e| format!("Chờ WebView2 Controller thất bại: {:?}", e))?
        .map_err(|e| format!("WebView2 Controller lỗi: {:?}", e))?;

    let webview = unsafe {
        controller
            .CoreWebView2()
            .map_err(|e| format!("CoreWebView2 lỗi: {:?}", e))?
    };

    Ok((controller, webview))
}

pub fn create_controller_async<F>(
    env: &ICoreWebView2Environment,
    parent: HWND,
    private: bool,
    profile_name: Option<&str>,
    on_done: F,
) where
    F: FnOnce(Result<(ICoreWebView2Controller, ICoreWebView2), String>) + 'static,
{
    let cb = std::rc::Rc::new(std::cell::RefCell::new(Some(on_done)));
    let cb_handler = std::rc::Rc::clone(&cb);
    let handler =
        CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctrl| {
            let out = res
                .map_err(|e| format!("WebView2 Controller lỗi: {:?}", e))
                .and_then(|()| {
                    let c = ctrl.ok_or_else(|| "Thiếu WebView2 Controller".to_string())?;
                    let wv = unsafe {
                        c.CoreWebView2()
                            .map_err(|e| format!("CoreWebView2 lỗi: {:?}", e))?
                    };
                    Ok((c, wv))
                });
            if let Some(f) = cb_handler.borrow_mut().take() {
                f(out);
            }
            Ok(())
        }));

    unsafe {
        if let Err(e) = create_controller_raw(env, parent, private, profile_name, &handler) {
            if let Some(f) = cb.borrow_mut().take() {
                f(Err(format!("CreateController lỗi: {:?}", e)));
            }
        }
    }
}

pub fn configure_virtual_host(webview: &ICoreWebView2, ui_dir: &Path) {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let host = HSTRING::from(VIRTUAL_HOST);
            let folder = HSTRING::from(ui_dir.to_string_lossy().as_ref());
            let _ = wv3.SetVirtualHostNameToFolderMapping(
                PCWSTR(host.as_ptr()),
                PCWSTR(folder.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
            );
        }
    }
}

pub fn configure_chrome_webview_settings(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(s) = webview.Settings() {
            let _ = s.SetAreDefaultContextMenusEnabled(false);
            let _ = s.SetIsStatusBarEnabled(false);
        }
    }
}

pub fn apply_de_edge_settings(webview: &ICoreWebView2, disable_default_script_dialogs: bool) {
    unsafe {
        if let Ok(s) = webview.Settings() {
            let _ = s.SetIsBuiltInErrorPageEnabled(false);
            if disable_default_script_dialogs {
                let _ = s.SetAreDefaultScriptDialogsEnabled(false);
            }
            if let Ok(s7) = s.cast::<ICoreWebView2Settings7>() {
                let _ = s7.SetHiddenPdfToolbarItems(COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS);
            }
        }
    }
}

/// `error_page`: WebView2 loaded its own error page (ContentLoading `IsErrorPage`). The status alone
/// is not enough: a refused connection reports 0, and a stopped, superseded, 204 or download
/// navigation reports 9 while the previous page stays in place.
/// `back_forward`: going back to a no-store POST result loads the browser's "Resubmit the form?"
/// page, which looks like a refused connection (status 0) and must stay.
pub fn should_show_network_error_page(
    error_status: i32,
    http_status: i32,
    error_page: bool,
    back_forward: bool,
) -> bool {
    // Certificate (1-5), canceled (14) and authentication (17, 18) errors are handled elsewhere.
    // A status below 400 is left over from a redirect to a server that then failed.
    error_page
        && http_status < 400
        && !matches!(error_status, 1..=5 | 14 | 17 | 18)
        && !(error_status == 0 && back_forward)
}

pub fn show_system_print_ui(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(wv16) = webview.cast::<ICoreWebView2_16>() {
            if wv16
                .ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM)
                .is_ok()
            {
                return;
            }
        }
    }
    execute_script(webview, "window.print();");
}

pub fn web_error_status_code(raw: i32) -> &'static str {
    match raw {
        13 => "ERR_NAME_NOT_RESOLVED",
        11 => "ERR_INTERNET_DISCONNECTED",
        12 => "ERR_CONNECTION_REFUSED",
        7 => "ERR_CONNECTION_TIMED_OUT",
        6 => "ERR_ADDRESS_UNREACHABLE",
        10 => "ERR_CONNECTION_RESET",
        9 => "ERR_CONNECTION_ABORTED",
        8 => "ERR_INVALID_HTTP_RESPONSE",
        15 => "ERR_TOO_MANY_REDIRECTS",
        17 => "ERR_INVALID_AUTH_CREDENTIALS",
        18 => "ERR_PROXY_AUTH_REQUIRED",
        1..=5 => "ERR_CERT_INVALID",
        _ => "ERR_FAILED",
    }
}

pub fn set_controller_bounds(controller: &ICoreWebView2Controller, width: i32, height: i32) {
    set_controller_bounds_rect(controller, 0, 0, width.max(1), height.max(1));
}

pub fn set_controller_bounds_rect(
    controller: &ICoreWebView2Controller,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) {
    unsafe {
        let _ = controller.SetBounds(RECT {
            left,
            top,
            right,
            bottom,
        });
    }
}

pub fn set_controller_visible(controller: &ICoreWebView2Controller, visible: bool) {
    unsafe {
        let _ = controller.SetIsVisible(visible);
    }
}

pub fn set_controller_parent(controller: &ICoreWebView2Controller, parent: HWND) {
    unsafe {
        let _ = controller.SetParentWindow(parent);
    }
}

pub fn set_zoom_factor(controller: &ICoreWebView2Controller, zoom: f64) {
    unsafe {
        let _ = controller.SetZoomFactor(zoom);
    }
}

pub fn move_focus_programmatic(controller: &ICoreWebView2Controller) {
    unsafe {
        let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
}

pub fn close_controller(controller: ICoreWebView2Controller) {
    unsafe {
        let _ = controller.Close();
    }
}

pub fn set_muted(webview: &ICoreWebView2, muted: bool) {
    unsafe {
        if let Ok(w8) = webview.cast::<ICoreWebView2_8>() {
            let _ = w8.SetIsMuted(muted);
        }
    }
}

pub fn go_back(webview: &ICoreWebView2) {
    unsafe {
        let _ = webview.GoBack();
    }
}

pub fn go_forward(webview: &ICoreWebView2) {
    unsafe {
        let _ = webview.GoForward();
    }
}

pub fn reload(webview: &ICoreWebView2) {
    unsafe {
        let _ = webview.Reload();
    }
}

pub fn stop(webview: &ICoreWebView2) {
    unsafe {
        let _ = webview.Stop();
    }
}

pub fn open_devtools(webview: &ICoreWebView2) {
    unsafe {
        let _ = webview.OpenDevToolsWindow();
    }
}

pub fn download_pause(op: &ICoreWebView2DownloadOperation) {
    unsafe {
        let _ = op.Pause();
    }
}

pub fn download_resume(op: &ICoreWebView2DownloadOperation) {
    unsafe {
        let _ = op.Resume();
    }
}

pub fn download_cancel(op: &ICoreWebView2DownloadOperation) {
    unsafe {
        let _ = op.Cancel();
    }
}

pub fn set_memory_target_low(webview: &ICoreWebView2, low: bool) {
    unsafe {
        if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = wv19.SetMemoryUsageTargetLevel(level);
        }
    }
}

pub fn is_webview_suspended(webview: &ICoreWebView2) -> bool {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let mut suspended = windows_core::BOOL(0);
            if wv3.IsSuspended(&mut suspended).is_ok() {
                return suspended.as_bool();
            }
        }
        false
    }
}

pub fn resume_webview(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let _ = wv3.Resume();
        }
    }
}

pub fn ensure_webview_resumed(webview: &ICoreWebView2) {
    if is_webview_suspended(webview) {
        resume_webview(webview);
    }
}

pub fn navigate(webview: &ICoreWebView2, url: &str) {
    unsafe {
        let w = HSTRING::from(url);
        let _ = webview.Navigate(PCWSTR(w.as_ptr()));
    }
}

pub fn post_json(webview: &ICoreWebView2, json: &str) {
    unsafe {
        let w = HSTRING::from(json);
        let _ = webview.PostWebMessageAsJson(PCWSTR(w.as_ptr()));
    }
}

pub(super) fn execute_script_with(
    webview: &ICoreWebView2,
    script: &str,
    cb: Box<dyn FnOnce(windows_core::Result<()>, String) -> windows_core::Result<()>>,
) {
    unsafe {
        let w = HSTRING::from(script);
        let handler = ExecuteScriptCompletedHandler::create(cb);
        let _ = webview.ExecuteScript(PCWSTR(w.as_ptr()), &handler);
    }
}

pub fn execute_script(webview: &ICoreWebView2, script: &str) {
    execute_script_with(webview, script, Box::new(|_, _| Ok(())));
}

pub fn build_find_in_page_script(query: &str, forward: bool, match_case: bool) -> Option<String> {
    let q_json = serde_json::to_string(query).ok()?;
    let cs = if match_case { "true" } else { "false" };
    let backwards = if forward { "false" } else { "true" };
    Some(format!(
        r#"(() => {{
  const q = {q_json};
  const cs = {cs};
  const found = window.find(q, cs, {backwards}, true, false, true, false);
  const needle = cs ? q : q.toLowerCase();
  let total = 0;
  let active = 0;
  try {{
    const root = document.body || document.documentElement;
    if (root && needle.length > 0) {{
      const sel = window.getSelection();
      const selRange = sel && sel.rangeCount > 0 ? sel.getRangeAt(0) : null;
      const isElHidden = (el) => {{
        if (!el) return true;
        if (el.hidden) return true;
        const st = window.getComputedStyle ? getComputedStyle(el) : null;
        return Boolean(st && (st.display === 'none' || st.visibility === 'hidden'));
      }};
      const walker = document.createTreeWalker(
        root,
        NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
        {{
          acceptNode(n) {{
            if (n.nodeType === Node.ELEMENT_NODE) {{
              const tag = n.tagName;
              if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEMPLATE') {{
                return NodeFilter.FILTER_REJECT;
              }}
              if (n.hidden) return NodeFilter.FILTER_REJECT;
              const st = window.getComputedStyle ? getComputedStyle(n) : null;
              if (st && st.display === 'none') return NodeFilter.FILTER_REJECT;
              return NodeFilter.FILTER_SKIP;
            }}
            return NodeFilter.FILTER_ACCEPT;
          }}
        }}
      );
      let node;
      let scanned = 0;
      const needleLen = needle.length;
      while ((node = walker.nextNode()) && scanned < 12000 && total < 5000) {{
        scanned++;
        const p = node.parentElement;
        if (!p) continue;
        const tag = p.tagName;
        if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEMPLATE') continue;
        if (isElHidden(p)) continue;
        const raw = node.nodeValue || '';
        if (!raw) continue;
        const hay = cs ? raw : raw.toLowerCase();
        let idx = 0;
        while ((idx = hay.indexOf(needle, idx)) !== -1 && total < 5000) {{
          total++;
          if (selRange && !active && node === selRange.startContainer && idx === selRange.startOffset) {{
            active = total;
          }}
          idx += needleLen;
        }}
      }}
      if (found && total > 0 && active === 0) active = 1;
    }}
  }} catch (_) {{}}
  return {{ found: !!found, active, total }};
}})()"#
    ))
}

pub fn execute_find_in_page(
    webview: &ICoreWebView2,
    script: &str,
    query: String,
    tx: EventSender,
) {
    execute_script_with(
        webview,
        script,
        Box::new(move |hr, res_str| {
            if hr.is_ok() {
                let trimmed = res_str.trim();
                let (found, active_match, total_matches) =
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        if let Some(b) = val.as_bool() {
                            (b, u32::from(b), u32::from(b))
                        } else {
                            let f = val.get("found").and_then(|v| v.as_bool()).unwrap_or(false);
                            let a = val.get("active").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            let t = val.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            (f, a, t)
                        }
                    } else {
                        let f = trimmed == "true";
                        (f, u32::from(f), u32::from(f))
                    };
                tx.emit(AppEvent::FindResult {
                    query: query.clone(),
                    found,
                    active_match,
                    total_matches,
                });
            }
            Ok(())
        }),
    );
}

pub fn execute_reader_mode_script(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: EventSender,
) {
    execute_script_with(
        webview,
        script,
        Box::new(move |hr, res_str| {
            if hr.is_ok() {
                let trimmed = res_str.trim().trim_matches('"');
                if trimmed == "entered" {
                    tx.emit(AppEvent::ReaderModeState {
                        tab_id,
                        active: true,
                    });
                } else if trimmed == "exited" {
                    tx.emit(AppEvent::ReaderModeState {
                        tab_id,
                        active: false,
                    });
                }
            }
            Ok(())
        }),
    );
}

pub fn get_source_url(webview: &ICoreWebView2) -> String {
    unsafe {
        let mut pw = PWSTR::null();
        if webview.Source(&mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        }
    }
}

pub fn get_title(webview: &ICoreWebView2) -> String {
    unsafe {
        let mut pw = PWSTR::null();
        if webview.DocumentTitle(&mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        }
    }
}

fn read_private_working_set(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        counters.cb = size;
        let res = GetProcessMemoryInfo(handle, &mut counters as *mut _ as *mut _, size);
        let _ = CloseHandle(handle);
        res.ok()?;
        Some(counters.PrivateWorkingSetSize as u64)
    }
}

pub(crate) fn aggregate_process_memory(samples: &[(u32, &str, u64)]) -> crate::ipc::MemorySnapshot {
    let mut seen_pids = HashSet::new();
    let mut by_kind: BTreeMap<&str, (u32, u64)> = BTreeMap::new();
    let mut total_bytes: u64 = 0;
    let mut process_count: u32 = 0;

    for &(pid, kind, bytes) in samples {
        if pid == 0 || !seen_pids.insert(pid) {
            continue;
        }
        process_count = process_count.saturating_add(1);
        total_bytes = total_bytes.saturating_add(bytes);
        let slot = by_kind.entry(kind).or_insert((0, 0));
        slot.0 = slot.0.saturating_add(1);
        slot.1 = slot.1.saturating_add(bytes);
    }

    let mut entries: Vec<crate::ipc::ProcessMemoryEntry> = by_kind
        .into_iter()
        .map(|(kind, (count, bytes))| crate::ipc::ProcessMemoryEntry {
            kind: kind.to_string(),
            count,
            bytes,
        })
        .collect();
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.kind.cmp(&b.kind)));

    crate::ipc::MemorySnapshot {
        total_bytes,
        process_count,
        entries,
    }
}

pub fn measure_browser_memory(env: &ICoreWebView2Environment) -> crate::ipc::MemorySnapshot {
    let mut samples: Vec<(u32, &'static str, u64)> = Vec::new();
    let self_pid = std::process::id();
    if let Some(bytes) = read_private_working_set(self_pid) {
        samples.push((self_pid, "app", bytes));
    }

    if let Ok(env8) = env.cast::<ICoreWebView2Environment8>() {
        if let Ok(list) = unsafe { env8.GetProcessInfos() } {
            let mut count = 0u32;
            if unsafe { list.Count(&mut count) }.is_ok() {
                for i in 0..count {
                    let Ok(info) = (unsafe { list.GetValueAtIndex(i) }) else {
                        continue;
                    };
                    let mut pid = 0i32;
                    let mut kind = Default::default();
                    if unsafe { info.ProcessId(&mut pid) }.is_err() {
                        continue;
                    }
                    let _ = unsafe { info.Kind(&mut kind) };
                    let pid_u32 = u32::try_from(pid).unwrap_or(0);
                    let kind_label = match kind {
                        COREWEBVIEW2_PROCESS_KIND_BROWSER => "browser",
                        COREWEBVIEW2_PROCESS_KIND_RENDERER => "renderer",
                        COREWEBVIEW2_PROCESS_KIND_GPU => "gpu",
                        COREWEBVIEW2_PROCESS_KIND_UTILITY => "utility",
                        _ => "other",
                    };
                    if let Some(bytes) = read_private_working_set(pid_u32) {
                        samples.push((pid_u32, kind_label, bytes));
                    }
                }
            }
        }
    }

    aggregate_process_memory(&samples)
}

#[cfg(test)]
mod tests {
    use crate::shortcuts::is_browser_shortcut;

    #[test]
    fn test_browser_shortcuts_include_bookmarks_and_core() {
        assert!(is_browser_shortcut(0x4F, true, true, false)); // Ctrl+Shift+O
        assert!(is_browser_shortcut(0x53, true, false, true)); // Ctrl+Alt+S
        assert!(is_browser_shortcut(0x54, true, false, true)); // Ctrl+Alt+T
        assert!(is_browser_shortcut(0x52, true, false, true)); // Ctrl+Alt+R
        assert!(is_browser_shortcut(0x58, true, true, false)); // Ctrl+Shift+X
        assert!(is_browser_shortcut(0x50, true, false, true)); // Ctrl+Alt+P
        assert!(is_browser_shortcut(0x4D, true, true, false)); // Ctrl+Shift+M
        assert!(is_browser_shortcut(0x43, true, true, false)); // Ctrl+Shift+C
        assert!(is_browser_shortcut(0x50, false, false, true)); // Alt+P
        assert!(is_browser_shortcut(0x54, true, false, false)); // Ctrl+T
        assert!(is_browser_shortcut(0x4E, true, false, false)); // Ctrl+N
        assert!(is_browser_shortcut(0x42, true, true, false)); // Ctrl+Shift+B
        assert!(is_browser_shortcut(0x4C, true, true, false)); // Ctrl+Shift+L
        assert!(!is_browser_shortcut(0x4F, true, false, false)); // Ctrl+O not captured
    }

    #[test]
    fn test_should_show_network_error_page() {
        // Cloudflare / Turnstile challenges and HTTP 4xx/5xx pages deliver HTTP status codes -> keep page!
        assert!(!super::should_show_network_error_page(8, 403, true, false));
        assert!(!super::should_show_network_error_page(8, 503, true, false));
        assert!(!super::should_show_network_error_page(0, 404, true, false));
        assert!(!super::should_show_network_error_page(0, 500, true, false));
        assert!(!super::should_show_network_error_page(12, 403, true, false));

        // Canceled, auth prompt, and cert errors (handled elsewhere) -> false
        assert!(!super::should_show_network_error_page(14, 0, true, false));
        assert!(!super::should_show_network_error_page(17, 0, true, false));
        assert!(!super::should_show_network_error_page(18, 0, true, false));
        assert!(!super::should_show_network_error_page(2, 0, true, false));

        // Stopped, superseded, 204 and download navigations load no error page -> keep page
        assert!(!super::should_show_network_error_page(9, 0, false, false));

        // "Resubmit the form?" after Back -> keep page; other failures after Back -> error page
        assert!(!super::should_show_network_error_page(0, 0, true, true));
        assert!(super::should_show_network_error_page(13, 0, true, true));
        // Redirect (302) to a server that refuses the connection -> error page
        assert!(super::should_show_network_error_page(0, 302, true, false));

        // Genuine transport / DNS / connection failures with no HTTP response -> true
        // (0: refused connection, 8: empty response, as observed on WebView2 159)
        for status in [0, 6, 7, 8, 9, 10, 11, 12, 13, 15] {
            assert!(
                super::should_show_network_error_page(status, 0, true, false),
                "expected transport error status {} to show network error page",
                status
            );
        }
    }

    #[test]
    fn test_find_in_page_script_skips_hidden_elements() {
        let script = super::build_find_in_page_script("ferox", true, false).unwrap();
        assert!(script.contains("el.hidden"));
        assert!(script.contains("st.display === 'none'"));
        assert!(script.contains("st.visibility === 'hidden'"));
        assert!(script.contains("NodeFilter.FILTER_REJECT"));
    }

    #[test]
    fn test_fallback_browser_identity_omits_webview2_brand() {
        let id = super::build_fallback_browser_identity(Some("159.0.4402.72"));
        let val: serde_json::Value = serde_json::from_str(&id.cdp_params_json).unwrap();
        let ua = val["userAgent"].as_str().unwrap();
        assert!(ua.contains("Chrome/159.0.0.0"));
        assert!(ua.contains("Edg/159.0.0.0"));
        assert!(!ua.to_ascii_lowercase().contains("webview"));

        let brands = val["userAgentMetadata"]["brands"].as_array().unwrap();
        assert_eq!(brands.len(), 3);
        assert!(brands.iter().any(|b| b["brand"] == "Microsoft Edge" && b["version"] == "159"));
        assert!(brands.iter().any(|b| b["brand"] == "Chromium" && b["version"] == "159"));
        assert!(brands.iter().all(|b| !b["brand"].as_str().unwrap().to_ascii_lowercase().contains("webview")));
    }

    #[test]
    fn test_native_browser_identity_strips_webview2_and_preserves_authentic_fields() {
        let native = r#"{
            "__feroxNativeIdentity": true,
            "userAgent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0",
            "architecture": "x86",
            "bitness": "64",
            "brands": [
                {"brand": "Microsoft Edge WebView2", "version": "159"},
                {"brand": "Chromium", "version": "159"},
                {"brand": "Not/A)Brand", "version": "8"},
                {"brand": "Microsoft Edge", "version": "159"}
            ],
            "fullVersionList": [
                {"brand": "Microsoft Edge WebView2", "version": "159.0.4402.72"},
                {"brand": "Chromium", "version": "159.0.8154.113"},
                {"brand": "Not/A)Brand", "version": "8.0.0.0"},
                {"brand": "Microsoft Edge", "version": "159.0.4402.72"}
            ],
            "mobile": false,
            "model": "",
            "platform": "Windows",
            "platformVersion": "19.0.0",
            "wow64": false
        }"#;
        let id = super::build_browser_identity_from_native_json(native, Some("159.0.4402.72")).unwrap();
        let val: serde_json::Value = serde_json::from_str(&id.cdp_params_json).unwrap();
        let meta = &val["userAgentMetadata"];
        assert_eq!(meta["platformVersion"], "19.0.0");
        assert_eq!(meta["fullVersion"], "159.0.4402.72");
        let brands = meta["brands"].as_array().unwrap();
        assert_eq!(brands.len(), 3);
        assert!(brands.iter().all(|b| !b["brand"].as_str().unwrap().contains("WebView2")));
        let full = meta["fullVersionList"].as_array().unwrap();
        assert_eq!(full.len(), 3);
        assert!(full.iter().any(|b| b["brand"] == "Chromium" && b["version"] == "159.0.8154.113"));
        assert!(full.iter().all(|b| !b["brand"].as_str().unwrap().contains("WebView2")));

        assert!(super::build_browser_identity_from_native_json("{}", None).is_none());
    }

    #[test]
    fn test_windows_platform_version_mapping() {
        assert_eq!(super::windows_platform_version_from_build(Some(26100)), "19.0.0");
        assert_eq!(super::windows_platform_version_from_build(Some(22631)), "15.0.0");
        assert_eq!(super::windows_platform_version_from_build(Some(22000)), "14.0.0");
        assert_eq!(super::windows_platform_version_from_build(Some(19045)), "10.0.0");
        assert_eq!(super::windows_platform_version_from_build(None), "10.0.0");
    }

    #[test]
    fn test_aggregate_process_memory_dedups_and_sorts() {
        let snap = super::aggregate_process_memory(&[
            (100, "app", 10_000_000),
            (100, "app", 99_999_999), // duplicate pid ignored
            (201, "renderer", 80_000_000),
            (202, "renderer", 40_000_000),
            (300, "gpu", 55_000_000),
            (0, "other", 123_456), // invalid pid 0 ignored
        ]);
        assert_eq!(snap.process_count, 4);
        assert_eq!(snap.total_bytes, 185_000_000);
        assert_eq!(snap.entries.len(), 3);
        assert_eq!(snap.entries[0].kind, "renderer");
        assert_eq!(snap.entries[0].count, 2);
        assert_eq!(snap.entries[0].bytes, 120_000_000);
        assert_eq!(snap.entries[1].kind, "gpu");
        assert_eq!(snap.entries[2].kind, "app");
    }
}
