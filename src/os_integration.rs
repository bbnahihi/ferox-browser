use std::path::Path;

use crate::util::{MAIN_WINDOW_CLASS, MAIN_WINDOW_CLASS_DEV};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND, LPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SendMessageW, SW_SHOWNORMAL,
    WM_COPYDATA,
};

pub const COPYDATA_OPEN_URLS: usize = 0x46455258; // "FERX"

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub enum StartupInstance {
    Primary(SingleInstanceGuard),
    ForwardedToExisting,
}

pub fn normalize_local_file_url(path: &Path) -> Option<String> {
    let canonical = std::fs::canonicalize(path).ok()?;
    let raw = canonical.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    url::Url::from_file_path(clean).ok().map(|u| u.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliArgs {
    pub dev_mode: bool,
    pub new_window: bool,
    pub private: bool,
    pub urls: Vec<String>,
}

pub fn parse_cli_args<I: IntoIterator<Item = String>>(args: I) -> CliArgs {
    let mut dev_mode = false;
    let mut new_window = false;
    let mut private = false;
    let mut urls = Vec::new();
    for raw in args {
        let trimmed = raw.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("--dev") || trimmed.eq_ignore_ascii_case("--dev=true") {
            dev_mode = true;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("--dev=false") {
            dev_mode = false;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("--new-window") {
            new_window = true;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("--private") || trimmed.eq_ignore_ascii_case("--incognito") {
            private = true;
            continue;
        }
        if trimmed.starts_with('-') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ferox://")
            || lower.starts_with("file://")
        {
            urls.push(trimmed.to_string());
            continue;
        }
        let candidate = Path::new(trimmed);
        if candidate.exists() && candidate.is_file() {
            if let Some(file_url) = normalize_local_file_url(candidate) {
                urls.push(file_url);
            }
        }
    }
    CliArgs {
        dev_mode,
        new_window,
        private,
        urls,
    }
}

pub fn spawn_new_window_opts(urls: &[String], dev_mode: bool, private: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not find executable: {}", e))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--new-window");
    if dev_mode {
        cmd.arg("--dev");
    }
    if private {
        cmd.arg("--private");
    }
    for u in urls {
        if !u.trim().is_empty() {
            cmd.arg(u);
        }
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open new window: {}", e))
}

pub fn spawn_new_window(urls: &[String], dev_mode: bool) -> Result<(), String> {
    spawn_new_window_opts(urls, dev_mode, false)
}

#[cfg(test)]
fn parse_cli_targets<I: IntoIterator<Item = String>>(args: I) -> Vec<String> {
    parse_cli_args(args).urls
}

pub fn acquire_single_instance(urls: &[String], dev_mode: bool) -> StartupInstance {
    let mutex_name = if dev_mode {
        w!("Local\\FeroxBrowserSingleInstance_dev_v1")
    } else {
        w!("Local\\FeroxBrowserSingleInstance_v1")
    };
    let class_str = if dev_mode {
        MAIN_WINDOW_CLASS_DEV
    } else {
        MAIN_WINDOW_CLASS
    };
    let class_w = HSTRING::from(class_str);
    let window_class = PCWSTR(class_w.as_ptr());

    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, mutex_name) else {
            return StartupInstance::Primary(SingleInstanceGuard(HANDLE::default()));
        };

        if GetLastError() == ERROR_ALREADY_EXISTS {
            let existing = find_existing_window_with_retry(window_class);
            if let Some(hwnd) = existing {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != 0 {
                    let _ = AllowSetForegroundWindow(pid);
                }
                let payload = serde_json::to_vec(urls).unwrap_or_else(|_| b"[]".to_vec());
                let cds = COPYDATASTRUCT {
                    dwData: COPYDATA_OPEN_URLS,
                    cbData: payload.len() as u32,
                    lpData: payload.as_ptr() as *mut _,
                };
                let _ = SendMessageW(hwnd, WM_COPYDATA, None, Some(LPARAM(&cds as *const _ as isize)));
            }
            let _ = CloseHandle(mutex);
            return StartupInstance::ForwardedToExisting;
        }

        StartupInstance::Primary(SingleInstanceGuard(mutex))
    }
}

fn find_existing_window_with_retry(window_class: PCWSTR) -> Option<HWND> {
    for attempt in 0..8 {
        unsafe {
            if let Ok(hwnd) = FindWindowW(window_class, None) {
                if !hwnd.0.is_null() {
                    return Some(hwnd);
                }
            }
        }
        if attempt < 7 {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    None
}

fn write_reg_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let subkey_w = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("Không thể mở registry key '{}': {:?}", subkey, err));
    }

    let utf16: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe {
        std::slice::from_raw_parts(utf16.as_ptr() as *const u8, utf16.len() * std::mem::size_of::<u16>())
    };
    let res = match value_name {
        Some(name) => {
            let name_w = HSTRING::from(name);
            unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), None, REG_SZ, Some(bytes)) }
        }
        None => unsafe { RegSetValueExW(hkey, PCWSTR::null(), None, REG_SZ, Some(bytes)) },
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res != ERROR_SUCCESS {
        return Err(format!("Không thể ghi registry '{}': {:?}", subkey, res));
    }
    Ok(())
}

