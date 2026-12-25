use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2ContextMenuItemCollection, ICoreWebView2Controller,
    ICoreWebView2DownloadOperation, ICoreWebView2Environment, ICoreWebView2Environment9,
    ICoreWebView2NavigationCompletedEventArgs2, ICoreWebView2NavigationStartingEventArgs3,
    ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2ProcessFailedEventArgs2, ICoreWebView2WebMessageReceivedEventArgs,
    ICoreWebView2_11, ICoreWebView2_14, ICoreWebView2_15, ICoreWebView2_2, ICoreWebView2_4,
    ICoreWebView2_8,
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU, COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE,
    COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD,
    COREWEBVIEW2_NAVIGATION_KIND_RELOAD, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE,
    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION, COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS,
    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES,
    COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
    COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DEFAULT, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    COREWEBVIEW2_PROCESS_FAILED_REASON_OUT_OF_MEMORY, COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT,
    COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD, COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM,
    COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT, COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW,
    COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL, COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, BytesReceivedChangedEventHandler,
    ContainsFullScreenElementChangedEventHandler, ContentLoadingEventHandler,
    ContextMenuRequestedEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, CustomItemSelectedEventHandler,
    DOMContentLoadedEventHandler, DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    FaviconChangedEventHandler, FocusChangedEventHandler, HistoryChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    ScriptDialogOpeningEventHandler, ServerCertificateErrorDetectedEventHandler,
    SourceChangedEventHandler, StateChangedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
    ZoomFactorChangedEventHandler,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_MENU, VK_RMENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_core::{w, HSTRING, Interface, PCWSTR, PWSTR};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2WebResourceRequest, ICoreWebView2WebResourceRequestedEventArgs,
    ICoreWebView2WebResourceRequestedEventArgs2, ICoreWebView2_22,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_SERVICE_WORKER,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_SHARED_WORKER,
};

use super::extensions_privacy::{apply_autofill_settings, url_origin};
use super::{
    apply_browser_identity, apply_de_edge_settings, close_controller,
    configure_chrome_webview_settings, create_controller_raw, execute_script, get_source_url,
    should_show_network_error_page,
    get_title, set_controller_bounds, set_controller_visible, BrowserIdentity, RuntimeSecurityState,
};
use super::extensions_privacy::add_document_created_script_fire_and_forget;
use crate::adblock_engine::AdblockEngine;
use crate::events::{AppEvent, EventSender, PageContextAction};
use crate::security::{
    assess_download_risk, build_webview_cloak_script, evaluate_popup_policy, is_auth_iframe_host,
    is_captive_portal_or_connectivity_host, is_local_or_private_host, is_oauth_like_url,
    registrable_site_key, should_upgrade_to_https, PopupDecision,
};
use crate::window::{create_auth_popup_hwnd, destroy_auth_popup_hwnd, set_auth_popup_title};
use crate::shortcuts::is_browser_shortcut;
use crate::urls::{looks_like_url, map_browser_internal_scheme, search_engine_label};
use crate::util::{
    extract_host, is_allowed_tab_virtual_host_url, is_internal_scheme_url, is_virtual_host_url,
};
use crate::youtube_adblock::is_youtube_host;

fn modifier_state() -> (bool, bool, bool) {
    unsafe {
        let rmenu = (GetKeyState(VK_RMENU.0 as i32) as u16 & 0x8000) != 0;
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        // On Windows international keyboards, AltGr sets both LCtrl + RAlt; do not hijack it as Ctrl+Alt.
        if rmenu && ctrl {
            return (false, shift, false);
        }
        (ctrl, shift, alt)
    }
}

unsafe fn query_back_forward(wv: &ICoreWebView2) -> (bool, bool) {
    let mut cb = windows_core::BOOL(0);
    let mut cf = windows_core::BOOL(0);
    let _ = wv.CanGoBack(&mut cb);
    let _ = wv.CanGoForward(&mut cf);
    (cb.as_bool(), cf.as_bool())
}

#[derive(Clone, Copy)]
pub enum AuxWebViewTarget {
    Glance,
    SidePanel,
}

impl AuxWebViewTarget {
    fn nav_event(self, url: String, title: String) -> AppEvent {
        match self {
            AuxWebViewTarget::Glance => AppEvent::GlanceNavUpdated { url, title },
            AuxWebViewTarget::SidePanel => AppEvent::SidePanelNavUpdated { url, title },
        }
    }
}

#[derive(Clone)]
pub struct AdblockEventRefs {
    pub adblock: Arc<RwLock<AdblockEngine>>,
    pub adblock_enabled_flag: Arc<AtomicBool>,
    pub adblock_event_pending: Arc<AtomicBool>,
    pub gpc_enabled_flag: Arc<AtomicBool>,
}

pub struct TabEventContext {
    pub tab_id: u64,
    pub is_private: bool,
    pub profile_name: Option<String>,
    pub hwnd_main: HWND,
    pub hwnd_miniplayer_content: HWND,
    pub miniplayer_pending: Arc<Mutex<Option<(u64, u64)>>>,
    pub browser_identity: BrowserIdentity,
    pub internal_sym_key: Arc<str>,
    pub adblock: AdblockEventRefs,
    pub security_state: Arc<RwLock<RuntimeSecurityState>>,
    pub bridge_token: Arc<str>,
    pub reader_token: Arc<str>,
    pub site_permissions: Arc<RwLock<HashMap<(String, String), String>>>,
    pub esc_intercept_active: Arc<AtomicBool>,
    pub tx: EventSender,
}

#[derive(serde::Deserialize)]
struct MiniplayerBridgeMsg {
    ferox_mp_nonce: u64,
    #[serde(default)]
    ferox_token: String,
    act: String,
}

#[derive(serde::Deserialize)]
struct GlanceBridgeMsg {
    ferox_glance_url: String,
    ferox_token: String,
}

#[derive(serde::Deserialize)]
struct ReaderModeBridgeMsg {
    #[serde(rename = "__feroxReader")]
    ferox_reader: bool,
    ferox_token: String,
    active: bool,
}

#[derive(serde::Deserialize)]
struct PasswordSaveBridgeMsg {
    #[serde(rename = "__feroxPasswordSave")]
    ferox_pw_save: bool,
    ferox_token: String,
    #[serde(default)]
    username: String,
    password: String,
}

#[derive(serde::Deserialize)]
struct PasswordQueryBridgeMsg {
    #[serde(rename = "__feroxPwQuery")]
    ferox_pw_query: bool,
    ferox_token: String,
}

#[derive(serde::Deserialize)]
struct PasswordFillBridgeMsg {
    #[serde(rename = "__feroxPwFill")]
    ferox_pw_fill: bool,
    ferox_token: String,
    id: i64,
    #[serde(default)]
    auto: bool,
}

#[derive(serde::Deserialize)]
struct OpenMiniplayerBridgeMsg {
    #[serde(rename = "__feroxOpenMiniplayer")]
    ferox_open_mp: bool,
    ferox_token: String,
}

#[derive(serde::Deserialize)]
struct PopupBlockedBridgeMsg {
    #[serde(rename = "__feroxPopupBlocked")]
    ferox_popup_blocked: bool,
    ferox_token: String,
    #[serde(default)]
    url: String,
}

unsafe fn get_web_message_source(args: &ICoreWebView2WebMessageReceivedEventArgs) -> String {
    let mut pw = PWSTR::null();
    if args.Source(&mut pw).is_ok() {
        take_pwstr(pw)
    } else {
        String::new()
    }
}

