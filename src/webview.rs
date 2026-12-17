use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2BrowserExtension,
    ICoreWebView2Controller, ICoreWebView2DownloadOperation, ICoreWebView2Environment,
    ICoreWebView2Environment10, ICoreWebView2EnvironmentOptions, ICoreWebView2Profile2,
    ICoreWebView2Profile7, ICoreWebView2_15, ICoreWebView2_19, ICoreWebView2_2, ICoreWebView2_3,
    ICoreWebView2_4, ICoreWebView2_8, COREWEBVIEW2_BROWSING_DATA_KINDS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DEFAULT, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    take_pwstr, wait_with_pump, AcceleratorKeyPressedEventHandler,
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, BrowserExtensionEnableCompletedHandler,
    BrowserExtensionRemoveCompletedHandler, BytesReceivedChangedEventHandler,
    CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler,
    ContainsFullScreenElementChangedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    ExecuteScriptCompletedHandler, FaviconChangedEventHandler, FocusChangedEventHandler,
    GetCookiesCompletedHandler, HistoryChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
    SourceChangedEventHandler, StateChangedEventHandler, TrySuspendCompletedHandler,
    WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PostMessageW};
use windows_core::{w, HSTRING, Interface, PCWSTR, PWSTR};

use crate::adblock_engine::{extract_host, AdblockEngine};
use crate::app::{AppEvent, ExtensionRuntime};
use crate::media_bridge::RawMediaSnapshot;
use crate::window::{modifier_state, WM_APP_EVENT};
use crate::youtube_adblock::is_youtube_host;

pub const VIRTUAL_HOST: &str = "ferox.app";

pub fn create_environment(user_data_dir: &Path) -> Result<ICoreWebView2Environment, String> {
    let _ = std::fs::create_dir_all(user_data_dir);
    let options_impl = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options_impl.set_are_browser_extensions_enabled(true);
        options_impl.set_enable_tracking_prevention(false);
        options_impl.set_additional_browser_arguments(
            "--disable-background-networking --disable-component-update --disable-domain-reliability --disable-breakpad --disable-sync --disable-default-apps --no-pings --disable-features=MediaRouter,OptimizationHints,Translate,PreloadMediaEngagementData,CalculateNativeWinOcclusion --enable-features=BackForwardCache,UseEcoQoSForBackgroundProcess --renderer-process-limit=12".to_string(),
        );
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
        if private || profile_name.is_some() {
            if let Ok(env10) = env.cast::<ICoreWebView2Environment10>() {
                let opts = env10
                    .CreateCoreWebView2ControllerOptions()
                    .map_err(|e| format!("ControllerOptions lỗi: {:?}", e))?;
                if private {
                    let _ = opts.SetIsInPrivateModeEnabled(true);
                }
                if let Some(pname) = profile_name {
                    let pw = HSTRING::from(pname);
                    let _ = opts.SetProfileName(PCWSTR(pw.as_ptr()));
                }
                env10
                    .CreateCoreWebView2ControllerWithOptions(parent, &opts, &handler)
                    .map_err(|e| format!("CreateControllerWithOptions lỗi: {:?}", e))?;
            } else {
                env.CreateCoreWebView2Controller(parent, &handler)
                    .map_err(|e| format!("CreateController lỗi: {:?}", e))?;
            }
        } else {
            env.CreateCoreWebView2Controller(parent, &handler)
                .map_err(|e| format!("CreateController lỗi: {:?}", e))?;
        }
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

pub fn create_controllers_batch(
    env: &ICoreWebView2Environment,
    requests: &[(HWND, bool)],
) -> Result<Vec<(ICoreWebView2Controller, ICoreWebView2)>, String> {
    let env10 = env.cast::<ICoreWebView2Environment10>().ok();
    let mut receivers = Vec::with_capacity(requests.len());

    for &(parent, private) in requests {
        let (tx, rx) = mpsc::channel();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |res, ctrl| {
                let _ = tx.send(res.and_then(|()| ctrl.ok_or_else(windows_core::Error::empty)));
                Ok(())
            },
        ));
        unsafe {
            if private {
                if let Some(ref e10) = env10 {
                    let opts = e10
                        .CreateCoreWebView2ControllerOptions()
                        .map_err(|e| format!("ControllerOptions lỗi: {:?}", e))?;
                    let _ = opts.SetIsInPrivateModeEnabled(true);
                    e10.CreateCoreWebView2ControllerWithOptions(parent, &opts, &handler)
                        .map_err(|e| format!("CreateControllerWithOptions lỗi: {:?}", e))?;
                } else {
                    env.CreateCoreWebView2Controller(parent, &handler)
                        .map_err(|e| format!("CreateController lỗi: {:?}", e))?;
                }
            } else {
                env.CreateCoreWebView2Controller(parent, &handler)
                    .map_err(|e| format!("CreateController lỗi: {:?}", e))?;
            }
        }
        receivers.push(rx);
    }

    let mut out = Vec::with_capacity(receivers.len());
    for rx in receivers {
        let controller = wait_with_pump(rx)
            .map_err(|e| format!("Chờ WebView2 Controller thất bại: {:?}", e))?
            .map_err(|e| format!("WebView2 Controller lỗi: {:?}", e))?;
        let webview = unsafe {
            controller
                .CoreWebView2()
                .map_err(|e| format!("CoreWebView2 lỗi: {:?}", e))?
        };
        out.push((controller, webview));
    }
    Ok(out)
}