fn check_registered_in_root(root: HKEY) -> bool {
    let subkey_w = HSTRING::from(r"Software\RegisteredApplications");
    let val_w = HSTRING::from("FeroxBrowser");
    let mut hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if open_err != ERROR_SUCCESS {
        return false;
    }
    let mut size = 0u32;
    let query_err = unsafe {
        RegQueryValueExW(hkey, PCWSTR(val_w.as_ptr()), None, None, None, Some(&mut size))
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    query_err == ERROR_SUCCESS && size > 2
}

pub fn is_registered_browser() -> bool {
    check_registered_in_root(HKEY_CURRENT_USER) || check_registered_in_root(HKEY_LOCAL_MACHINE)
}

pub fn register_default_browser() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Không xác định được đường dẫn exe: {}", e))?;
    let exe_str = exe.to_string_lossy().to_string();
    let open_cmd = format!("\"{}\" \"%1\"", exe_str);
    let launch_cmd = format!("\"{}\"", exe_str);
    let icon_val = format!("{},0", exe_str);

    write_reg_sz(r"Software\Classes\FeroxHTML", None, "Ferox HTML Document")?;
    write_reg_sz(r"Software\Classes\FeroxHTML\DefaultIcon", None, &icon_val)?;
    write_reg_sz(r"Software\Classes\FeroxHTML\shell\open\command", None, &open_cmd)?;

    write_reg_sz(r"Software\Clients\StartMenuInternet\FeroxBrowser", None, "Ferox Browser")?;
    write_reg_sz(
        r"Software\Clients\StartMenuInternet\FeroxBrowser\DefaultIcon",
        None,
        &icon_val,
    )?;
    write_reg_sz(
        r"Software\Clients\StartMenuInternet\FeroxBrowser\shell\open\command",
        None,
        &launch_cmd,
    )?;

    let caps = r"Software\Clients\StartMenuInternet\FeroxBrowser\Capabilities";
    write_reg_sz(caps, Some("ApplicationName"), "Ferox Browser")?;
    write_reg_sz(
        caps,
        Some("ApplicationDescription"),
        "Lightweight Chromium (WebView2) web browser in Rust with native AdBlock",
    )?;
    write_reg_sz(caps, Some("ApplicationIcon"), &icon_val)?;

    let url_assoc = format!(r"{}\URLAssociations", caps);
    write_reg_sz(&url_assoc, Some("http"), "FeroxHTML")?;
    write_reg_sz(&url_assoc, Some("https"), "FeroxHTML")?;

    let file_assoc = format!(r"{}\FileAssociations", caps);
    for ext in [".htm", ".html", ".xhtml", ".svg", ".pdf", ".webp"] {
        write_reg_sz(&file_assoc, Some(ext), "FeroxHTML")?;
    }

    write_reg_sz(
        r"Software\RegisteredApplications",
        Some("FeroxBrowser"),
        caps,
    )?;
    Ok(())
}

pub fn open_default_apps_settings() {
    let target = HSTRING::from("ms-settings:defaultapps");
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cli_targets_urls_flags_and_files() {
        let tmp = std::env::temp_dir().join(format!("ferox_cli_{}.html", std::process::id()));
        std::fs::write(&tmp, "<html><body>Ferox</body></html>").unwrap();

        let args = vec![
            "--profile=test".to_string(),
            "\"https://example.com/a?x=1\"".to_string(),
            "http://localhost:8080".to_string(),
            "ferox://settings".to_string(),
            tmp.to_string_lossy().to_string(),
            "not-a-valid-path-or-url".to_string(),
        ];

        let parsed = parse_cli_targets(args);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0], "https://example.com/a?x=1");
        assert_eq!(parsed[1], "http://localhost:8080");
        assert_eq!(parsed[2], "ferox://settings");
        assert!(parsed[3].starts_with("file:///"));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn parse_cli_args_extracts_dev_flag_and_urls() {
        let parsed = parse_cli_args(vec![
            "--dev".to_string(),
            "--profile=test".to_string(),
            "https://example.com".to_string(),
            "ferox://settings".to_string(),
        ]);
        assert_eq!(
            parsed,
            CliArgs {
                dev_mode: true,
                new_window: false,
                private: false,
                urls: vec![
                    "https://example.com".to_string(),
                    "ferox://settings".to_string(),
                ],
            }
        );

        let parsed_win = parse_cli_args(vec![
            "--new-window".to_string(),
            "--private".to_string(),
            "--dev".to_string(),
            "https://example.org".to_string(),
        ]);
        assert!(parsed_win.new_window);
        assert!(parsed_win.private);
        assert!(parsed_win.dev_mode);
        assert_eq!(parsed_win.urls, vec!["https://example.org".to_string()]);

        let parsed_eq = parse_cli_args(vec![
            "--dev=true".to_string(),
            "http://localhost:3000".to_string(),
        ]);
        assert!(parsed_eq.dev_mode);
        assert_eq!(parsed_eq.urls, vec!["http://localhost:3000".to_string()]);

        let parsed_no_dev = parse_cli_args(vec!["https://rust-lang.org".to_string()]);
        assert!(!parsed_no_dev.dev_mode);
        assert_eq!(parsed_no_dev.urls, vec!["https://rust-lang.org".to_string()]);
    }
}