fn constant_time_token_eq(expected: &str, candidate: &str) -> bool {
    let a = expected.as_bytes();
    let b = candidate.as_bytes();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn attach_accelerator_handler(
    controller: &ICoreWebView2Controller,
    tx: EventSender,
    esc_gate: Option<Arc<AtomicBool>>,
) {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let mut kind = Default::default();
            if args.KeyEventKind(&mut kind).is_err() {
                return Ok(());
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let mut vk = 0u32;
            if args.VirtualKey(&mut vk).is_err() {
                return Ok(());
            }
            let (ctrl, shift, alt) = modifier_state();
            if vk == 0x1B && !ctrl && !shift && !alt {
                if let Some(gate) = &esc_gate {
                    if !gate.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                }
            }
            if is_browser_shortcut(vk, ctrl, shift, alt) {
                let _ = args.SetHandled(true);
                tx.emit(AppEvent::Shortcut {
                    vk,
                    ctrl,
                    shift,
                    alt,
                });
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
    }
}

fn attach_tab_message_handler(
    tab_id: u64,
    is_private: bool,
    webview: &ICoreWebView2,
    tx: EventSender,
    bridge_token: Arc<str>,
    reader_token: Arc<str>,
) {
    let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(wv) = sender else { return Ok(()) };
        let top_src = get_source_url(&wv);
        unsafe {
            let msg_src = get_web_message_source(&args);
            let mut pw = PWSTR::null();
            if args.WebMessageAsJson(&mut pw).is_ok() {
                let json = take_pwstr(pw);
                if is_virtual_host_url(&msg_src) && is_virtual_host_url(&top_src) {
                    tx.emit(AppEvent::WebMessage {
                        source_tag: "tab",
                        json,
                    });
                } else if let Ok(msg) = serde_json::from_str::<MiniplayerBridgeMsg>(&json) {
                    if msg.ferox_mp_nonce != 0
                        && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                    {
                        tx.emit(AppEvent::MiniplayerBridge {
                            tab_id,
                            nonce: msg.ferox_mp_nonce,
                            act: msg.act,
                        });
                    }
                } else if let Ok(msg) = serde_json::from_str::<GlanceBridgeMsg>(&json) {
                    if !is_private && constant_time_token_eq(&bridge_token, &msg.ferox_token) {
                        let clean = msg.ferox_glance_url.trim();
                        if (clean.starts_with("http://") || clean.starts_with("https://"))
                            && !is_virtual_host_url(clean)
                            && clean.len() <= 4096
                        {
                            tx.emit(AppEvent::OpenGlance {
                                url: clean.to_string(),
                            });
                        }
                    }
                } else if let Ok(msg) = serde_json::from_str::<ReaderModeBridgeMsg>(&json) {
                    if msg.ferox_reader && constant_time_token_eq(&reader_token, &msg.ferox_token) {
                        tx.emit(AppEvent::ReaderModeState {
                            tab_id,
                            active: msg.active,
                        });
                    }
                } else if let Ok(msg) = serde_json::from_str::<PasswordSaveBridgeMsg>(&json) {
                    if !is_private
                        && msg.ferox_pw_save
                        && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                        && !msg.password.is_empty()
                        && msg.password.len() <= 2048
                        && msg.username.len() <= 512
                    {
                        let origin = url_origin(&msg_src);
                        let top_origin = url_origin(&top_src);
                        if !origin.is_empty() && origin == top_origin && origin.len() <= 512 {
                            tx.emit(AppEvent::PasswordCaptureCandidate {
                                tab_id,
                                origin,
                                username: msg.username.trim().to_string(),
                                password: msg.password,
                            });
                        }
                    }
                } else if let Ok(msg) = serde_json::from_str::<PasswordQueryBridgeMsg>(&json) {
                    if !is_private
                        && msg.ferox_pw_query
                        && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                    {
                        let origin = url_origin(&msg_src);
                        let top_origin = url_origin(&top_src);
                        if !origin.is_empty() && origin == top_origin && origin.len() <= 512 {
                            tx.emit(AppEvent::PasswordAutofillQuery { tab_id, origin });
                        }
                    }
                } else if let Ok(msg) = serde_json::from_str::<PasswordFillBridgeMsg>(&json) {
                    if !is_private
                        && msg.ferox_pw_fill
                        && msg.id > 0
                        && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                    {
                        let origin = url_origin(&msg_src);
                        let top_origin = url_origin(&top_src);
                        if !origin.is_empty() && origin == top_origin && origin.len() <= 512 {
                            tx.emit(AppEvent::PasswordAutofillRequest {
                                tab_id,
                                origin,
                                id: msg.id,
                                auto: msg.auto,
                            });
                        }
                    }
                } else if let Ok(msg) = serde_json::from_str::<OpenMiniplayerBridgeMsg>(&json) {
                    if msg.ferox_open_mp && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                    {
                        let origin = url_origin(&msg_src);
                        let top_origin = url_origin(&top_src);
                        let same_top_origin = (!origin.is_empty() && origin == top_origin)
                            || (origin.is_empty()
                                && top_origin.is_empty()
                                && !msg_src.is_empty()
                                && msg_src == top_src);
                        if same_top_origin {
                            tx.emit(AppEvent::OpenTabMiniplayer { tab_id });
                        }
                    }
                } else if let Ok(msg) = serde_json::from_str::<PopupBlockedBridgeMsg>(&json) {
                    if msg.ferox_popup_blocked
                        && constant_time_token_eq(&bridge_token, &msg.ferox_token)
                        && msg.url.len() <= 4096
                    {
                        let source_host = extract_host(&top_src);
                        tx.emit(AppEvent::PopupBlocked {
                            tab_id,
                            source_host,
                            url: msg.url,
                        });
                    }
                }
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        let _ = webview.add_WebMessageReceived(&handler, &mut token);
    }
}

pub fn attach_internal_message_handler(
    webview: &ICoreWebView2,
    tx: EventSender,
    source_tag: &'static str,
) {
    let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(wv) = sender else { return Ok(()) };
        let top_src = get_source_url(&wv);
        unsafe {
            let msg_src = get_web_message_source(&args);
            if !is_virtual_host_url(&msg_src) || !is_virtual_host_url(&top_src) {
                return Ok(());
            }
            let mut pw = PWSTR::null();
            if args.WebMessageAsJson(&mut pw).is_ok() {
                let json = take_pwstr(pw);
                if source_tag == "shell" && json.contains("\"__feroxNativeIdentity\"") {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json) {
                        if val.get("__feroxNativeIdentity").and_then(|v| v.as_bool()) == Some(true) {
                            tx.emit(AppEvent::NativeBrowserIdentityDetected(json));
                            return Ok(());
                        }
                    }
                }
                tx.emit(AppEvent::WebMessage { source_tag, json });
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        let _ = webview.add_WebMessageReceived(&handler, &mut token);
    }
}

fn urls_match_top_nav(req_uri: &str, last_top_nav: &str) -> bool {
    if last_top_nav.is_empty() {
        return false;
    }
    let req_no_frag = req_uri.split('#').next().unwrap_or(req_uri);
    let nav_no_frag = last_top_nav.split('#').next().unwrap_or(last_top_nav);
    req_no_frag == nav_no_frag
        || req_no_frag.trim_end_matches('/') == nav_no_frag.trim_end_matches('/')
}

/// The page or frame behind a request. Workers started from a `blob:` URL send no `Referer`, but
/// their CORS requests still name the page in `Origin`.
unsafe fn request_initiator(req: &ICoreWebView2WebResourceRequest) -> String {
    let Ok(headers) = req.Headers() else {
        return String::new();
    };
    for name in [w!("Referer"), w!("Origin")] {
        let mut pw = PWSTR::null();
        if headers.GetHeader(name, &mut pw).is_ok() {
            let value = take_pwstr(pw);
            if value.starts_with("http") {
                return value;
            }
        }
    }
    String::new()
}

unsafe fn is_worker_request(args: &ICoreWebView2WebResourceRequestedEventArgs) -> bool {
    let mut kind = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT;
    if let Ok(a2) = args.cast::<ICoreWebView2WebResourceRequestedEventArgs2>() {
        let _ = a2.RequestedSourceKind(&mut kind);
    }
    kind == COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_SHARED_WORKER
        || kind == COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_SERVICE_WORKER
}

fn attach_adblock_handlers(
    tab_id: u64,
    is_private: bool,
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    ab: &AdblockEventRefs,
    security_state: &Arc<RwLock<RuntimeSecurityState>>,
    tx: EventSender,
) {
    unsafe {
        // The plain filter misses cross-origin iframes and shared/service workers.
        let wv22 = webview.cast::<ICoreWebView2_22>().ok();
        for pattern in [w!("http://*"), w!("https://*")] {
            let all_sources = wv22.as_ref().is_some_and(|wv| {
                wv.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    pattern,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )
                .is_ok()
            });
            if !all_sources {
                let _ = webview
                    .AddWebResourceRequestedFilter(pattern, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
            }
        }

        let aux_top_nav: Option<Arc<RwLock<String>>> = if tab_id == 0 {
            let nav_store = Arc::new(RwLock::new(String::new()));
            let nav_store_cb = Arc::clone(&nav_store);
            let aux_ns_handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut pw = PWSTR::null();
                    if a.Uri(&mut pw).is_ok() {
                        let uri = take_pwstr(pw);
                        if !uri.is_empty() {
                            *nav_store_cb.write().unwrap_or_else(|e| e.into_inner()) = uri;
                        }
                    }
                }
                Ok(())
            }));
            let mut ns_tok = 0i64;
            let _ = webview.add_NavigationStarting(&aux_ns_handler, &mut ns_tok);
            Some(nav_store)
        } else {
            None
        };

        let ab_req = ab.adblock.clone();
        let ab_enabled = ab.adblock_enabled_flag.clone();
        let ab_evt_pending = ab.adblock_event_pending.clone();
        let gpc_req = ab.gpc_enabled_flag.clone();
        let sec_req = Arc::clone(security_state);
        let env_req = env.clone();
        let tx_req = tx;
        let req_handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else { return Ok(()) };
            let req = args.Request()?;
            let mut uri_pw = PWSTR::null();
            req.Uri(&mut uri_pw)?;
            let uri = take_pwstr(uri_pw);
            if is_virtual_host_url(&uri) {
                return Ok(());
            }

            let tab_url = sender
                .as_ref()
                .map(get_source_url)
                .unwrap_or_default();
            let initiator = request_initiator(&req);
            // Shared and service worker requests are raised on an arbitrary webview of the
            // environment, so the tab they arrive on says nothing about the page that owns them.
            let from_worker = is_worker_request(&args);
            if from_worker && initiator.is_empty() {
                return Ok(());
            }
            let source_url = if from_worker { initiator.clone() } else { tab_url.clone() };
            if is_virtual_host_url(&source_url) {
                return Ok(());
            }

            let src_host = extract_host(&source_url);
            let req_host = extract_host(&uri);
            // Never block Wi-Fi captive portal / local router resources (guard non-empty hosts).
            if (!src_host.is_empty()
                && (is_local_or_private_host(&src_host)
                    || is_captive_portal_or_connectivity_host(&src_host)))
                || (!req_host.is_empty()
                    && (is_local_or_private_host(&req_host)
                        || is_captive_portal_or_connectivity_host(&req_host)))
            {
                return Ok(());
            }

            if gpc_req.load(Ordering::Relaxed) {
                let skip_gpc = {
                    let guard = ab_req.read().unwrap_or_else(|e| e.into_inner());
                    (!src_host.is_empty() && guard.is_host_whitelisted(&src_host))
                        || (!req_host.is_empty() && guard.is_host_whitelisted(&req_host))
                };
                if !skip_gpc {
                    if let Ok(headers) = req.Headers() {
                        let _ = headers.SetHeader(w!("Sec-GPC"), w!("1"));
                    }
                }
            }

            if !ab_enabled.load(Ordering::Relaxed) {
                return Ok(());
            }
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            let _ = args.ResourceContext(&mut ctx);

            let res_type = if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                // Allow top-level navigations (including cross-host transitions and redirects before
                // webview.Source() commits), as well as federated login / anti-bot iframes.
                let is_top_nav = if tab_id == 0 {
                    aux_top_nav.as_ref().is_some_and(|store| {
                        let last = store.read().unwrap_or_else(|e| e.into_inner());
                        urls_match_top_nav(&uri, last.as_str())
                    })
                } else {
                    let sec = sec_req.read().unwrap_or_else(|e| e.into_inner());
                    sec.last_top_nav_url
                        .get(&tab_id)
                        .is_some_and(|last| urls_match_top_nav(&uri, last.as_str()))
                };
                if is_top_nav || is_auth_iframe_host(&req_host) {
                    return Ok(());
                }
                if source_url.is_empty()
                    || src_host.is_empty()
                    || req_host.is_empty()
                    || req_host == src_host
                    || uri == source_url
                {
                    return Ok(());
                }
                "subdocument"
            } else {
                map_resource_context(ctx)
            };

            // Party and `$domain` rules are relative to the requesting frame, not the tab.
            let frame_url = if res_type == "subdocument" || initiator.is_empty() {
                &source_url
            } else {
                &initiator
            };
            let matched = {
                let guard = ab_req.read().unwrap_or_else(|e| e.into_inner());
                // The per-site whitelist follows the address bar, including the frames inside it.
                let matched_filter = if guard.is_host_whitelisted(&src_host) {
                    None
                } else {
                    guard.check_request_readonly(&uri, frame_url, res_type)
                };
                if let Some(filter_str) = matched_filter {
                    if from_worker {
                        // Not logged: the worker may belong to a private tab.
                        let same_site = extract_host(&tab_url) == src_host;
                        guard.record_blocked_count_only(if same_site { tab_id } else { 0 });
                    } else if is_private {
                        guard.record_blocked_count_only(tab_id);
                    } else {
                        guard.record_blocked(tab_id, &uri, &source_url, res_type, filter_str);
                    }
                    true
                } else {
                    false
                }
            };

            if matched {
                let resp_res = if is_youtube_host(&extract_host(frame_url)) {
                    let (headers, body_bytes): (_, &[u8]) = match res_type {
                        "script" => (w!("Content-Type: application/javascript\r\n"), b""),
                        "xhr" | "fetch" => (w!("Content-Type: application/json\r\n"), b"{}"),
                        _ => (w!("Content-Type: text/plain\r\n"), b""),
                    };
                    let stream = if body_bytes.is_empty() {
                        None
                    } else {
                        SHCreateMemStream(Some(body_bytes))
                    };
                    env_req.CreateWebResourceResponse(stream.as_ref(), 200, w!("OK"), headers)
                } else {
                    env_req.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked by Ferox AdBlock"),
                        w!("Content-Type: text/plain\r\n"),
                    )
                };
                if let Ok(resp) = resp_res {
                    let _ = args.SetResponse(&resp);
                }
                if !ab_evt_pending.swap(true, Ordering::AcqRel) {
                    tx_req.emit(AppEvent::AdBlocked);
                }
            }
            Ok(())
        }));
        let mut tok = 0i64;
        let _ = webview.add_WebResourceRequested(&req_handler, &mut tok);

        let ab_dom = ab.adblock.clone();
        let dom_handler = DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
            let Some(wv) = sender else { return Ok(()) };
            let url = get_source_url(&wv);
            let css = {
                let guard = ab_dom.read().unwrap_or_else(|e| e.into_inner());
                guard.cosmetic_css(&url)
            };
            if let Some(css_str) = css {
                if let Ok(css_json) = serde_json::to_string(&css_str) {
                    let js = format!(
                        "(() => {{ try {{ let s = document.getElementById('ferox-cosmetic'); if (!s) {{ s = document.createElement('style'); s.id = 'ferox-cosmetic'; (document.head || document.documentElement).appendChild(s); }} s.textContent = {}; }} catch(_) {{}} }})();",
                        css_json
                    );
                    execute_script(&wv, &js);
                }
            }
            Ok(())
        }));
        if let Ok(wv2) = webview.cast::<ICoreWebView2_2>() {
            let _ = wv2.add_DOMContentLoaded(&dom_handler, &mut tok);
        }
    }
}