pub fn configure_virtual_host(webview: &ICoreWebView2, ui_dir: &Path) {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let host = HSTRING::from(VIRTUAL_HOST);
            let folder = HSTRING::from(ui_dir.to_string_lossy().as_ref());
            let _ = wv3.SetVirtualHostNameToFolderMapping(
                PCWSTR(host.as_ptr()),
                PCWSTR(folder.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            );
        }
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

pub fn try_suspend_webview(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = wv3.TrySuspend(&handler);
        }
    }
}

pub fn resume_webview(webview: &ICoreWebView2) {
    unsafe {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let _ = wv3.Resume();
        }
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

pub fn execute_script(webview: &ICoreWebView2, script: &str) {
    unsafe {
        let w = HSTRING::from(script);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = webview.ExecuteScript(PCWSTR(w.as_ptr()), &handler);
    }
}

pub fn execute_find_in_page(
    webview: &ICoreWebView2,
    script: &str,
    query: String,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    unsafe {
        let w = HSTRING::from(script);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, res_str| {
            if hr.is_ok() {
                let found = res_str.trim() == "true";
                let _ = tx.send(AppEvent::FindResult {
                    query: query.clone(),
                    found,
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.ExecuteScript(PCWSTR(w.as_ptr()), &handler);
    }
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

pub fn attach_accelerator_handler(
    controller: &ICoreWebView2Controller,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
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
            if is_browser_shortcut(vk, ctrl, shift, alt) {
                let _ = args.SetHandled(true);
                let _ = tx.send(AppEvent::Shortcut {
                    vk,
                    ctrl,
                    shift,
                    alt,
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
    }
}

fn is_browser_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
    match (ctrl, shift, alt, vk) {
        (true, false, false, 0x54) => true, // Ctrl+T
        (true, false, false, 0x57) => true, // Ctrl+W
        (true, true, false, 0x54) => true,  // Ctrl+Shift+T
        (true, true, false, 0x4E) => true,  // Ctrl+Shift+N
        (true, false, false, 0x4C) => true, // Ctrl+L
        (true, false, false, 0x46) => true, // Ctrl+F
        (true, false, false, 0x48) => true, // Ctrl+H
        (true, false, false, 0x4A) => true, // Ctrl+J
        (true, false, false, 0x44) => true, // Ctrl+D
        (true, true, false, 0x4F) => true,  // Ctrl+Shift+O
        (true, true, false, 0x42) => true,  // Ctrl+Shift+B
        (true, false, false, 0x4B) => true, // Ctrl+K (Command Palette)
        (true, true, false, 0x50) => true,  // Ctrl+Shift+P (Command Palette)
        (true, true, false, 0x53) => true,  // Ctrl+Shift+S (Split View)
        (true, false, true, 0x53) => true,  // Ctrl+Alt+S (Toggle sidebar)
        (true, false, true, 0x54) => true,  // Ctrl+Alt+T (Toggle auto-hide top bar)
        (true, false, true, 0x52) => true,  // Ctrl+Alt+R (Toggle Reader Mode)
        (true, true, false, 0x58) => true,  // Ctrl+Shift+X (Screenshot)
        (true, false, true, 0x50) => true,  // Ctrl+Alt+P (Toggle Side Web Panel)
        (true, true, false, 0x4D) => true,  // Ctrl+Shift+M (Media Controls)
        (true, true, false, 0x43) => true,  // Ctrl+Shift+C (Copy Clean URL)
        (false, false, true, 0x50) => true, // Alt+P (Toggle Video Miniplayer)
        (true, false, true, 0x25) => true,  // Ctrl+Alt+Left (Prev workspace)
        (true, false, true, 0x27) => true,  // Ctrl+Alt+Right (Next workspace)
        (true, false, false, 0x31..=0x39) => true, // Ctrl+1..9
        (true, false, false, 0x09) => true, // Ctrl+Tab
        (true, true, false, 0x09) => true,  // Ctrl+Shift+Tab
        (true, _, false, 0xBB) => true,     // Ctrl++
        (true, _, false, 0x6B) => true,     // Ctrl+Numpad+
        (true, _, false, 0xBD) => true,     // Ctrl+-
        (true, _, false, 0x6D) => true,     // Ctrl+Numpad-
        (true, false, false, 0x30) => true, // Ctrl+0
        (true, false, false, 0x60) => true, // Ctrl+Numpad0
        (true, false, false, 0x50) => true, // Ctrl+P
        (true, false, false, 0x52) => true, // Ctrl+R
        (true, true, false, 0x49) => true,  // Ctrl+Shift+I
        (false, false, false, 0x74) => true, // F5
        (false, false, false, 0x7A) => true, // F11
        (false, false, false, 0x7B) => true, // F12
        (false, false, true, 0x25) => true, // Alt+Left
        (false, false, true, 0x27) => true, // Alt+Right
        (false, false, false, 0x1B) => true, // Esc
        _ => false,
    }
}

#[derive(serde::Deserialize)]
struct MiniplayerBridgeMsg {
    ferox_mp_nonce: u64,
    act: String,
}

#[derive(serde::Deserialize)]
struct GlanceBridgeMsg {
    ferox_glance_url: String,
}

pub fn attach_tab_message_handler(
    tab_id: u64,
    webview: &ICoreWebView2,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(wv) = sender else { return Ok(()) };
        let src = get_source_url(&wv);
        unsafe {
            let mut pw = PWSTR::null();
            if args.WebMessageAsJson(&mut pw).is_ok() {
                let json = take_pwstr(pw);
                if src.starts_with(&format!("https://{}/", VIRTUAL_HOST)) {
                    let _ = tx.send(AppEvent::WebMessage {
                        source_tag: "tab",
                        json,
                    });
                    let _ = PostMessageW(
                        Some(hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
                } else if let Ok(msg) = serde_json::from_str::<MiniplayerBridgeMsg>(&json) {
                    if msg.ferox_mp_nonce != 0 {
                        let _ = tx.send(AppEvent::MiniplayerBridge {
                            tab_id,
                            nonce: msg.ferox_mp_nonce,
                            act: msg.act,
                        });
                        let _ = PostMessageW(
                            Some(hwnd_main),
                            WM_APP_EVENT,
                            Default::default(),
                            Default::default(),
                        );
                    }
                } else if let Ok(msg) = serde_json::from_str::<GlanceBridgeMsg>(&json) {
                    let clean = msg.ferox_glance_url.trim();
                    if (clean.starts_with("http://") || clean.starts_with("https://"))
                        && clean.len() <= 4096
                    {
                        let _ = tx.send(AppEvent::OpenGlance {
                            url: clean.to_string(),
                        });
                        let _ = PostMessageW(
                            Some(hwnd_main),
                            WM_APP_EVENT,
                            Default::default(),
                            Default::default(),
                        );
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
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    source_tag: &'static str,
) {
    let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(wv) = sender else { return Ok(()) };
        let src = get_source_url(&wv);
        if !src.starts_with(&format!("https://{}/", VIRTUAL_HOST)) {
            return Ok(());
        }
        unsafe {
            let mut pw = PWSTR::null();
            if args.WebMessageAsJson(&mut pw).is_ok() {
                let json = take_pwstr(pw);
                let _ = tx.send(AppEvent::WebMessage {
                    source_tag,
                    json,
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = 0i64;
        let _ = webview.add_WebMessageReceived(&handler, &mut token);
    }
}

#[allow(clippy::too_many_arguments)]
fn attach_adblock_handlers(
    tab_id: u64,
    webview: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    adblock: Arc<RwLock<AdblockEngine>>,
    adblock_enabled_flag: Arc<AtomicBool>,
    adblock_event_pending: Arc<AtomicBool>,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    unsafe {
        let _ = webview.AddWebResourceRequestedFilter(
            w!("http://*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        );
        let _ = webview.AddWebResourceRequestedFilter(
            w!("https://*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        );

        let ab_req = adblock.clone();
        let ab_enabled = adblock_enabled_flag;
        let ab_evt_pending = adblock_event_pending;
        let env_req = env.clone();
        let tx_req = tx;
        let req_handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            if !ab_enabled.load(Ordering::Relaxed) {
                return Ok(());
            }
            let Some(args) = args else { return Ok(()) };
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            let _ = args.ResourceContext(&mut ctx);
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                return Ok(());
            }

            let req = args.Request()?;
            let mut uri_pw = PWSTR::null();
            req.Uri(&mut uri_pw)?;
            let uri = take_pwstr(uri_pw);
            if uri.starts_with("https://ferox.app/") {
                return Ok(());
            }

            let res_type = map_resource_context(ctx);
            let source_url = sender
                .as_ref()
                .map(get_source_url)
                .unwrap_or_default();
            if source_url.starts_with("https://ferox.app/") {
                return Ok(());
            }

            let matched_filter = {
                let guard = ab_req.read().unwrap();
                guard.check_request_readonly(&uri, &source_url, res_type)
            };

            if let Some(filter_str) = matched_filter {
                {
                    let mut guard = ab_req.write().unwrap();
                    guard.record_blocked(tab_id, &uri, &source_url, res_type, filter_str);
                }
                let src_host = extract_host(&source_url);
                let resp_res = if is_youtube_host(&src_host) {
                    let headers = match res_type {
                        "script" => w!("Content-Type: application/javascript\r\n"),
                        "xhr" | "fetch" => w!("Content-Type: application/json\r\n"),
                        _ => w!("Content-Type: text/plain\r\n"),
                    };
                    env_req.CreateWebResourceResponse(None, 200, w!("OK"), headers)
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
                    let _ = tx_req.send(AppEvent::AdBlocked);
                    let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                }
            }
            Ok(())
        }));
        let mut tok = 0i64;
        let _ = webview.add_WebResourceRequested(&req_handler, &mut tok);

        let ab_dom = adblock;
        let dom_handler = DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
            let Some(wv) = sender else { return Ok(()) };
            let url = get_source_url(&wv);
            let css = {
                let guard = ab_dom.read().unwrap();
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

#[allow(clippy::too_many_arguments)]
pub fn wire_glance_events(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    env: &ICoreWebView2Environment,
    adblock: Arc<RwLock<AdblockEngine>>,
    adblock_enabled_flag: Arc<AtomicBool>,
    adblock_event_pending: Arc<AtomicBool>,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    attach_accelerator_handler(controller, tx.clone(), hwnd_main);
    attach_adblock_handlers(
        0,
        webview,
        env,
        adblock,
        adblock_enabled_flag,
        adblock_event_pending,
        tx.clone(),
        hwnd_main,
    );

    unsafe {
        let mut tok = 0i64;
        let tx_sc = tx.clone();
        let sc_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_sc.send(AppEvent::GlanceNavUpdated {
                    url: get_source_url(&wv),
                    title: get_title(&wv),
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.add_SourceChanged(&sc_handler, &mut tok);

        let tx_tc = tx.clone();
        let tc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_tc.send(AppEvent::GlanceNavUpdated {
                    url: get_source_url(&wv),
                    title: get_title(&wv),
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.add_DocumentTitleChanged(&tc_handler, &mut tok);

        let tx_nw = tx;
        let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut pw = PWSTR::null();
                if a.Uri(&mut pw).is_ok() {
                    let uri = take_pwstr(pw);
                    let _ = a.SetHandled(true);
                    let _ = tx_nw.send(AppEvent::OpenUrlInNewTab {
                        url: uri,
                        from_tab_id: 0,
                    });
                    let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                }
            }
            Ok(())
        }));
        let _ = webview.add_NewWindowRequested(&nw_handler, &mut tok);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn wire_side_panel_events(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    env: &ICoreWebView2Environment,
    adblock: Arc<RwLock<AdblockEngine>>,
    adblock_enabled_flag: Arc<AtomicBool>,
    adblock_event_pending: Arc<AtomicBool>,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    attach_accelerator_handler(controller, tx.clone(), hwnd_main);
    attach_adblock_handlers(
        0,
        webview,
        env,
        adblock,
        adblock_enabled_flag,
        adblock_event_pending,
        tx.clone(),
        hwnd_main,
    );

    unsafe {
        let mut tok = 0i64;
        let tx_sc = tx.clone();
        let sc_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_sc.send(AppEvent::SidePanelNavUpdated {
                    url: get_source_url(&wv),
                    title: get_title(&wv),
                });
                let _ = PostMessageW(
                    Some(hwnd_main),
                    WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
            Ok(())
        }));
        let _ = webview.add_SourceChanged(&sc_handler, &mut tok);

        let tx_tc = tx.clone();
        let tc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_tc.send(AppEvent::SidePanelNavUpdated {
                    url: get_source_url(&wv),
                    title: get_title(&wv),
                });
                let _ = PostMessageW(
                    Some(hwnd_main),
                    WM_APP_EVENT,
                    Default::default(),
                    Default::default(),
                );
            }
            Ok(())
        }));
        let _ = webview.add_DocumentTitleChanged(&tc_handler, &mut tok);

        let tx_nw = tx;
        let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut pw = PWSTR::null();
                if a.Uri(&mut pw).is_ok() {
                    let uri = take_pwstr(pw);
                    let _ = a.SetHandled(true);
                    let _ = tx_nw.send(AppEvent::OpenUrlInNewTab {
                        url: uri,
                        from_tab_id: 0,
                    });
                    let _ = PostMessageW(
                        Some(hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
                }
            }
            Ok(())
        }));
        let _ = webview.add_NewWindowRequested(&nw_handler, &mut tok);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn wire_tab_events(
    tab_id: u64,
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    env: &ICoreWebView2Environment,
    is_private: bool,
    profile_name: Option<String>,
    hwnd_miniplayer_content: HWND,
    miniplayer_pending: Arc<Mutex<Option<(u64, u64)>>>,
    adblock: Arc<RwLock<AdblockEngine>>,
    adblock_enabled_flag: Arc<AtomicBool>,
    adblock_event_pending: Arc<AtomicBool>,
    site_permissions: Arc<RwLock<HashMap<(String, String), String>>>,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    attach_accelerator_handler(controller, tx.clone(), hwnd_main);
    attach_tab_message_handler(tab_id, webview, tx.clone(), hwnd_main);
    attach_adblock_handlers(
        tab_id,
        webview,
        env,
        adblock,
        adblock_enabled_flag,
        adblock_event_pending,
        tx.clone(),
        hwnd_main,
    );

    unsafe {
        let tx_focus = tx.clone();
        let focus_handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
            let _ = tx_focus.send(AppEvent::TabGotFocus(tab_id));
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            Ok(())
        }));
        let mut focus_tok = 0i64;
        let _ = controller.add_GotFocus(&focus_handler, &mut focus_tok);

        let perms_req = site_permissions;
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
                            let guard = perms_req.read().unwrap();
                            guard.get(&(origin, kind_key.to_string())).cloned()
                        };
                        if let Some(state_str) = decision {
                            let state = match state_str.as_str() {
                                "allow" => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                                "deny" => COREWEBVIEW2_PERMISSION_STATE_DENY,
                                _ => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                            };
                            let _ = a.SetState(state);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut perm_tok = 0i64;
        let _ = webview.add_PermissionRequested(&perm_handler, &mut perm_tok);
        let settings = webview.Settings();
        if let Ok(s) = settings {
            let _ = s.SetAreDefaultContextMenusEnabled(true);
            let _ = s.SetAreDevToolsEnabled(true);
            let _ = s.SetIsStatusBarEnabled(true);
        }

        // 2. NavigationStarting
        let mut tok = 0i64;
        let tx_ns = tx.clone();
        let ns_handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let uri = if let Some(a) = args {
                let mut pw = PWSTR::null();
                if a.Uri(&mut pw).is_ok() {
                    take_pwstr(pw)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let _ = tx_ns.send(AppEvent::TabNavStarting { tab_id, url: uri });
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            Ok(())
        }));
        let _ = webview.add_NavigationStarting(&ns_handler, &mut tok);

        // 4. NavigationCompleted
        let tx_nc = tx.clone();
        let nc_handler = NavigationCompletedEventHandler::create(Box::new(move |sender, _| {
            let (url, title, can_back, can_fwd) = if let Some(wv) = sender {
                let mut cb = windows_core::BOOL(0);
                let mut cf = windows_core::BOOL(0);
                let _ = wv.CanGoBack(&mut cb);
                let _ = wv.CanGoForward(&mut cf);
                (get_source_url(&wv), get_title(&wv), cb.as_bool(), cf.as_bool())
            } else {
                (String::new(), String::new(), false, false)
            };
            let _ = tx_nc.send(AppEvent::TabNavCompleted {
                tab_id,
                url,
                title,
                can_back,
                can_fwd,
            });
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            Ok(())
        }));
        let _ = webview.add_NavigationCompleted(&nc_handler, &mut tok);

        // 5. SourceChanged
        let tx_sc = tx.clone();
        let sc_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_sc.send(AppEvent::TabSourceChanged {
                    tab_id,
                    url: get_source_url(&wv),
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.add_SourceChanged(&sc_handler, &mut tok);

        // 6. DocumentTitleChanged
        let tx_tc = tx.clone();
        let tc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let _ = tx_tc.send(AppEvent::TabTitleChanged {
                    tab_id,
                    title: get_title(&wv),
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.add_DocumentTitleChanged(&tc_handler, &mut tok);

        // 7. HistoryChanged
        let tx_hc = tx.clone();
        let hc_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let mut cb = windows_core::BOOL(0);
                let mut cf = windows_core::BOOL(0);
                let _ = wv.CanGoBack(&mut cb);
                let _ = wv.CanGoForward(&mut cf);
                let _ = tx_hc.send(AppEvent::TabHistoryChanged {
                    tab_id,
                    can_back: cb.as_bool(),
                    can_fwd: cf.as_bool(),
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
            Ok(())
        }));
        let _ = webview.add_HistoryChanged(&hc_handler, &mut tok);

        // 8. NewWindowRequested -> Intercept Miniplayer popup or open in a new Ferox tab
        let tx_nw = tx.clone();
        let env_nw = env.clone();
        let pending_nw = miniplayer_pending;
        let profile_nw = profile_name;
        let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut pw = PWSTR::null();
                if a.Uri(&mut pw).is_ok() {
                    let uri = take_pwstr(pw);
                    let pending_nonce = if uri.is_empty() || uri.starts_with("about:blank") {
                        let mut guard = pending_nw.lock().unwrap();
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
                                            if let Ok(s) = wv.Settings() {
                                                let _ = s.SetIsStatusBarEnabled(false);
                                                let _ = s.SetAreDefaultContextMenusEnabled(false);
                                            }
                                            let mut rc = RECT::default();
                                            let _ = GetClientRect(hwnd_miniplayer_content, &mut rc);
                                            set_controller_bounds(
                                                &ctrl,
                                                (rc.right - rc.left).max(120),
                                                (rc.bottom - rc.top).max(80),
                                            );
                                            set_controller_visible(&ctrl, true);
                                            attach_accelerator_handler(&ctrl, tx_c.clone(), hwnd_main);
                                            let _ = args_c.SetNewWindow(&wv);
                                            let _ = args_c.SetHandled(true);
                                            let _ = tx_c.send(AppEvent::MiniplayerPopupCreated {
                                                tab_id,
                                                nonce: mp_nonce,
                                                controller: ctrl,
                                                webview: wv,
                                            });
                                            let _ = PostMessageW(
                                                Some(hwnd_main),
                                                WM_APP_EVENT,
                                                Default::default(),
                                                Default::default(),
                                            );
                                        }
                                    }
                                }
                                let _ = deferral_c.Complete();
                                Ok(())
                            },
                        ));
                        let create_res = if is_private || profile_nw.is_some() {
                            if let Ok(env10) = env_nw.cast::<ICoreWebView2Environment10>() {
                                if let Ok(opts) = env10.CreateCoreWebView2ControllerOptions() {
                                    if is_private {
                                        let _ = opts.SetIsInPrivateModeEnabled(true);
                                    }
                                    if let Some(ref pname) = profile_nw {
                                        let pw = HSTRING::from(pname.as_str());
                                        let _ = opts.SetProfileName(PCWSTR(pw.as_ptr()));
                                    }
                                    env10.CreateCoreWebView2ControllerWithOptions(
                                        hwnd_miniplayer_content,
                                        &opts,
                                        &handler,
                                    )
                                } else {
                                    env_nw.CreateCoreWebView2Controller(
                                        hwnd_miniplayer_content,
                                        &handler,
                                    )
                                }
                            } else {
                                env_nw.CreateCoreWebView2Controller(
                                    hwnd_miniplayer_content,
                                    &handler,
                                )
                            }
                        } else {
                            env_nw.CreateCoreWebView2Controller(hwnd_miniplayer_content, &handler)
                        };
                        if create_res.is_err() {
                            let _ = deferral.Complete();
                        }
                        return Ok(());
                    }
                    let _ = a.SetHandled(true);
                    let _ = tx_nw.send(AppEvent::OpenUrlInNewTab {
                        url: uri,
                        from_tab_id: tab_id,
                    });
                    let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                }
            }
            Ok(())
        }));
        let _ = webview.add_NewWindowRequested(&nw_handler, &mut tok);

        // 9. ContainsFullScreenElementChanged
        let tx_fs = tx.clone();
        let fs_handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut fs = windows_core::BOOL(0);
                    let _ = wv.ContainsFullScreenElement(&mut fs);
                    let _ = tx_fs.send(AppEvent::HtmlFullscreenChanged(fs.as_bool()));
                    let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                }
                Ok(())
            }));
        let _ = webview.add_ContainsFullScreenElementChanged(&fs_handler, &mut tok);

        // 10. Mute & Audio Playing state (ICoreWebView2_8)
        if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
            let tx_m = tx.clone();
            let m_handler = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                        let mut muted = windows_core::BOOL(0);
                        let _ = w8.IsMuted(&mut muted);
                        let _ = tx_m.send(AppEvent::TabAudioChanged {
                            tab_id,
                            is_muted: Some(muted.as_bool()),
                            is_playing: None,
                        });
                        let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                    }
                }
                Ok(())
            }));
            let _ = wv8.add_IsMutedChanged(&m_handler, &mut tok);

            let tx_a = tx.clone();
            let a_handler =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                            let mut playing = windows_core::BOOL(0);
                            let _ = w8.IsDocumentPlayingAudio(&mut playing);
                            let _ = tx_a.send(AppEvent::TabAudioChanged {
                                tab_id,
                                is_muted: None,
                                is_playing: Some(playing.as_bool()),
                            });
                            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                        }
                    }
                    Ok(())
                }));
            let _ = wv8.add_IsDocumentPlayingAudioChanged(&a_handler, &mut tok);
        }

        // 11. FaviconChanged (ICoreWebView2_15)
        if let Ok(wv15) = webview.cast::<ICoreWebView2_15>() {
            let tx_fav = tx.clone();
            let fav_handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(w15) = wv.cast::<ICoreWebView2_15>() {
                        let mut pw = PWSTR::null();
                        if w15.FaviconUri(&mut pw).is_ok() {
                            let favicon_url = take_pwstr(pw);
                            let _ = tx_fav.send(AppEvent::TabFaviconChanged {
                                tab_id,
                                favicon_url,
                            });
                            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                        }
                    }
                }
                Ok(())
            }));
            let _ = wv15.add_FaviconChanged(&fav_handler, &mut tok);
        }

        // 12. DownloadStarting (ICoreWebView2_4)
        if let Ok(wv4) = webview.cast::<ICoreWebView2_4>() {
            let tx_dl = tx;
            let dl_handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let _ = a.SetHandled(true);
                let op = a.DownloadOperation()?;

                let mut uri_pw = PWSTR::null();
                let _ = op.Uri(&mut uri_pw);
                let url = take_pwstr(uri_pw);

                let mut path_pw = PWSTR::null();
                let _ = a.ResultFilePath(&mut path_pw);
                let save_path = take_pwstr(path_pw);

                let mut total = 0i64;
                let _ = op.TotalBytesToReceive(&mut total);

                static NEXT_DL_ID: std::sync::atomic::AtomicU64 =
                    std::sync::atomic::AtomicU64::new(1);
                let dl_id = NEXT_DL_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

                let tx_bytes = tx_dl.clone();
                let bytes_handler =
                    BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                        if let Some(d) = sender {
                            let (recv, tot, state_str, can_res) = read_download_progress(&d);
                            let _ = tx_bytes.send(AppEvent::DownloadProgress {
                                id: dl_id,
                                received_bytes: recv,
                                total_bytes: tot,
                                state: state_str,
                                can_resume: can_res,
                            });
                            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                        }
                        Ok(())
                    }));
                let mut t1 = 0i64;
                let _ = op.add_BytesReceivedChanged(&bytes_handler, &mut t1);

                let tx_state = tx_dl.clone();
                let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(d) = sender {
                        let (recv, tot, state_str, can_res) = read_download_progress(&d);
                        let _ = tx_state.send(AppEvent::DownloadProgress {
                            id: dl_id,
                            received_bytes: recv,
                            total_bytes: tot,
                            state: state_str,
                            can_resume: can_res,
                        });
                        let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                    }
                    Ok(())
                }));
                let mut t2 = 0i64;
                let _ = op.add_StateChanged(&state_handler, &mut t2);

                let _ = tx_dl.send(AppEvent::DownloadStarted {
                    id: dl_id,
                    url,
                    save_path,
                    total_bytes: total,
                    operation: op,
                });
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
                Ok(())
            }));
            let _ = wv4.add_DownloadStarting(&dl_handler, &mut tok);
        }
    }
}

