use std::path::Path;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2BrowserExtension, ICoreWebView2Controller, ICoreWebView2Profile2,
    ICoreWebView2Profile3, ICoreWebView2Profile7, ICoreWebView2Settings, ICoreWebView2Settings4,
    ICoreWebView2_13, ICoreWebView2_2, COREWEBVIEW2_BROWSING_DATA_KINDS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, COREWEBVIEW2_BROWSING_DATA_KINDS_FILE_SYSTEMS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_SERVICE_WORKERS, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BASIC, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
};
use webview2_com::{
    take_pwstr, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler,
    GetCookiesCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
};
use windows_core::{w, HSTRING, Interface, PCWSTR, PWSTR};

use super::{close_controller, execute_script_with};
use crate::events::{AppEvent, EventSender, ExtensionRuntime};
use crate::media_bridge::RawMediaSnapshot;

#[derive(Clone, Copy)]
pub enum TabScriptKind {
    Feature,
    Privacy,
}

pub fn get_profile7(webview: &ICoreWebView2) -> Option<ICoreWebView2Profile7> {
    unsafe {
        let wv13 = webview.cast::<ICoreWebView2_13>().ok()?;
        let profile = wv13.Profile().ok()?;
        profile.cast::<ICoreWebView2Profile7>().ok()
    }
}

pub fn add_browser_extension(
    profile7: &ICoreWebView2Profile7,
    folder_path: &Path,
    tx: EventSender,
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
        tx.emit(AppEvent::ExtensionAdded(result));
        Ok(())
    }));
    let wide = HSTRING::from(folder_path.to_string_lossy().as_ref());
    unsafe {
        let _ = profile7.AddBrowserExtension(PCWSTR(wide.as_ptr()), &handler);
    }
}

pub fn refresh_extensions(profile7: &ICoreWebView2Profile7, tx: EventSender) {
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
        tx.emit(AppEvent::ExtensionsRefreshed(items));
        Ok(())
    }));
    unsafe {
        let _ = profile7.GetBrowserExtensions(&handler);
    }
}

pub fn set_extension_enabled(
    ext: &ICoreWebView2BrowserExtension,
    enabled: bool,
    tx: EventSender,
) {
    let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| {
        tx.emit(AppEvent::RequestRefreshExtensions);
        Ok(())
    }));
    unsafe {
        let _ = ext.Enable(enabled, &handler);
    }
}

pub fn remove_extension(
    ext: &ICoreWebView2BrowserExtension,
    ext_id: String,
    tx: EventSender,
) {
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |hr| {
        if hr.is_ok() {
            tx.emit(AppEvent::ExtensionRemoved(ext_id.clone()));
        }
        Ok(())
    }));
    unsafe {
        let _ = ext.Remove(&handler);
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

pub fn apply_tracking_prevention(webview: &ICoreWebView2, level: &str) {
    let target = match level.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
        "basic" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BASIC,
        "strict" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
        _ => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    };
    unsafe {
        if let Ok(wv13) = webview.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = wv13.Profile() {
                if let Ok(p3) = profile.cast::<ICoreWebView2Profile3>() {
                    let _ = p3.SetPreferredTrackingPreventionLevel(target);
                }
            }
        }
    }
}

pub(super) unsafe fn apply_autofill_settings(
    settings: &ICoreWebView2Settings,
    autofill_enabled: bool,
    password_autosave_enabled: bool,
) {
    if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
        let _ = s4.SetIsGeneralAutofillEnabled(autofill_enabled);
        let _ = s4.SetIsPasswordAutosaveEnabled(password_autosave_enabled);
    }
}

pub fn apply_tab_security_settings(
    webview: &ICoreWebView2,
    js_enabled: bool,
    autofill_enabled: bool,
    password_autosave_enabled: bool,
) {
    unsafe {
        if let Ok(s) = webview.Settings() {
            let _ = s.SetIsScriptEnabled(js_enabled);
            apply_autofill_settings(&s, autofill_enabled, password_autosave_enabled);
        }
    }
}

pub fn hard_reload(webview: &ICoreWebView2) {
    let method_w = w!("Page.reload");
    let params_w = w!("{\"ignoreCache\":true}");
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        if webview
            .CallDevToolsProtocolMethod(method_w, params_w, &handler)
            .is_err()
        {
            let _ = webview.Reload();
        }
    }
}

pub fn clear_origin_storage_cdp(webview: &ICoreWebView2, origin: &str) {
    if origin.is_empty() {
        return;
    }
    if let Ok(params) = serde_json::to_string(&serde_json::json!({
        "origin": origin,
        "storageTypes": "all"
    })) {
        let method_w = w!("Storage.clearDataForOrigin");
        let params_w = HSTRING::from(params);
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = webview.CallDevToolsProtocolMethod(method_w, PCWSTR(params_w.as_ptr()), &handler);
        }
    }
}