pub fn wire_auxiliary_events(
    target: AuxWebViewTarget,
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    env: &ICoreWebView2Environment,
    ab: &AdblockEventRefs,
    security_state: &Arc<RwLock<RuntimeSecurityState>>,
    tx: EventSender,
) {
    attach_accelerator_handler(controller, tx.clone(), None);
    attach_adblock_handlers(0, false, webview, env, ab, security_state, tx.clone());
    apply_de_edge_settings(webview, false);
    unsafe {
        attach_context_menu_handler(webview, env, 0, false, None, tx.clone());
    }

    unsafe {
        let mut tok = 0i64;
        let tx_sc = tx.clone();
        let sc_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                tx_sc.emit(target.nav_event(get_source_url(&wv), get_title(&wv)));
            }
            Ok(())
        }));
        let _ = webview.add_SourceChanged(&sc_handler, &mut tok);

        let tx_tc = tx.clone();
        let tc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                tx_tc.emit(target.nav_event(get_source_url(&wv), get_title(&wv)));
            }
            Ok(())
        }));
        let _ = webview.add_DocumentTitleChanged(&tc_handler, &mut tok);

        let tx_nw = tx;
        let ab_nw = ab.clone();
        let sec_nw = Arc::clone(security_state);
        let recent_nw: Arc<Mutex<VecDeque<Instant>>> = Arc::new(Mutex::new(VecDeque::new()));
        let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
            if let Some(a) = args {
                let mut pw = PWSTR::null();
                if a.Uri(&mut pw).is_ok() {
                    let uri = take_pwstr(pw);
                    let source_url = sender.as_ref().map(get_source_url).unwrap_or_default();
                    if should_allow_new_window(
                        0,
                        false,
                        &a,
                        &uri,
                        &source_url,
                        &ab_nw,
                        &sec_nw,
                        &recent_nw,
                        &tx_nw,
                    ) {
                        let _ = a.SetHandled(true);
                        tx_nw.emit(AppEvent::OpenUrlInNewTab {
                            url: uri,
                            from_tab_id: 0,
                        });
                    }
                }
            }
            Ok(())
        }));
        let _ = webview.add_NewWindowRequested(&nw_handler, &mut tok);
    }
}

pub fn wire_tab_events(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    env: &ICoreWebView2Environment,
    ctx: TabEventContext,
) {
    attach_accelerator_handler(
        controller,
        ctx.tx.clone(),
        Some(Arc::clone(&ctx.esc_intercept_active)),
    );
    attach_tab_message_handler(
        ctx.tab_id,
        ctx.is_private,
        webview,
        ctx.tx.clone(),
        Arc::clone(&ctx.bridge_token),
        Arc::clone(&ctx.reader_token),
    );
    attach_adblock_handlers(
        ctx.tab_id,
        ctx.is_private,
        webview,
        env,
        &ctx.adblock,
        &ctx.security_state,
        ctx.tx.clone(),
    );

    unsafe {
        attach_focus_and_permissions(webview, controller, &ctx);
        attach_navigation_handlers(webview, &ctx);
        attach_new_window_handler(webview, env, &ctx);
        attach_cert_error_handler(webview, &ctx);
        attach_process_failed_handler(webview, &ctx);
        attach_script_dialog_handler(webview, &ctx);
        attach_context_menu_handler(
            webview,
            env,
            ctx.tab_id,
            ctx.is_private,
            Some(Arc::clone(&ctx.security_state)),
            ctx.tx.clone(),
        );
        attach_media_favicon_handlers(webview, &ctx);
        attach_download_handler(webview, &ctx);
    }
}