unsafe fn read_download_progress(
    op: &ICoreWebView2DownloadOperation,
) -> (i64, i64, String, bool) {
    let mut recv = 0i64;
    let mut tot = 0i64;
    let mut state = Default::default();
    let mut can_resume = windows_core::BOOL(0);
    let _ = op.BytesReceived(&mut recv);
    let _ = op.TotalBytesToReceive(&mut tot);
    let _ = op.State(&mut state);
    let _ = op.CanResume(&mut can_resume);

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
    (recv, tot, state_str.to_string(), can_resume.as_bool())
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

pub fn get_profile7(webview: &ICoreWebView2) -> Option<ICoreWebView2Profile7> {
    unsafe {
        let wv13 = webview
            .cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13>()
            .ok()?;
        let profile = wv13.Profile().ok()?;
        profile.cast::<ICoreWebView2Profile7>().ok()
    }
}

pub fn add_browser_extension(
    profile7: &ICoreWebView2Profile7,
    folder_path: &Path,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let path_str = folder_path.to_string_lossy().to_string();
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
        let result = if hr.is_err() {
            Err(format!("Không nạp được extension (HRESULT {:?})", hr))
        } else if let Some(ext) = ext {
            unsafe {
                let mut id_pw = PWSTR::null();
                let mut name_pw = PWSTR::null();
                let _ = ext.Id(&mut id_pw);
                let _ = ext.Name(&mut name_pw);
                Ok((take_pwstr(id_pw), take_pwstr(name_pw), path_str.clone()))
            }
        } else {
            Err("WebView2 không trả về đối tượng extension".to_string())
        };
        let _ = tx.send(AppEvent::ExtensionAdded(result));
        unsafe {
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
        }
        Ok(())
    }));
    let wide = HSTRING::from(folder_path.to_string_lossy().as_ref());
    unsafe {
        let _ = profile7.AddBrowserExtension(PCWSTR(wide.as_ptr()), &handler);
    }
}