pub fn clear_site_cookies(webview: &ICoreWebView2, host: &str, tx: EventSender) {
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
        let cm_cb_https = cm.clone();
        let cm_cb_http = cm.clone();
        let host_cb = clean_host.clone();
        let tx_http = tx.clone();
        let handler_https = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
            let mut count = 0u32;
            if hr.is_ok() {
                if let Some(list) = list {
                    let mut n = 0u32;
                    let _ = list.Count(&mut n);
                    for idx in 0..n {
                        if let Ok(cookie) = list.GetValueAtIndex(idx) {
                            if cm_cb_https.DeleteCookie(&cookie).is_ok() {
                                count += 1;
                            }
                        }
                    }
                }
            }
            let cm_cb2 = cm_cb_http.clone();
            let host_cb2 = host_cb.clone();
            let tx2 = tx_http.clone();
            let handler_http = GetCookiesCompletedHandler::create(Box::new(move |hr2, list2| {
                let mut total = count;
                if hr2.is_ok() {
                    if let Some(list2) = list2 {
                        let mut n2 = 0u32;
                        let _ = list2.Count(&mut n2);
                        for idx in 0..n2 {
                            if let Ok(cookie) = list2.GetValueAtIndex(idx) {
                                if cm_cb2.DeleteCookie(&cookie).is_ok() {
                                    total += 1;
                                }
                            }
                        }
                    }
                }
                tx2.emit(AppEvent::SiteCookiesCleared {
                    host: host_cb2.clone(),
                    count: total,
                });
                Ok(())
            }));
            let http_uri = HSTRING::from(format!("http://{}/", host_cb));
            if cm_cb_http
                .GetCookies(PCWSTR(http_uri.as_ptr()), &handler_http)
                .is_err()
            {
                tx_http.emit(AppEvent::SiteCookiesCleared {
                    host: host_cb.clone(),
                    count,
                });
            }
            Ok(())
        }));
        let uri = HSTRING::from(format!("https://{}/", clean_host));
        let _ = cm.GetCookies(PCWSTR(uri.as_ptr()), &handler_https);
    }
}

pub fn clear_browsing_data(
    profile7: &ICoreWebView2Profile7,
    cookies: bool,
    cache: bool,
    site_data: bool,
    tx: EventSender,
) {
    unsafe {
        let Ok(profile2) = profile7.cast::<ICoreWebView2Profile2>() else {
            tx.emit(AppEvent::BrowsingDataCleared(false));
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
            tx.emit(AppEvent::BrowsingDataCleared(true));
            return;
        }
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
            tx.emit(AppEvent::BrowsingDataCleared(hr.is_ok()));
            Ok(())
        }));
        let _ = profile2.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(mask), &handler);
    }
}

pub fn add_document_created_script(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    kind: TabScriptKind,
    tx: EventSender,
) {
    let script_w = HSTRING::from(script);
    let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
        move |hr, script_id| {
            if hr.is_ok() && !script_id.is_empty() {
                let ev = match kind {
                    TabScriptKind::Privacy => AppEvent::TabPrivacyScriptRegistered { tab_id, script_id },
                    TabScriptKind::Feature => AppEvent::TabScriptRegistered { tab_id, script_id },
                };
                tx.emit(ev);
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

struct CloseControllerGuard(Option<ICoreWebView2Controller>);

impl Drop for CloseControllerGuard {
    fn drop(&mut self) {
        if let Some(ctrl) = self.0.take() {
            close_controller(ctrl);
        }
    }
}

fn execute_media_script_inner(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: EventSender,
    popup_ctrl: Option<ICoreWebView2Controller>,
) {
    let mut guard = CloseControllerGuard(popup_ctrl);
    execute_script_with(
        webview,
        script,
        Box::new(move |hr, res_str| {
            if hr.is_ok() {
                if let Ok(snapshot) =
                    serde_json::from_str::<Option<RawMediaSnapshot>>(res_str.trim())
                {
                    tx.emit(AppEvent::TabMediaSnapshot { tab_id, snapshot });
                }
            }
            if let Some(ctrl) = guard.0.take() {
                close_controller(ctrl);
            }
            Ok(())
        }),
    );
}

pub fn execute_media_script(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: EventSender,
) {
    execute_media_script_inner(webview, script, tab_id, tx, None);
}

pub fn execute_media_exit_script_and_close(
    webview: &ICoreWebView2,
    script: &str,
    tab_id: u64,
    tx: EventSender,
    popup_ctrl: Option<ICoreWebView2Controller>,
) {
    execute_media_script_inner(webview, script, tab_id, tx, popup_ctrl);
}

pub fn capture_screenshot_cdp(
    webview: &ICoreWebView2,
    full_page: bool,
    tx: EventSender,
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
        tx_cb.emit(AppEvent::ScreenshotCaptured {
            base64_png: b64,
            error: err_msg,
        });
        Ok(())
    }));
    unsafe {
        if let Err(err) = webview.CallDevToolsProtocolMethod(
            method_w,
            PCWSTR(params_w.as_ptr()),
            &handler,
        ) {
            tx.emit(AppEvent::ScreenshotCaptured {
                base64_png: None,
                error: Some(format!("Không gọi được CDP captureScreenshot: {:?}", err)),
            });
        }
    }
}