unsafe fn attach_focus_and_permissions(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    ctx: &TabEventContext,
) {
    let tab_id = ctx.tab_id;
    let tx_focus = ctx.tx.clone();
    let focus_handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
        tx_focus.emit(AppEvent::TabGotFocus(tab_id));
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = controller.add_GotFocus(&focus_handler, &mut tok);

    let tx_zoom = ctx.tx.clone();
    let zoom_handler = ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(ctrl) = sender {
            let mut factor = 1.0f64;
            if ctrl.ZoomFactor(&mut factor).is_ok() && factor.is_finite() {
                tx_zoom.emit(AppEvent::TabZoomChanged {
                    tab_id,
                    zoom: factor,
                });
            }
        }
        Ok(())
    }));
    let _ = controller.add_ZoomFactorChanged(&zoom_handler, &mut tok);

    let perms_req = ctx.site_permissions.clone();
    let tx_perm = ctx.tx.clone();
    let perm_handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(a) = args else { return Ok(()) };
        let mut uri_pw = PWSTR::null();
        if a.Uri(&mut uri_pw).is_ok() {
            let uri = take_pwstr(uri_pw);
            let origin = url_origin(&uri);
            let mut kind = Default::default();
            if a.PermissionKind(&mut kind).is_ok() {
                if let Some(kind_key) = map_permission_kind(kind) {
                    let decision = {
                        let guard = perms_req.read().unwrap_or_else(|e| e.into_inner());
                        guard.get(&(origin.clone(), kind_key.to_string())).cloned()
                    };
                    if let Some(state_str) = decision {
                        let state = match state_str.as_str() {
                            "allow" => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                            "deny" => COREWEBVIEW2_PERMISSION_STATE_DENY,
                            _ => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                        };
                        let _ = a.SetState(state);
                    } else if !origin.is_empty() {
                        if let Ok(deferral) = a.GetDeferral() {
                            tx_perm.emit(AppEvent::PermissionPromptRequested {
                                tab_id,
                                origin,
                                kind: kind_key.to_string(),
                                args: a,
                                deferral,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }));
    let _ = webview.add_PermissionRequested(&perm_handler, &mut tok);

    apply_de_edge_settings(webview, true);
    if let Ok(s) = webview.Settings() {
        let _ = s.SetAreDefaultContextMenusEnabled(true);
        let _ = s.SetAreDevToolsEnabled(true);
        let _ = s.SetIsStatusBarEnabled(true);
        let sec = ctx.security_state.read().unwrap_or_else(|e| e.into_inner());
        apply_autofill_settings(&s, sec.autofill_enabled && !ctx.is_private, false);
    }
}

unsafe fn attach_navigation_handlers(webview: &ICoreWebView2, ctx: &TabEventContext) {
    let tab_id = ctx.tab_id;
    let mut tok = 0i64;
    let tx_ns = ctx.tx.clone();
    let ab_ns = ctx.adblock.adblock.clone();
    let sec_ns = ctx.security_state.clone();
    let perms_ns = ctx.site_permissions.clone();
    let error_page = Rc::new(Cell::new(false));
    let error_page_ns = Rc::clone(&error_page);
    let back_forward = Rc::new(Cell::new(false));
    let back_forward_ns = Rc::clone(&back_forward);
    let ns_handler = NavigationStartingEventHandler::create(Box::new(move |sender, args| {
        error_page_ns.set(false);
        let Some(a) = args else { return Ok(()) };
        let mut kind = Default::default();
        if let Ok(a3) = a.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
            let _ = a3.NavigationKind(&mut kind);
        }
        back_forward_ns.set(kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD);
        let mut pw = PWSTR::null();
        let uri = if a.Uri(&mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        };
        if !uri.is_empty() {
            sec_ns
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .last_top_nav_url
                .insert(tab_id, uri.clone());
        }

        if let Some(mapped) = map_browser_internal_scheme(&uri) {
            let _ = a.SetCancel(true);
            tx_ns.emit(AppEvent::InternalSchemeRedirect {
                tab_id,
                target_url: mapped,
            });
            return Ok(());
        }

        if is_virtual_host_url(&uri) {
            if !is_allowed_tab_virtual_host_url(&uri) {
                let _ = a.SetCancel(true);
                return Ok(());
            }
            let current_src = sender.as_ref().map(get_source_url).unwrap_or_default();
            let is_back_fwd_or_reload = a
                .cast::<ICoreWebView2NavigationStartingEventArgs3>()
                .ok()
                .and_then(|a3| {
                    let mut kind = Default::default();
                    a3.NavigationKind(&mut kind).ok().map(|()| {
                        kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD
                            || kind == COREWEBVIEW2_NAVIGATION_KIND_RELOAD
                    })
                })
                .unwrap_or(false);
            let explicitly_allowed = {
                let mut sec = sec_ns.write().unwrap_or_else(|e| e.into_inner());
                if sec
                    .allowed_internal_nav
                    .get(&tab_id)
                    .is_some_and(|allowed| allowed == &uri)
                {
                    sec.allowed_internal_nav.remove(&tab_id);
                    true
                } else {
                    false
                }
            };
            let trusted_initiator = explicitly_allowed
                || is_back_fwd_or_reload
                || current_src.is_empty()
                || current_src == "about:blank"
                || is_virtual_host_url(&current_src);
            if !trusted_initiator {
                let _ = a.SetCancel(true);
                return Ok(());
            }
        }

        if !uri.is_empty() && !is_internal_scheme_url(&uri) {
            let origin = url_origin(&uri);
            let host = extract_host(&uri);

            let (check_threat, upgrade_target) = {
                let sec = sec_ns.read().unwrap_or_else(|e| e.into_inner());
                let threat = sec.phishing_protection && !sec.threat_bypass_hosts.contains(&host);
                let upgrade =
                    should_upgrade_to_https(&uri, sec.https_only_mode, &sec.https_exceptions);
                (threat, upgrade)
            };

            if check_threat {
                let threat_match = ab_ns
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .check_navigation_threat(&uri);
                if let Some(reason) = threat_match {
                    let _ = a.SetCancel(true);
                    tx_ns.emit(AppEvent::SecurityWarningTriggered {
                        tab_id,
                        kind: "threat".to_string(),
                        url: uri,
                        reason,
                        issuer: String::new(),
                    });
                    return Ok(());
                }
            }

            if let Some(https_url) = upgrade_target {
                {
                    let mut sec = sec_ns.write().unwrap_or_else(|e| e.into_inner());
                    sec.pending_https_upgrades.insert(tab_id, uri);
                }
                let _ = a.SetCancel(true);
                tx_ns.emit(AppEvent::HttpsUpgradeRedirect { tab_id, https_url });
                return Ok(());
            }

            let js_enabled = if !origin.is_empty() {
                let guard = perms_ns.read().unwrap_or_else(|e| e.into_inner());
                guard
                    .get(&(origin, "javascript".to_string()))
                    .map(|v| v != "deny")
                    .unwrap_or(true)
            } else {
                true
            };
            if let Some(wv) = sender.as_ref() {
                if let Ok(s) = wv.Settings() {
                    let _ = s.SetIsScriptEnabled(js_enabled);
                }
            }
        } else if let Some(wv) = sender.as_ref() {
            if let Ok(s) = wv.Settings() {
                let _ = s.SetIsScriptEnabled(true);
            }
        }

        tx_ns.emit(AppEvent::TabNavStarting { tab_id, url: uri });
        Ok(())
    }));
    let _ = webview.add_NavigationStarting(&ns_handler, &mut tok);

    // Block untrusted webpages from framing internal ferox.app pages
    let fns_handler = NavigationStartingEventHandler::create(Box::new(move |sender, args| {
        let Some(a) = args else { return Ok(()) };
        let mut pw = PWSTR::null();
        let uri = if a.Uri(&mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        };
        if is_virtual_host_url(&uri) {
            let top_src = sender.as_ref().map(get_source_url).unwrap_or_default();
            if !is_virtual_host_url(&top_src) {
                let _ = a.SetCancel(true);
            }
        }
        Ok(())
    }));
    let _ = webview.add_FrameNavigationStarting(&fns_handler, &mut tok);

    let error_page_cl = Rc::clone(&error_page);
    let cl_handler = ContentLoadingEventHandler::create(Box::new(move |_, args| {
        let mut is_error = windows_core::BOOL(0);
        if let Some(a) = args {
            let _ = a.IsErrorPage(&mut is_error);
        }
        error_page_cl.set(is_error.as_bool());
        Ok(())
    }));
    let _ = webview.add_ContentLoading(&cl_handler, &mut tok);

    let tx_nc = ctx.tx.clone();
    let nc_handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
        let mut is_ok = windows_core::BOOL(1);
        let mut web_err = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
        let mut http_status = 0i32;
        if let Some(a) = args {
            let _ = a.IsSuccess(&mut is_ok);
            let _ = a.WebErrorStatus(&mut web_err);
            if let Ok(a2) = a.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                let _ = a2.HttpStatusCode(&mut http_status);
            }
        }
        let (url, title, can_back, can_fwd) = if let Some(wv) = sender {
            let (can_back, can_fwd) = query_back_forward(&wv);
            (get_source_url(&wv), get_title(&wv), can_back, can_fwd)
        } else {
            (String::new(), String::new(), false, false)
        };
        tx_nc.emit(AppEvent::TabNavCompleted {
            tab_id,
            url,
            title,
            can_back,
            can_fwd,
            is_success: is_ok.as_bool(),
            error_status: web_err.0,
            http_status,
            network_error: should_show_network_error_page(
                web_err.0,
                http_status,
                error_page.get(),
                back_forward.get(),
            ),
        });
        Ok(())
    }));
    let _ = webview.add_NavigationCompleted(&nc_handler, &mut tok);

    let tx_sc = ctx.tx.clone();
    let sc_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(wv) = sender {
            tx_sc.emit(AppEvent::TabSourceChanged {
                tab_id,
                url: get_source_url(&wv),
            });
        }
        Ok(())
    }));
    let _ = webview.add_SourceChanged(&sc_handler, &mut tok);

    let tx_tc = ctx.tx.clone();
    let tc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(wv) = sender {
            tx_tc.emit(AppEvent::TabTitleChanged {
                tab_id,
                title: get_title(&wv),
            });
        }
        Ok(())
    }));
    let _ = webview.add_DocumentTitleChanged(&tc_handler, &mut tok);

    let tx_hc = ctx.tx.clone();
    let hc_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(wv) = sender {
            let (can_back, can_fwd) = query_back_forward(&wv);
            tx_hc.emit(AppEvent::TabHistoryChanged {
                tab_id,
                can_back,
                can_fwd,
            });
        }
        Ok(())
    }));
    let _ = webview.add_HistoryChanged(&hc_handler, &mut tok);
}

#[allow(clippy::too_many_arguments)]
unsafe fn should_allow_new_window(
    tab_id: u64,
    is_private: bool,
    args: &ICoreWebView2NewWindowRequestedEventArgs,
    uri: &str,
    source_url: &str,
    ab: &AdblockEventRefs,
    sec: &Arc<RwLock<RuntimeSecurityState>>,
    recent_cross_site: &Mutex<VecDeque<Instant>>,
    tx: &EventSender,
) -> bool {
    if is_virtual_host_url(uri) && !is_virtual_host_url(source_url) {
        let _ = args.SetHandled(true);
        return false;
    }

    let mut user_init = windows_core::BOOL(1);
    let _ = args.IsUserInitiated(&mut user_init);

    let has_window_features = if let Ok(wf) = args.WindowFeatures() {
        let mut has_size = windows_core::BOOL(0);
        let mut has_pos = windows_core::BOOL(0);
        let mut show_toolbar = windows_core::BOOL(1);
        let _ = wf.HasSize(&mut has_size);
        let _ = wf.HasPosition(&mut has_pos);
        let _ = wf.ShouldDisplayToolbar(&mut show_toolbar);
        has_size.as_bool() || has_pos.as_bool() || !show_toolbar.as_bool()
    } else {
        false
    };

    let popup_match = ab
        .adblock
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .check_popup_target(uri, source_url);
    let (threat_matched, adblock_matched, matched_filter) = match popup_match {
        Some((true, reason)) => (true, false, Some(reason)),
        Some((false, filter)) => (false, true, Some(filter)),
        None => (false, false, None),
    };

    let now = Instant::now();
    let (recent_short, recent_window) = {
        let mut q = recent_cross_site.lock().unwrap_or_else(|e| e.into_inner());
        while q.front().is_some_and(|t| now.duration_since(*t).as_secs() >= 15) {
            q.pop_front();
        }
        let short = q
            .iter()
            .filter(|t| now.duration_since(**t).as_millis() <= 2500)
            .count();
        (short, q.len())
    };

    let source_host = extract_host(source_url);
    let (popup_blocker_enabled, source_allowed) = {
        let guard = sec.read().unwrap_or_else(|e| e.into_inner());
        (
            guard.popup_blocker_enabled,
            guard.popup_allowed_hosts.contains(&source_host),
        )
    };

    match evaluate_popup_policy(
        popup_blocker_enabled,
        source_allowed,
        user_init.as_bool(),
        source_url,
        uri,
        has_window_features,
        recent_short,
        recent_window,
        adblock_matched,
        threat_matched,
    ) {
        PopupDecision::Block(reason) => {
            let _ = args.SetHandled(true);
            if reason == "adblock" || reason == "threat" {
                let guard = ab.adblock.read().unwrap_or_else(|e| e.into_inner());
                if is_private {
                    guard.record_blocked_count_only(tab_id);
                } else {
                    let filter_str = matched_filter.unwrap_or_else(|| reason.to_string());
                    guard.record_blocked(tab_id, uri, source_url, "popup", filter_str);
                }
                if !ab.adblock_event_pending.swap(true, Ordering::AcqRel) {
                    tx.emit(AppEvent::AdBlocked);
                }
            }
            tx.emit(AppEvent::PopupBlocked {
                tab_id,
                source_host,
                url: uri.to_string(),
            });
            false
        }
        PopupDecision::Allow => {
            let src_key = registrable_site_key(source_url);
            let dst_key = registrable_site_key(uri);
            if src_key.is_none() || src_key != dst_key {
                recent_cross_site
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(now);
            }
            true
        }
    }
}

static NEXT_AUTH_POPUP_ID: AtomicU64 = AtomicU64::new(1);