pub fn refresh_extensions(
    profile7: &ICoreWebView2Profile7,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        let mut items = Vec::new();
        if hr.is_ok() {
            if let Some(list) = list {
                unsafe {
                    let mut count = 0u32;
                    if list.Count(&mut count).is_ok() {
                        for i in 0..count {
                            if let Ok(ext) = list.GetValueAtIndex(i) {
                                let mut id_pw = PWSTR::null();
                                let mut name_pw = PWSTR::null();
                                let mut enabled = windows_core::BOOL(0);
                                let _ = ext.Id(&mut id_pw);
                                let _ = ext.Name(&mut name_pw);
                                let _ = ext.IsEnabled(&mut enabled);
                                items.push(ExtensionRuntime {
                                    id: take_pwstr(id_pw),
                                    wv_name: take_pwstr(name_pw),
                                    enabled: enabled.as_bool(),
                                    com: ext,
                                });
                            }
                        }
                    }
                }
            }
        }
        let _ = tx.send(AppEvent::ExtensionsRefreshed(items));
        unsafe {
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
        }
        Ok(())
    }));
    unsafe {
        let _ = profile7.GetBrowserExtensions(&handler);
    }
}

pub fn set_extension_enabled(
    ext: &ICoreWebView2BrowserExtension,
    enabled: bool,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| {
        let _ = tx.send(AppEvent::RequestRefreshExtensions);
        unsafe {
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
        }
        Ok(())
    }));
    unsafe {
        let _ = ext.Enable(enabled, &handler);
    }
}

pub fn remove_extension(
    ext: &ICoreWebView2BrowserExtension,
    ext_id: String,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |hr| {
        if hr.is_ok() {
            let _ = tx.send(AppEvent::ExtensionRemoved(ext_id.clone()));
            unsafe {
                let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            }
        }
        Ok(())
    }));
    unsafe {
        let _ = ext.Remove(&handler);
    }
}

fn map_permission_kind(
    kind: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PERMISSION_KIND,
) -> Option<&'static str> {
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
    } else {
        None
    }
}

pub fn url_origin(raw: &str) -> String {
    if let Ok(u) = url::Url::parse(raw) {
        let scheme = u.scheme();
        if scheme == "http" || scheme == "https" {
            if let Some(host) = u.host_str() {
                return match u.port() {
                    Some(p) => format!("{}://{}:{}", scheme, host.to_ascii_lowercase(), p),
                    None => format!("{}://{}", scheme, host.to_ascii_lowercase()),
                };
            }
        }
    }
    String::new()
}

pub fn clear_site_cookies(
    webview: &ICoreWebView2,
    host: &str,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let clean_host = host.trim().to_ascii_lowercase();
    if clean_host.is_empty() {
        return;
    }
    unsafe {
        let Ok(wv2) = webview.cast::<ICoreWebView2_2>() else {
            return;
        };
        let Ok(cm) = wv2.CookieManager() else {
            return;
        };
        let cm_cb = cm.clone();
        let host_cb = clean_host.clone();
        let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
            let mut count = 0u32;
            if hr.is_ok() {
                if let Some(list) = list {
                    let mut n = 0u32;
                    let _ = list.Count(&mut n);
                    for idx in 0..n {
                        if let Ok(cookie) = list.GetValueAtIndex(idx) {
                            if cm_cb.DeleteCookie(&cookie).is_ok() {
                                count += 1;
                            }
                        }
                    }
                }
            }
            let _ = tx.send(AppEvent::SiteCookiesCleared {
                host: host_cb.clone(),
                count,
            });
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            Ok(())
        }));
        let uri = HSTRING::from(format!("https://{}/", clean_host));
        let _ = cm.GetCookies(PCWSTR(uri.as_ptr()), &handler);
    }
}