fn format_auth_popup_title(url: &str, page_title: &str) -> String {
    let host = extract_host(url);
    let clean_title = page_title.trim();
    match (host.is_empty(), clean_title.is_empty()) {
        (true, true) => "Sign in — Ferox Browser".to_string(),
        (false, true) => format!("{} — Ferox Browser", host),
        (true, false) => format!("{} — Ferox Browser", clean_title),
        // Always put host first so narrow popups never truncate the authentic domain.
        (false, false) => format!("{} — {}", host, clean_title),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn attach_new_window_handler(
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    ctx: &TabEventContext,
) {
    let tab_id = ctx.tab_id;
    let is_private = ctx.is_private;
    let hwnd_main = ctx.hwnd_main;
    let hwnd_miniplayer_content = ctx.hwnd_miniplayer_content;
    let tx_nw = ctx.tx.clone();
    let env_nw = env.clone();
    let pending_nw = ctx.miniplayer_pending.clone();
    let profile_nw = ctx.profile_name.clone();
    let sec_nw = ctx.security_state.clone();
    let ab_nw = ctx.adblock.clone();
    let identity_nw = ctx.browser_identity.clone();
    let sym_key_nw = Arc::clone(&ctx.internal_sym_key);
    let recent_nw: Arc<Mutex<VecDeque<Instant>>> = Arc::new(Mutex::new(VecDeque::new()));
    let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
        if let Some(a) = args {
            let mut pw = PWSTR::null();
            if a.Uri(&mut pw).is_ok() {
                let uri = take_pwstr(pw);
                let lower_uri = uri.trim().to_ascii_lowercase();
                let is_blank_target = lower_uri.is_empty() || lower_uri.starts_with("about:blank");

                let pending_nonce = if is_blank_target {
                    let mut guard = pending_nw.lock().unwrap_or_else(|e| e.into_inner());
                    match *guard {
                        Some((pending_tab, nonce)) if pending_tab == tab_id => {
                            *guard = None;
                            Some(nonce)
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(mp_nonce) = pending_nonce {
                    let deferral = a.GetDeferral()?;
                    let args_c = a.clone();
                    let deferral_c = deferral.clone();
                    let tx_c = tx_nw.clone();
                    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                        move |res, ctrl_opt| {
                            if res.is_ok() {
                                if let Some(ctrl) = ctrl_opt {
                                    if let Ok(wv) = ctrl.CoreWebView2() {
                                        configure_chrome_webview_settings(&wv);
                                        let mut rc = RECT::default();
                                        let _ = GetClientRect(hwnd_miniplayer_content, &mut rc);
                                        set_controller_bounds(
                                            &ctrl,
                                            (rc.right - rc.left).max(120),
                                            (rc.bottom - rc.top).max(80),
                                        );
                                        set_controller_visible(&ctrl, true);
                                        attach_accelerator_handler(&ctrl, tx_c.clone(), None);
                                        let _ = args_c.SetNewWindow(&wv);
                                        tx_c.emit(AppEvent::MiniplayerPopupCreated {
                                            tab_id,
                                            nonce: mp_nonce,
                                            controller: ctrl,
                                        });
                                    } else {
                                        close_controller(ctrl);
                                    }
                                }
                            }
                            let _ = args_c.SetHandled(true);
                            let _ = deferral_c.Complete();
                            Ok(())
                        },
                    ));
                    if create_controller_raw(
                        &env_nw,
                        hwnd_miniplayer_content,
                        is_private,
                        profile_nw.as_deref(),
                        &handler,
                    )
                    .is_err()
                    {
                        let _ = a.SetHandled(true);
                        let _ = deferral.Complete();
                    }
                    return Ok(());
                }

                let source_url = sender.as_ref().map(get_source_url).unwrap_or_default();
                if !should_allow_new_window(
                    tab_id,
                    is_private,
                    &a,
                    &uri,
                    &source_url,
                    &ab_nw,
                    &sec_nw,
                    &recent_nw,
                    &tx_nw,
                ) {
                    return Ok(());
                }

                let mut user_init = windows_core::BOOL(1);
                let _ = a.IsUserInitiated(&mut user_init);
                let (has_window_features, feat_w, feat_h) = if let Ok(wf) = a.WindowFeatures() {
                    let mut has_size = windows_core::BOOL(0);
                    let mut has_pos = windows_core::BOOL(0);
                    let mut show_toolbar = windows_core::BOOL(1);
                    let mut w_val = 0u32;
                    let mut h_val = 0u32;
                    let _ = wf.HasSize(&mut has_size);
                    let _ = wf.HasPosition(&mut has_pos);
                    let _ = wf.ShouldDisplayToolbar(&mut show_toolbar);
                    let _ = wf.Width(&mut w_val);
                    let _ = wf.Height(&mut h_val);
                    let has_feat =
                        has_size.as_bool() || has_pos.as_bool() || !show_toolbar.as_bool();
                    let w_opt = (has_size.as_bool() && w_val > 0).then_some(w_val as i32);
                    let h_opt = (has_size.as_bool() && h_val > 0).then_some(h_val as i32);
                    (has_feat, w_opt, h_opt)
                } else {
                    (false, None, None)
                };

                // Open real owned WebView2 popup windows for OAuth/SSO/window.open popups so
                // window.opener, window.opener.postMessage(), and window.close() work natively.
                let open_as_real_popup = user_init.as_bool()
                    && (is_blank_target || has_window_features || is_oauth_like_url(&uri));
                if open_as_real_popup {
                    let popup_id = NEXT_AUTH_POPUP_ID.fetch_add(1, Ordering::Relaxed);
                    let init_title = format_auth_popup_title(&uri, "");
                    if let Some(popup_hwnd) = create_auth_popup_hwnd(
                        hwnd_main,
                        popup_id,
                        feat_w,
                        feat_h,
                        &init_title,
                        tx_nw.clone(),
                    ) {
                        let deferral = a.GetDeferral()?;
                        let args_c = a.clone();
                        let deferral_c = deferral.clone();
                        let tx_c = tx_nw.clone();
                        let env_c = env_nw.clone();
                        let ab_c = ab_nw.clone();
                        let sec_c = Arc::clone(&sec_nw);
                        let id_c = identity_nw.clone();
                        let sk_c = Arc::clone(&sym_key_nw);
                        let handler = CreateCoreWebView2ControllerCompletedHandler::create(
                            Box::new(move |res, ctrl_opt| {
                                if res.is_ok() {
                                    if let Some(ctrl) = ctrl_opt {
                                        if let Ok(wv) = ctrl.CoreWebView2() {
                                            apply_browser_identity(&wv, &id_c);
                                            let cloak = build_webview_cloak_script(&sk_c);
                                            add_document_created_script_fire_and_forget(&wv, &cloak);
                                            attach_accelerator_handler(&ctrl, tx_c.clone(), None);
                                            attach_adblock_handlers(
                                                0,
                                                is_private,
                                                &wv,
                                                &env_c,
                                                &ab_c,
                                                &sec_c,
                                                tx_c.clone(),
                                            );
                                            // Prevent untrusted popup content from navigating to internal ferox.app UI or known threats.
                                            let ab_ns_popup = ab_c.adblock.clone();
                                            let sec_ns_popup = Arc::clone(&sec_c);
                                            let ns_popup = NavigationStartingEventHandler::create(
                                                Box::new(move |_, ns_args| {
                                                    if let Some(na) = ns_args {
                                                        let mut u_pw = PWSTR::null();
                                                        if na.Uri(&mut u_pw).is_ok() {
                                                            let u = take_pwstr(u_pw);
                                                            if is_virtual_host_url(&u) {
                                                                let _ = na.SetCancel(true);
                                                                return Ok(());
                                                            }
                                                            let host = extract_host(&u);
                                                            let check_threat = {
                                                                let sec = sec_ns_popup
                                                                    .read()
                                                                    .unwrap_or_else(|e| e.into_inner());
                                                                sec.phishing_protection
                                                                    && !sec
                                                                        .threat_bypass_hosts
                                                                        .contains(&host)
                                                            };
                                                            if check_threat
                                                                && ab_ns_popup
                                                                    .read()
                                                                    .unwrap_or_else(|e| e.into_inner())
                                                                    .check_navigation_threat(&u)
                                                                    .is_some()
                                                            {
                                                                let _ = na.SetCancel(true);
                                                            }
                                                        }
                                                    }
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_ns = 0i64;
                                            let _ = wv.add_NavigationStarting(&ns_popup, &mut t_ns);

                                            // Guard nested window.open() inside auth popups so WebView2 never spawns unmanaged popups.
                                            let tx_nested = tx_c.clone();
                                            let ab_nested = ab_c.clone();
                                            let sec_nested = Arc::clone(&sec_c);
                                            let recent_nested: Arc<Mutex<VecDeque<Instant>>> =
                                                Arc::new(Mutex::new(VecDeque::new()));
                                            let nw_nested = NewWindowRequestedEventHandler::create(
                                                Box::new(move |s, na| {
                                                    if let Some(a2) = na {
                                                        let mut u_pw = PWSTR::null();
                                                        if a2.Uri(&mut u_pw).is_ok() {
                                                            let u = take_pwstr(u_pw);
                                                            let src = s
                                                                .as_ref()
                                                                .map(get_source_url)
                                                                .unwrap_or_default();
                                                            if should_allow_new_window(
                                                                tab_id,
                                                                is_private,
                                                                &a2,
                                                                &u,
                                                                &src,
                                                                &ab_nested,
                                                                &sec_nested,
                                                                &recent_nested,
                                                                &tx_nested,
                                                            ) {
                                                                let _ = a2.SetHandled(true);
                                                                tx_nested.emit(
                                                                    AppEvent::OpenUrlInNewTab {
                                                                        url: u,
                                                                        from_tab_id: tab_id,
                                                                    },
                                                                );
                                                            }
                                                        }
                                                    }
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_nw2 = 0i64;
                                            let _ = wv.add_NewWindowRequested(&nw_nested, &mut t_nw2);

                                            // Deny sensitive device permissions inside transient auth popups.
                                            let perm_popup = PermissionRequestedEventHandler::create(
                                                Box::new(|_, pa| {
                                                    if let Some(a2) = pa {
                                                        let _ = a2.SetState(
                                                            COREWEBVIEW2_PERMISSION_STATE_DENY,
                                                        );
                                                    }
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_perm = 0i64;
                                            let _ = wv.add_PermissionRequested(&perm_popup, &mut t_perm);

                                            // Update titlebar continuously with real host so users can spot phishing.
                                            let sc_popup = SourceChangedEventHandler::create(
                                                Box::new(move |s, _| {
                                                    if let Some(w) = s {
                                                        let t = format_auth_popup_title(
                                                            &get_source_url(&w),
                                                            &get_title(&w),
                                                        );
                                                        set_auth_popup_title(popup_hwnd, &t);
                                                    }
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_sc = 0i64;
                                            let _ = wv.add_SourceChanged(&sc_popup, &mut t_sc);

                                            let tc_popup = DocumentTitleChangedEventHandler::create(
                                                Box::new(move |s, _| {
                                                    if let Some(w) = s {
                                                        let t = format_auth_popup_title(
                                                            &get_source_url(&w),
                                                            &get_title(&w),
                                                        );
                                                        set_auth_popup_title(popup_hwnd, &t);
                                                    }
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_tc = 0i64;
                                            let _ =
                                                wv.add_DocumentTitleChanged(&tc_popup, &mut t_tc);

                                            let wcr_popup = WindowCloseRequestedEventHandler::create(
                                                Box::new(move |_, _| {
                                                    destroy_auth_popup_hwnd(popup_hwnd);
                                                    Ok(())
                                                }),
                                            );
                                            let mut t_wcr = 0i64;
                                            let _ =
                                                wv.add_WindowCloseRequested(&wcr_popup, &mut t_wcr);

                                            attach_popup_download_handler(
                                                &wv,
                                                is_private,
                                                Arc::clone(&sec_c),
                                                tx_c.clone(),
                                            );

                                            let mut rc = RECT::default();
                                            let _ = GetClientRect(popup_hwnd, &mut rc);
                                            set_controller_bounds(
                                                &ctrl,
                                                (rc.right - rc.left).max(120),
                                                (rc.bottom - rc.top).max(80),
                                            );
                                            set_controller_visible(&ctrl, true);
                                            let _ = args_c.SetNewWindow(&wv);
                                            tx_c.emit(AppEvent::AuthPopupCreated {
                                                popup_id,
                                                hwnd: popup_hwnd,
                                                controller: ctrl,
                                            });
                                        } else {
                                            close_controller(ctrl);
                                            destroy_auth_popup_hwnd(popup_hwnd);
                                        }
                                    } else {
                                        destroy_auth_popup_hwnd(popup_hwnd);
                                    }
                                } else {
                                    destroy_auth_popup_hwnd(popup_hwnd);
                                }
                                let _ = args_c.SetHandled(true);
                                let _ = deferral_c.Complete();
                                Ok(())
                            }),
                        );
                        if create_controller_raw(
                            &env_nw,
                            popup_hwnd,
                            is_private,
                            profile_nw.as_deref(),
                            &handler,
                        )
                        .is_err()
                        {
                            destroy_auth_popup_hwnd(popup_hwnd);
                            let _ = a.SetHandled(true);
                            let _ = deferral.Complete();
                        }
                        return Ok(());
                    }
                }

                let _ = a.SetHandled(true);
                tx_nw.emit(AppEvent::OpenUrlInNewTab {
                    url: uri,
                    from_tab_id: tab_id,
                });
            }
        }
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = webview.add_NewWindowRequested(&nw_handler, &mut tok);
}

unsafe fn attach_cert_error_handler(webview: &ICoreWebView2, ctx: &TabEventContext) {
    let Ok(wv14) = webview.cast::<ICoreWebView2_14>() else {
        return;
    };
    let tab_id = ctx.tab_id;
    let tx_cert = ctx.tx.clone();
    let sec_cert = ctx.security_state.clone();
    let cert_handler = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |sender, args| {
        let Some(a) = args else { return Ok(()) };
        let mut status = Default::default();
        let _ = a.ErrorStatus(&mut status);
        let mut uri_pw = PWSTR::null();
        let req_uri = if a.RequestUri(&mut uri_pw).is_ok() {
            take_pwstr(uri_pw)
        } else {
            String::new()
        };
        let host = extract_host(&req_uri);
        let (allow, last_top_nav) = {
            let sec = sec_cert.read().unwrap_or_else(|e| e.into_inner());
            (
                sec.cert_bypass_hosts.contains(&host),
                sec.last_top_nav_url.get(&tab_id).cloned().unwrap_or_default(),
            )
        };
        let cur_src = sender.as_ref().map(get_source_url).unwrap_or_default();
        let is_top_level = last_top_nav.is_empty()
            || req_uri == last_top_nav
            || (!host.is_empty() && extract_host(&last_top_nav) == host)
            || (!cur_src.is_empty() && req_uri == cur_src);
        if allow {
            let _ = a.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW);
        } else {
            let _ = a.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL);
            // Only replace the page with a full-screen cert warning for top-level navigations.
            if is_top_level {
                let issuer = if let Ok(cert) = a.ServerCertificate() {
                    let mut iss_pw = PWSTR::null();
                    if cert.Issuer(&mut iss_pw).is_ok() {
                        take_pwstr(iss_pw)
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                tx_cert.emit(AppEvent::CertErrorDetected {
                    tab_id,
                    url: req_uri,
                    error_status: format!("{:?}", status),
                    issuer,
                });
            }
        }
        Ok(())
    }));
    let mut cert_tok = 0i64;
    let _ = wv14.add_ServerCertificateErrorDetected(&cert_handler, &mut cert_tok);
}

unsafe fn attach_process_failed_handler(webview: &ICoreWebView2, ctx: &TabEventContext) {
    let tab_id = ctx.tab_id;
    let tx_pf = ctx.tx.clone();
    let pf_handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
        let Some(a) = args else { return Ok(()) };
        let mut kind = Default::default();
        if a.ProcessFailedKind(&mut kind).is_err() {
            return Ok(());
        }
        let mut reason = Default::default();
        if let Ok(a2) = a.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
            let _ = a2.Reason(&mut reason);
        }
        let (kind_str, code) = if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
            let c = if reason == COREWEBVIEW2_PROCESS_FAILED_REASON_OUT_OF_MEMORY {
                "TAB_OUT_OF_MEMORY"
            } else {
                "TAB_CRASHED"
            };
            ("render_exited", c)
        } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE {
            ("render_unresponsive", "TAB_UNRESPONSIVE")
        } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
            ("browser_exited", "BROWSER_PROCESS_EXITED")
        } else {
            return Ok(());
        };
        let url = sender.as_ref().map(get_source_url).unwrap_or_default();
        tx_pf.emit(AppEvent::TabProcessFailed {
            tab_id,
            kind: kind_str.to_string(),
            code: code.to_string(),
            url,
        });
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = webview.add_ProcessFailed(&pf_handler, &mut tok);
}

unsafe fn attach_script_dialog_handler(webview: &ICoreWebView2, ctx: &TabEventContext) {
    let tab_id = ctx.tab_id;
    let tx_sd = ctx.tx.clone();
    let sd_handler = ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
        let Some(a) = args else { return Ok(()) };
        let mut uri_pw = PWSTR::null();
        let uri = if a.Uri(&mut uri_pw).is_ok() {
            take_pwstr(uri_pw)
        } else {
            String::new()
        };
        let mut kind = Default::default();
        let _ = a.Kind(&mut kind);
        let kind_str = if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT {
            "alert"
        } else if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM {
            "confirm"
        } else if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT {
            "prompt"
        } else if kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD {
            "beforeunload"
        } else {
            "alert"
        };
        let mut msg_pw = PWSTR::null();
        let message: String = if a.Message(&mut msg_pw).is_ok() {
            take_pwstr(msg_pw).chars().take(2000).collect()
        } else {
            String::new()
        };
        let mut def_pw = PWSTR::null();
        let default_text: String = if a.DefaultText(&mut def_pw).is_ok() {
            take_pwstr(def_pw).chars().take(1000).collect()
        } else {
            String::new()
        };
        if let Ok(deferral) = a.GetDeferral() {
            tx_sd.emit(AppEvent::ScriptDialogRequested {
                tab_id,
                uri,
                kind: kind_str.to_string(),
                message,
                default_text,
                args: a,
                deferral,
            });
        }
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = webview.add_ScriptDialogOpening(&sd_handler, &mut tok);
}

fn is_edge_context_menu_item(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "webcapture"
            | "screenshot"
            | "webselect"
            | "smartselect"
            | "readaloud"
            | "immersivereader"
            | "share"
            | "searchinsidebar"
            | "searchwebfor"
            | "askcopilot"
            | "copilot"
            | "discover"
            | "collections"
            | "addtocollections"
            | "drop"
            | "sendtodevices"
            | "qrcode"
            | "createqrcode"
            | "translate"
            | "minimenu"
            | "visualsearch"
            | "editimage"
            | "magnifyimage"
            | "copyimagetext"
            | "saveaspdf"
            | "moreactions"
            | "feedback"
            | "help"
            | "about"
            | "cast"
            | "openinedge"
            | "openlinkinedge"
            | "openlinkinapplicationguard"
            | "define"
            | "rewritewithcopilot"
            | "explainwithcopilot"
            | "summarize"
            | "print"
    )
}

unsafe fn clean_menu_collection(items: &ICoreWebView2ContextMenuItemCollection) -> bool {
    let mut removed_print = false;
    let mut count = 0u32;
    if items.Count(&mut count).is_err() {
        return false;
    }
    for idx in (0..count).rev() {
        let Ok(item) = items.GetValueAtIndex(idx) else {
            continue;
        };
        let mut name_pw = PWSTR::null();
        let name = if item.Name(&mut name_pw).is_ok() {
            take_pwstr(name_pw)
        } else {
            String::new()
        };
        if is_edge_context_menu_item(&name) {
            if name.trim().eq_ignore_ascii_case("print") {
                removed_print = true;
            }
            let _ = items.RemoveValueAtIndex(idx);
            continue;
        }
        let mut kind = Default::default();
        if item.Kind(&mut kind).is_ok() && kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU {
            if let Ok(children) = item.Children() {
                if clean_menu_collection(&children) {
                    removed_print = true;
                }
                let mut child_count = 0u32;
                if children.Count(&mut child_count).is_ok() && child_count == 0 {
                    let _ = items.RemoveValueAtIndex(idx);
                }
            }
        }
    }

    let mut clean_count = 0u32;
    if items.Count(&mut clean_count).is_err() || clean_count == 0 {
        return removed_print;
    }
    let mut prev_was_sep = true;
    let mut i = 0u32;
    while i < clean_count {
        let Ok(item) = items.GetValueAtIndex(i) else {
            i += 1;
            continue;
        };
        let mut kind = Default::default();
        let is_sep =
            item.Kind(&mut kind).is_ok() && kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR;
        if is_sep && prev_was_sep {
            let _ = items.RemoveValueAtIndex(i);
            clean_count -= 1;
            continue;
        }
        prev_was_sep = is_sep;
        i += 1;
    }
    while clean_count > 0 {
        let Ok(last) = items.GetValueAtIndex(clean_count - 1) else {
            break;
        };
        let mut kind = Default::default();
        if last.Kind(&mut kind).is_ok() && kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR {
            let _ = items.RemoveValueAtIndex(clean_count - 1);
            clean_count -= 1;
        } else {
            break;
        }
    }
    removed_print
}

unsafe fn insert_custom_menu_item(
    env9: &ICoreWebView2Environment9,
    items: &ICoreWebView2ContextMenuItemCollection,
    insert_idx: &mut u32,
    label: &str,
    on_select: impl Fn() + 'static,
) {
    let label_w = HSTRING::from(label);
    if let Ok(item) = env9.CreateContextMenuItem(
        PCWSTR(label_w.as_ptr()),
        None,
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    ) {
        let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            on_select();
            Ok(())
        }));
        let mut tok = 0i64;
        if item.add_CustomItemSelected(&handler, &mut tok).is_ok()
            && items.InsertValueAtIndex(*insert_idx, &item).is_ok()
        {
            *insert_idx += 1;
        }
    }
}

unsafe fn insert_menu_separator(
    env9: &ICoreWebView2Environment9,
    items: &ICoreWebView2ContextMenuItemCollection,
    insert_idx: &mut u32,
) {
    let empty = HSTRING::new();
    if let Ok(sep) = env9.CreateContextMenuItem(
        PCWSTR(empty.as_ptr()),
        None,
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
    ) {
        if items.InsertValueAtIndex(*insert_idx, &sep).is_ok() {
            *insert_idx += 1;
        }
    }
}

fn is_navigable_selected_url(sel: &str) -> bool {
    let trimmed = sel.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    if trimmed.contains("://") {
        if let Ok(parsed) = url::Url::parse(trimmed) {
            if matches!(parsed.scheme(), "http" | "https")
                && parsed.host_str().is_some_and(|h| !h.is_empty())
            {
                return !is_virtual_host_url(trimmed);
            }
        }
        return false;
    }
    looks_like_url(trimmed)
}

unsafe fn attach_context_menu_handler(
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    tab_id: u64,
    is_private: bool,
    security_state: Option<Arc<RwLock<RuntimeSecurityState>>>,
    tx: EventSender,
) {
    let Ok(wv11) = webview.cast::<ICoreWebView2_11>() else {
        return;
    };
    let env9 = env.cast::<ICoreWebView2Environment9>().ok();
    let cm_handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(a) = args else { return Ok(()) };
        let Ok(items) = a.MenuItems() else {
            return Ok(());
        };
        let removed_print = clean_menu_collection(&items);

        if tab_id != 0 {
            if let (Some(env9_ref), Ok(target)) = (env9.as_ref(), a.ContextMenuTarget()) {
                let (is_en, engine_id) = match &security_state {
                    Some(sec) => {
                        let guard = sec.read().unwrap_or_else(|e| e.into_inner());
                        (guard.language_en, guard.search_engine.clone())
                    }
                    None => (false, "google".to_string()),
                };
                let mut insert_idx = 0u32;

                let mut has_sel = windows_core::BOOL(0);
                let has_selection =
                    target.HasSelection(&mut has_sel).is_ok() && has_sel.as_bool();
                if has_selection {
                    let mut sel_pw = PWSTR::null();
                    if target.SelectionText(&mut sel_pw).is_ok() {
                        let sel = take_pwstr(sel_pw).trim().to_string();
                        if !sel.is_empty() {
                            let snippet: String = sel.chars().take(28).collect();
                            let ellipsis = if sel.chars().count() > 28 { "…" } else { "" };
                            let engine_lbl = search_engine_label(&engine_id);
                            let label = if is_en {
                                format!("Search {} for \"{}{}\"", engine_lbl, snippet, ellipsis)
                            } else {
                                format!("Tìm kiếm \"{}{}\" với {}", snippet, ellipsis, engine_lbl)
                            };
                            let tx_s = tx.clone();
                            let query: String = sel.chars().take(500).collect();
                            insert_custom_menu_item(env9_ref, &items, &mut insert_idx, &label, move || {
                                tx_s.emit(AppEvent::ContextMenuSearch {
                                    query: query.clone(),
                                    from_tab_id: tab_id,
                                });
                            });

                            if is_navigable_selected_url(&sel) {
                                let go_label = if is_en {
                                    format!("Go to \"{}{}\"", snippet, ellipsis)
                                } else {
                                    format!("Đi tới \"{}{}\"", snippet, ellipsis)
                                };
                                let tx_go = tx.clone();
                                let url_go: String = sel.chars().take(500).collect();
                                insert_custom_menu_item(
                                    env9_ref,
                                    &items,
                                    &mut insert_idx,
                                    &go_label,
                                    move || {
                                        tx_go.emit(AppEvent::PageContextCommand {
                                            action: PageContextAction::GoToUrlNewTab,
                                            url: url_go.clone(),
                                            tab_id,
                                        });
                                    },
                                );
                            }
                        }
                    }
                }

                let mut has_link_b = windows_core::BOOL(0);
                let has_link = target.HasLinkUri(&mut has_link_b).is_ok() && has_link_b.as_bool();
                if has_link {
                    let mut link_pw = PWSTR::null();
                    if target.LinkUri(&mut link_pw).is_ok() {
                        let link_uri = take_pwstr(link_pw);
                        if (link_uri.starts_with("http://") || link_uri.starts_with("https://"))
                            && !is_virtual_host_url(&link_uri)
                        {
                            let mut link_actions: Vec<(&str, &str, PageContextAction)> = vec![
                                (
                                    "Open link in background tab",
                                    "Mở liên kết trong tab nền",
                                    PageContextAction::OpenLinkBgTab,
                                ),
                                (
                                    "Open link in private tab",
                                    "Mở liên kết trong tab riêng tư",
                                    PageContextAction::OpenLinkPrivateTab,
                                ),
                            ];
                            if !is_private {
                                link_actions.push((
                                    "Open link in Side Panel",
                                    "Mở liên kết trong Bảng web",
                                    PageContextAction::OpenLinkSidePanel,
                                ));
                            }
                            link_actions.push((
                                "Copy clean link",
                                "Sao chép liên kết sạch",
                                PageContextAction::CopyCleanLink,
                            ));
                            // Insert Glance right after Private tab (non-private tabs only)
                            for (idx_a, (en_lbl, vi_lbl, action)) in link_actions.iter().enumerate() {
                                let lbl = if is_en { *en_lbl } else { *vi_lbl };
                                let tx_c = tx.clone();
                                let u_c = link_uri.clone();
                                let act = *action;
                                insert_custom_menu_item(env9_ref, &items, &mut insert_idx, lbl, move || {
                                    tx_c.emit(AppEvent::PageContextCommand {
                                        action: act,
                                        url: u_c.clone(),
                                        tab_id,
                                    });
                                });
                                if idx_a == 1 && !is_private {
                                    let glance_lbl = if is_en {
                                        "Open link in Glance"
                                    } else {
                                        "Mở liên kết trong Glance"
                                    };
                                    let tx_g = tx.clone();
                                    let u_g = link_uri.clone();
                                    insert_custom_menu_item(
                                        env9_ref,
                                        &items,
                                        &mut insert_idx,
                                        glance_lbl,
                                        move || {
                                            tx_g.emit(AppEvent::OpenGlance { url: u_g.clone() });
                                        },
                                    );
                                }
                            }
                        }
                    }
                }

                let mut target_kind = Default::default();
                let _ = target.Kind(&mut target_kind);
                if target_kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE {
                    let mut has_src = windows_core::BOOL(0);
                    if target.HasSourceUri(&mut has_src).is_ok() && has_src.as_bool() {
                        let mut src_pw = PWSTR::null();
                        if target.SourceUri(&mut src_pw).is_ok() {
                            let src_uri = take_pwstr(src_pw);
                            if (src_uri.starts_with("http://") || src_uri.starts_with("https://"))
                                && !is_virtual_host_url(&src_uri)
                            {
                                let lbl = if is_en {
                                    "Open image in new tab"
                                } else {
                                    "Mở ảnh trong tab mới"
                                };
                                let tx_img = tx.clone();
                                insert_custom_menu_item(env9_ref, &items, &mut insert_idx, lbl, move || {
                                    tx_img.emit(AppEvent::PageContextCommand {
                                        action: PageContextAction::OpenImageNewTab,
                                        url: src_uri.clone(),
                                        tab_id,
                                    });
                                });
                            }
                        }
                    }
                }

                let mut is_editable_b = windows_core::BOOL(0);
                let is_editable =
                    target.IsEditable(&mut is_editable_b).is_ok() && is_editable_b.as_bool();
                if target_kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE
                    && !is_editable
                    && !has_link
                    && !has_selection
                {
                    let mut page_pw = PWSTR::null();
                    let page_uri = if target.PageUri(&mut page_pw).is_ok() {
                        take_pwstr(page_pw)
                    } else {
                        String::new()
                    };
                    if (page_uri.starts_with("http://") || page_uri.starts_with("https://"))
                        && !is_virtual_host_url(&page_uri)
                    {
                        let page_actions: [(&str, &str, PageContextAction); 6] = [
                            (
                                "Bookmark this page",
                                "Lưu / bỏ dấu trang này",
                                PageContextAction::BookmarkPage,
                            ),
                            (
                                "Copy clean page URL",
                                "Sao chép URL sạch",
                                PageContextAction::CopyPageCleanUrl,
                            ),
                            (
                                "Copy Markdown link",
                                "Sao chép liên kết Markdown",
                                PageContextAction::CopyPageMarkdown,
                            ),
                            (
                                "Reader Mode",
                                "Chế độ đọc",
                                PageContextAction::ToggleReaderMode,
                            ),
                            (
                                "Capture screenshot",
                                "Chụp ảnh màn hình",
                                PageContextAction::CaptureScreenshot,
                            ),
                            (
                                "Duplicate tab",
                                "Nhân đôi tab",
                                PageContextAction::DuplicateTab,
                            ),
                        ];
                        for (en_lbl, vi_lbl, action) in page_actions {
                            let lbl = if is_en { en_lbl } else { vi_lbl };
                            let tx_p = tx.clone();
                            let u_p = page_uri.clone();
                            insert_custom_menu_item(env9_ref, &items, &mut insert_idx, lbl, move || {
                                tx_p.emit(AppEvent::PageContextCommand {
                                    action,
                                    url: u_p.clone(),
                                    tab_id,
                                });
                            });
                        }
                    }
                }

                if insert_idx > 0 {
                    let mut cnt = 0u32;
                    if items.Count(&mut cnt).is_ok() && cnt > insert_idx {
                        insert_menu_separator(env9_ref, &items, &mut insert_idx);
                    }
                }

                if removed_print {
                    let label = if is_en { "Print..." } else { "In..." };
                    let label_w = HSTRING::from(label);
                    if let Ok(item) = env9_ref.CreateContextMenuItem(
                        PCWSTR(label_w.as_ptr()),
                        None,
                        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                    ) {
                        let tx_p = tx.clone();
                        let p_handler =
                            CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                                tx_p.emit(AppEvent::TriggerSystemPrint { tab_id });
                                Ok(())
                            }));
                        let mut t = 0i64;
                        let mut cnt = 0u32;
                        if item.add_CustomItemSelected(&p_handler, &mut t).is_ok()
                            && items.Count(&mut cnt).is_ok()
                        {
                            let _ = items.InsertValueAtIndex(cnt, &item);
                        }
                    }
                }
            }
        }
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = wv11.add_ContextMenuRequested(&cm_handler, &mut tok);
}

unsafe fn attach_media_favicon_handlers(webview: &ICoreWebView2, ctx: &TabEventContext) {
    let tab_id = ctx.tab_id;
    let mut tok = 0i64;

    let tx_fs = ctx.tx.clone();
    let fs_handler =
        ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let mut fs = windows_core::BOOL(0);
                let _ = wv.ContainsFullScreenElement(&mut fs);
                tx_fs.emit(AppEvent::HtmlFullscreenChanged(fs.as_bool()));
            }
            Ok(())
        }));
    let _ = webview.add_ContainsFullScreenElementChanged(&fs_handler, &mut tok);

    if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
        let tx_m = ctx.tx.clone();
        let m_handler = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                    let mut muted = windows_core::BOOL(0);
                    let _ = w8.IsMuted(&mut muted);
                    tx_m.emit(AppEvent::TabAudioChanged {
                        tab_id,
                        is_muted: Some(muted.as_bool()),
                        is_playing: None,
                    });
                }
            }
            Ok(())
        }));
        let _ = wv8.add_IsMutedChanged(&m_handler, &mut tok);

        let tx_a = ctx.tx.clone();
        let a_handler =
            IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                        let mut playing = windows_core::BOOL(0);
                        let _ = w8.IsDocumentPlayingAudio(&mut playing);
                        tx_a.emit(AppEvent::TabAudioChanged {
                            tab_id,
                            is_muted: None,
                            is_playing: Some(playing.as_bool()),
                        });
                    }
                }
                Ok(())
            }));
        let _ = wv8.add_IsDocumentPlayingAudioChanged(&a_handler, &mut tok);
    }

    if let Ok(wv15) = webview.cast::<ICoreWebView2_15>() {
        let tx_fav = ctx.tx.clone();
        let fav_handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                if let Ok(w15) = wv.cast::<ICoreWebView2_15>() {
                    let mut pw = PWSTR::null();
                    if w15.FaviconUri(&mut pw).is_ok() {
                        let favicon_url = take_pwstr(pw);
                        tx_fav.emit(AppEvent::TabFaviconChanged {
                            tab_id,
                            favicon_url,
                        });
                    }
                }
            }
            Ok(())
        }));
        let _ = wv15.add_FaviconChanged(&fav_handler, &mut tok);
    }
}