pub fn clear_browsing_data(
    profile7: &ICoreWebView2Profile7,
    cookies: bool,
    cache: bool,
    site_data: bool,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    unsafe {
        let Ok(profile2) = profile7.cast::<ICoreWebView2Profile2>() else {
            let _ = tx.send(AppEvent::BrowsingDataCleared(false));
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            return;
        };
        let mut mask = 0i32;
        if cookies {
            mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0;
        }
        if cache {
            mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
        }
        if site_data {
            mask |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS.0;
        }
        if mask == 0 {
            let _ = tx.send(AppEvent::BrowsingDataCleared(true));
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            return;
        }
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
            let _ = tx.send(AppEvent::BrowsingDataCleared(hr.is_ok()));
            let _ = PostMessageW(Some(hwnd_main), WM_APP_EVENT, Default::default(), Default::default());
            Ok(())
        }));
        let _ = profile2.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(mask), &handler);
    }
}

pub fn add_document_created_script(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let script_w = HSTRING::from(script);
    let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
        move |hr, script_id| {
            if hr.is_ok() && !script_id.is_empty() {
                let _ = tx.send(AppEvent::TabScriptRegistered { tab_id, script_id });
                unsafe {
                    let _ = PostMessageW(
                        Some(hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
                }
            }
            Ok(())
        },
    ));
    unsafe {
        let _ = webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_w.as_ptr()), &handler);
    }
}