fn unique_download_path(dir: &std::path::Path, filename: &str) -> std::path::PathBuf {
    let clean = std::path::Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    let candidate = dir.join(clean);
    if !candidate.exists() {
        return candidate;
    }
    let stem = std::path::Path::new(clean)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = std::path::Path::new(clean)
        .extension()
        .and_then(|s| s.to_str());
    for i in 1..1000u32 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{} ({}).{}", stem, i, e),
            _ => format!("{} ({})", stem, i),
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
    }
    candidate
}

static NEXT_DL_ID: AtomicU64 = AtomicU64::new(1);

pub fn seed_next_download_id(min_next: u64) {
    NEXT_DL_ID.fetch_max(min_next.max(1), Ordering::Relaxed);
}

pub fn attach_download_operation_handlers(
    op: &ICoreWebView2DownloadOperation,
    tx: EventSender,
) -> (u64, i64) {
    let dl_id = NEXT_DL_ID.fetch_add(1, Ordering::Relaxed);
    let mut total = 0i64;
    unsafe {
        let _ = op.TotalBytesToReceive(&mut total);

        let tx_bytes = tx.clone();
        let bytes_handler = BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
            emit_download_progress(dl_id, sender.as_ref(), &tx_bytes);
            Ok(())
        }));
        let mut t1 = 0i64;
        let _ = op.add_BytesReceivedChanged(&bytes_handler, &mut t1);

        let tx_state = tx;
        let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
            emit_download_progress(dl_id, sender.as_ref(), &tx_state);
            Ok(())
        }));
        let mut t2 = 0i64;
        let _ = op.add_StateChanged(&state_handler, &mut t2);
    }
    (dl_id, total)
}

unsafe fn attach_popup_download_handler(
    webview: &ICoreWebView2,
    is_private: bool,
    sec_dl: Arc<RwLock<RuntimeSecurityState>>,
    tx_dl: EventSender,
) {
    attach_download_handler_inner(webview, is_private, sec_dl, tx_dl);
}

unsafe fn attach_download_handler(webview: &ICoreWebView2, ctx: &TabEventContext) {
    attach_download_handler_inner(
        webview,
        ctx.is_private,
        Arc::clone(&ctx.security_state),
        ctx.tx.clone(),
    );
}

unsafe fn attach_download_handler_inner(
    webview: &ICoreWebView2,
    is_private: bool,
    sec_dl: Arc<RwLock<RuntimeSecurityState>>,
    tx_dl: EventSender,
) {
    let Ok(wv4) = webview.cast::<ICoreWebView2_4>() else {
        return;
    };
    let dl_handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let Some(a) = args else { return Ok(()) };
        let _ = a.SetHandled(true);
        let op = a.DownloadOperation()?;

        let mut uri_pw = PWSTR::null();
        let _ = op.Uri(&mut uri_pw);
        let url = take_pwstr(uri_pw);

        let mut path_pw = PWSTR::null();
        let _ = a.ResultFilePath(&mut path_pw);
        let mut save_path = take_pwstr(path_pw);

        let (guard_enabled, custom_dir, ask_save) = {
            let guard = sec_dl.read().unwrap_or_else(|e| e.into_inner());
            (
                guard.download_guard_enabled,
                guard.download_dir.clone(),
                guard.ask_where_to_save,
            )
        };

        let orig_fname = std::path::Path::new(&save_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
            .to_string();

        if ask_save {
            let initial_dir = if !custom_dir.trim().is_empty()
                && std::path::Path::new(custom_dir.trim()).is_dir()
            {
                custom_dir
            } else {
                std::path::Path::new(&save_path)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            };
            if let Ok(deferral) = a.GetDeferral() {
                tx_dl.emit(AppEvent::DownloadSavePromptRequested {
                    is_private,
                    url,
                    default_name: orig_fname,
                    initial_dir,
                    operation: op,
                    args: a,
                    deferral,
                });
                return Ok(());
            }
        } else if !custom_dir.trim().is_empty() {
            let dir_path = std::path::Path::new(custom_dir.trim());
            if dir_path.is_dir() {
                let target = unique_download_path(dir_path, &orig_fname);
                let w = HSTRING::from(target.to_string_lossy().as_ref());
                if a.SetResultFilePath(PCWSTR(w.as_ptr())).is_ok() {
                    save_path = target.to_string_lossy().to_string();
                }
            }
        }

        // Synchronously pause risky downloads inside DownloadStarting so small payloads cannot finish first
        let risk = assess_download_risk(&url, &save_path);
        if guard_enabled && risk.level != "safe" {
            let _ = op.Pause();
        }

        let (dl_id, total) = attach_download_operation_handlers(&op, tx_dl.clone());
        tx_dl.emit(AppEvent::DownloadStarted {
            id: dl_id,
            url,
            save_path,
            total_bytes: total,
            is_private,
            operation: op,
        });
        Ok(())
    }));
    let mut tok = 0i64;
    let _ = wv4.add_DownloadStarting(&dl_handler, &mut tok);
}