pub fn remove_document_created_script(webview: &ICoreWebView2, script_id: &str) {
    if script_id.is_empty() {
        return;
    }
    let id_w = HSTRING::from(script_id);
    unsafe {
        let _ = webview.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(id_w.as_ptr()));
    }
}

pub fn add_document_created_script_fire_and_forget(webview: &ICoreWebView2, script: &str) {
    let script_w = HSTRING::from(script);
    let handler =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_w.as_ptr()), &handler);
    }
}

pub fn execute_media_script(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    execute_media_exit_script_and_close(webview, script, tab_id, tx, hwnd_main, None);
}

pub fn execute_media_exit_script_and_close(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
    popup_ctrl: Option<ICoreWebView2Controller>,
) {
    unsafe {
        let w = HSTRING::from(script);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, res_str| {
            if hr.is_ok() {
                if let Ok(snapshot) =
                    serde_json::from_str::<Option<RawMediaSnapshot>>(res_str.trim())
                {
                    let _ = tx.send(AppEvent::TabMediaSnapshot { tab_id, snapshot });
                    let _ = PostMessageW(
                        Some(hwnd_main),
                        WM_APP_EVENT,
                        Default::default(),
                        Default::default(),
                    );
                }
            }
            if let Some(ctrl) = popup_ctrl {
                let _ = ctrl.Close();
            }
            Ok(())
        }));
        let _ = webview.ExecuteScript(PCWSTR(w.as_ptr()), &handler);
    }
}