unsafe fn emit_download_progress(
    dl_id: u64,
    sender: Option<&ICoreWebView2DownloadOperation>,
    tx: &EventSender,
) {
    let Some(d) = sender else { return };
    let mut recv = 0i64;
    let mut tot = 0i64;
    let mut state = Default::default();
    let mut can_resume = windows_core::BOOL(0);
    let _ = d.BytesReceived(&mut recv);
    let _ = d.TotalBytesToReceive(&mut tot);
    let _ = d.State(&mut state);
    let _ = d.CanResume(&mut can_resume);

    let state_str = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "completed"
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        if can_resume.as_bool() {
            "paused"
        } else {
            "interrupted"
        }
    } else {
        "in_progress"
    };
    tx.emit(AppEvent::DownloadProgress {
        id: dl_id,
        received_bytes: recv,
        total_bytes: tot,
        state: state_str.to_string(),
        can_resume: can_resume.as_bool(),
    });
}

fn map_permission_kind(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<&'static str> {
    if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
        Some("camera")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
        Some("microphone")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION {
        Some("geolocation")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
        Some("notifications")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
        Some("clipboard_read")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
        Some("autoplay")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS {
        Some("local_fonts")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES {
        Some("midi")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS {
        Some("sensors")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE {
        Some("file_read_write")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS {
        Some("multiple_automatic_downloads")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT {
        Some("window_management")
    } else {
        None
    }
}

fn map_resource_context(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        "document"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        "stylesheet"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        "script"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        "image"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        "font"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST {
        "xhr"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH {
        "fetch"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        "media"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET {
        "websocket"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING {
        "ping"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::{is_navigable_selected_url, seed_next_download_id, urls_match_top_nav, NEXT_DL_ID};
    use std::sync::atomic::Ordering;

    #[test]
    fn test_is_navigable_selected_url() {
        assert!(is_navigable_selected_url("https://github.com/rust-lang/rust"));
        assert!(is_navigable_selected_url("http://example.com/test?a=1"));
        assert!(is_navigable_selected_url("github.com/rust-lang/rust"));
        assert!(!is_navigable_selected_url("https://ferox.app/settings.html"));
        assert!(!is_navigable_selected_url("file:///C:/Windows/System32"));
        assert!(!is_navigable_selected_url("javascript:alert(1)"));
        assert!(!is_navigable_selected_url("hello world"));
        assert!(!is_navigable_selected_url(""));
    }

    #[test]
    fn test_urls_match_top_nav() {
        assert!(urls_match_top_nav(
            "https://example.com/page",
            "https://example.com/page"
        ));
        assert!(urls_match_top_nav(
            "https://example.com/page",
            "https://example.com/page#section"
        ));
        assert!(urls_match_top_nav(
            "https://example.com/",
            "https://example.com"
        ));
        assert!(!urls_match_top_nav(
            "https://ads.tracker.net/frame",
            "https://example.com/page"
        ));
        assert!(!urls_match_top_nav("https://example.com/", ""));
    }

    #[test]
    fn test_seed_next_download_id_monotonic() {
        seed_next_download_id(0);
        assert!(NEXT_DL_ID.load(Ordering::Relaxed) >= 1);
        seed_next_download_id(42);
        assert!(NEXT_DL_ID.load(Ordering::Relaxed) >= 42);
        seed_next_download_id(10);
        assert!(NEXT_DL_ID.load(Ordering::Relaxed) >= 42);
    }
}