pub fn capture_screenshot_cdp(
    webview: &ICoreWebView2,
    full_page: bool,
    tx: Sender<AppEvent>,
    hwnd_main: HWND,
) {
    let params = if full_page {
        r#"{"format":"png","captureBeyondViewport":true}"#
    } else {
        r#"{"format":"png"}"#
    };
    let method_w = w!("Page.captureScreenshot");
    let params_w = HSTRING::from(params);
    let tx_cb = tx.clone();
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, json_str| {
        let mut b64: Option<String> = None;
        let mut err_msg: Option<String> = None;
        if hr.is_ok() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str.trim()) {
                if let Some(data) = val.get("data").and_then(|v| v.as_str()) {
                    b64 = Some(data.to_string());
                } else {
                    err_msg = Some("Thiếu dữ liệu ảnh PNG từ CDP".to_string());
                }
            } else {
                err_msg = Some("Không đọc được kết quả JSON chụp màn hình".to_string());
            }
        } else {
            err_msg = Some(format!("CDP captureScreenshot lỗi: {:?}", hr));
        }
        let _ = tx_cb.send(AppEvent::ScreenshotCaptured {
            base64_png: b64,
            error: err_msg,
        });
        unsafe {
            let _ = PostMessageW(
                Some(hwnd_main),
                WM_APP_EVENT,
                Default::default(),
                Default::default(),
            );
        }
        Ok(())
    }));
    unsafe {
        if let Err(err) = webview.CallDevToolsProtocolMethod(
            method_w,
            PCWSTR(params_w.as_ptr()),
            &handler,
        ) {
            let _ = tx.send(AppEvent::ScreenshotCaptured {
                base64_png: None,
                error: Some(format!("Không gọi được CDP captureScreenshot: {:?}", err)),
            });
            let _ = PostMessageW(
                Some(hwnd_main),
                WM_APP_EVENT,
                Default::default(),
                Default::default(),
            );
        }
    }
}

pub fn execute_simple_script(webview: &ICoreWebView2, script: &str) {
    let w = HSTRING::from(script);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = webview.ExecuteScript(PCWSTR(w.as_ptr()), &handler);
    }
}

#[cfg(test)]
mod tests {
    use super::is_browser_shortcut;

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
        assert!(is_browser_shortcut(0x42, true, true, false)); // Ctrl+Shift+B
        assert!(!is_browser_shortcut(0x4F, true, false, false)); // Ctrl+O not captured
    }
}
