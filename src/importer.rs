use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ipc::BookmarkItem;

const DEFAULT_HISTORY_IMPORT_LIMIT: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowserEngineKind {
    Chromium,
    Gecko,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBrowser {
    pub id: String,
    pub name: String,
    pub browser_name: String,
    pub profile_name: String,
    pub kind: BrowserEngineKind,
    pub detected_via: String,
    pub exe_path: Option<String>,
    pub profile_dir: String,
    pub bookmarks_path: Option<String>,
    pub bookmarks_size: u64,
    pub history_path: Option<String>,
    pub history_size: u64,
}

struct TempSqliteCopy {
    dir: PathBuf,
    db_path: PathBuf,
}

impl TempSqliteCopy {
    fn from_source(src: &Path) -> Result<Self, String> {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ferox_import_{}_{}",
            std::process::id(),
            seq
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;

        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data.sqlite");
        let db_path = dir.join(file_name);
        if let Err(err) = std::fs::copy(src, &db_path) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("Không sao chép được dữ liệu nguồn: {}", err));
        }

        if let Some(parent) = src.parent() {
            for suffix in ["-wal", "-shm"] {
                let side_name = format!("{}{}", file_name, suffix);
                let side_src = parent.join(&side_name);
                if side_src.is_file() {
                    let _ = std::fs::copy(&side_src, dir.join(&side_name));
                }
            }
        }

        Ok(Self { dir, db_path })
    }
}

impl Drop for TempSqliteCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug, Clone)]
struct RegistryBrowserEntry {
    key_name: String,
    display_name: String,
    exe_path: Option<String>,
}

#[derive(Debug, Clone)]
struct DiscoveredRoot {
    slug: String,
    browser_name: String,
    kind: BrowserEngineKind,
    root_dir: PathBuf,
    exe_path: Option<String>,
    via_registry: bool,
    via_appdata: bool,
}

#[derive(Debug, Clone)]
struct DiscoveredProfile {
    key: String,
    profile_name: String,
    profile_dir: PathBuf,
    bookmarks_path: Option<String>,
    bookmarks_size: u64,
    history_path: Option<String>,
    history_size: u64,
    is_default: bool,
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                let resolved = std::env::var(var_name).ok().or_else(|| {
                    std::env::vars()
                        .find(|(k, _)| k.eq_ignore_ascii_case(var_name))
                        .map(|(_, v)| v)
                });
                if let Some(val) = resolved {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            rest = after_start;
        } else {
            out.push('%');
            rest = after_start;
        }
    }
    out.push_str(rest);
    out
}

pub fn parse_command_exe_path(raw_cmd: &str) -> Option<String> {
    let trimmed = raw_cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(stripped) = trimmed.strip_prefix('"') {
        let end = stripped.find('"')?;
        stripped[..end].trim()
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(exe_idx) = lower.find(".exe") {
            let after = exe_idx + 4;
            trimmed[..after].trim()
        } else {
            trimmed.split_whitespace().next()?
        }
    };
    let expanded = expand_env_vars(candidate).trim().to_string();
    if expanded.is_empty() {
        None
    } else {
        Some(expanded)
    }
}

fn normalize_path_key(path: &Path) -> String {
    let raw = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    let no_unc = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    no_unc.trim_end_matches(['\\', '/']).to_ascii_lowercase()
}

fn sanitize_slug(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "browser".to_string()
    } else {
        trimmed
    }
}

fn file_info_nonzero(path: &Path) -> Option<(String, u64)> {
    if !path.is_file() {
        return None;
    }
    let size = std::fs::metadata(path).ok()?.len();
    if size == 0 {
        return None;
    }
    Some((path.to_string_lossy().to_string(), size))
}

fn should_skip_browser_name(key_or_name: &str) -> bool {
    let lower = key_or_name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower == "ferox"
        || lower == "feroxbrowser"
        || lower == "ferox browser"
        || lower.contains("feroxbrowser")
        || lower == "iexplore.exe"
        || lower == "internet explorer"
}

#[cfg(windows)]
mod win_reg {
    use super::{expand_env_vars, parse_command_exe_path, should_skip_browser_name, RegistryBrowserEntry};
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn open_key(root: HKEY, subkey: &str) -> Option<RegKeyGuard> {
        let subkey_w = HSTRING::from(subkey);
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(subkey_w.as_ptr()),
                None,
                KEY_READ,
                &mut hkey,
            )
        };
        if err == ERROR_SUCCESS {
            Some(RegKeyGuard(hkey))
        } else {
            None
        }
    }

    fn read_reg_string(hkey: HKEY, value_name: Option<&str>) -> Option<String> {
        let name_w = value_name.map(HSTRING::from);
        let name_ptr = match name_w.as_ref() {
            Some(h) => PCWSTR(h.as_ptr()),
            None => PCWSTR::null(),
        };
        let mut val_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let query_err = unsafe {
            RegQueryValueExW(hkey, name_ptr, None, Some(&mut val_type), None, Some(&mut size))
        };
        if query_err != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut raw_bytes = vec![0u8; size as usize + 2];
        let mut actual_size = raw_bytes.len() as u32;
        let read_err = unsafe {
            RegQueryValueExW(
                hkey,
                name_ptr,
                None,
                Some(&mut val_type),
                Some(raw_bytes.as_mut_ptr()),
                Some(&mut actual_size),
            )
        };
        if read_err != ERROR_SUCCESS {
            return None;
        }
        if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
            return None;
        }
        let u16_len = (actual_size as usize) / 2;
        let mut units = Vec::with_capacity(u16_len);
        for chunk in raw_bytes[..u16_len * 2].as_chunks::<2>().0 {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        while units.last() == Some(&0) {
            units.pop();
        }
        let decoded = String::from_utf16_lossy(&units).trim().to_string();
        if decoded.is_empty() {
            None
        } else if val_type == REG_EXPAND_SZ {
            Some(expand_env_vars(&decoded))
        } else {
            Some(decoded)
        }
    }

    fn enum_subkeys(hkey: HKEY) -> Vec<String> {
        let mut out = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            let err = unsafe {
                RegEnumKeyExW(
                    hkey,
                    idx,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            if err == ERROR_SUCCESS && len > 0 {
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            idx += 1;
        }
        out
    }

    pub fn read_registry_browsers() -> Vec<RegistryBrowserEntry> {
        let hives = [
            (HKEY_CURRENT_USER, r"SOFTWARE\Clients\StartMenuInternet"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Clients\StartMenuInternet"),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Clients\StartMenuInternet",
            ),
        ];

        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for (root_hive, base_path) in hives {
            let Some(base_guard) = open_key(root_hive, base_path) else {
                continue;
            };
            for sub in enum_subkeys(base_guard.0) {
                if should_skip_browser_name(&sub) {
                    continue;
                }
                let entry_path = format!(r"{}\{}", base_path, sub);
                let Some(entry_guard) = open_key(root_hive, &entry_path) else {
                    continue;
                };
                let caps_name = open_key(root_hive, &format!(r"{}\Capabilities", entry_path))
                    .and_then(|g| read_reg_string(g.0, Some("ApplicationName")));
                let default_name = read_reg_string(entry_guard.0, None);
                let display_name = default_name
                    .or(caps_name)
                    .unwrap_or_else(|| sub.clone());

                if should_skip_browser_name(&display_name) {
                    continue;
                }

                let exe_path = open_key(root_hive, &format!(r"{}\shell\open\command", entry_path))
                    .and_then(|g| read_reg_string(g.0, None))
                    .and_then(|cmd| parse_command_exe_path(&cmd));

                let dedup_key = exe_path
                    .as_ref()
                    .map(|p| p.to_ascii_lowercase())
                    .unwrap_or_else(|| display_name.to_ascii_lowercase());
                if !seen.insert(dedup_key) {
                    continue;
                }

                results.push(RegistryBrowserEntry {
                    key_name: sub,
                    display_name,
                    exe_path,
                });
            }
        }
        results
    }
}

#[cfg(not(windows))]
mod win_reg {
    use super::RegistryBrowserEntry;

    pub fn read_registry_browsers() -> Vec<RegistryBrowserEntry> {
        Vec::new()
    }
}

fn known_chromium_appdata_dirs(
    local: Option<&Path>,
    roaming: Option<&Path>,
) -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut list = Vec::new();
    if let Some(local) = local {
        list.push(("comet", "Comet", local.join(r"Perplexity\Comet\User Data")));
        list.push(("chrome", "Google Chrome", local.join(r"Google\Chrome\User Data")));
        list.push(("chrome-beta", "Google Chrome Beta", local.join(r"Google\Chrome Beta\User Data")));
        list.push(("chrome-canary", "Google Chrome Canary", local.join(r"Google\Chrome SxS\User Data")));
        list.push(("edge", "Microsoft Edge", local.join(r"Microsoft\Edge\User Data")));
        list.push(("edge-beta", "Microsoft Edge Beta", local.join(r"Microsoft\Edge Beta\User Data")));
        list.push(("edge-dev", "Microsoft Edge Dev", local.join(r"Microsoft\Edge Dev\User Data")));
        list.push(("brave", "Brave", local.join(r"BraveSoftware\Brave-Browser\User Data")));
        list.push(("brave-beta", "Brave Beta", local.join(r"BraveSoftware\Brave-Browser-Beta\User Data")));
        list.push(("brave-nightly", "Brave Nightly", local.join(r"BraveSoftware\Brave-Browser-Nightly\User Data")));
        list.push(("coccoc", "Cốc Cốc", local.join(r"CocCoc\Browser\User Data")));
        list.push(("vivaldi", "Vivaldi", local.join(r"Vivaldi\User Data")));
        list.push(("chromium", "Chromium", local.join(r"Chromium\User Data")));
        list.push(("thorium", "Thorium", local.join(r"Thorium\User Data")));
        list.push(("yandex", "Yandex Browser", local.join(r"Yandex\YandexBrowser\User Data")));

        // Arc UWP Store package path
        let packages = local.join("Packages");
        if let Ok(entries) = std::fs::read_dir(&packages) {
            for entry in entries.flatten() {
                let fname = entry.file_name();
                let name = fname.to_string_lossy();
                if name.starts_with("TheBrowserCompany.Arc_") {
                    let ud = entry.path().join(r"LocalCache\Local\Arc\User Data");
                    if ud.is_dir() {
                        list.push(("arc", "Arc", ud));
                    }
                }
            }
        }
    }
    if let Some(roaming) = roaming {
        list.push(("opera", "Opera", roaming.join(r"Opera Software\Opera Stable")));
        list.push(("opera-gx", "Opera GX", roaming.join(r"Opera Software\Opera GX Stable")));
    }
    list
}

fn known_gecko_appdata_dirs(roaming: Option<&Path>) -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut list = Vec::new();
    if let Some(roaming) = roaming {
        list.push(("zen", "Zen Browser", roaming.join("zen")));
        list.push(("firefox", "Firefox", roaming.join(r"Mozilla\Firefox")));
        list.push(("floorp", "Floorp", roaming.join("Floorp")));
        list.push(("librewolf", "LibreWolf", roaming.join("librewolf")));
        list.push(("waterfox", "Waterfox", roaming.join("Waterfox")));
        list.push(("mullvad", "Mullvad Browser", roaming.join(r"Mullvad\MullvadBrowser")));
    }
    list
}

fn resolve_root_from_registry_entry(
    entry: &RegistryBrowserEntry,
    local_app: Option<&Path>,
    roaming_app: Option<&Path>,
) -> Option<(String, String, BrowserEngineKind, PathBuf)> {
    let exe_str = entry.exe_path.as_deref().unwrap_or("");
    let exe_path = if exe_str.is_empty() {
        None
    } else {
        Some(Path::new(exe_str))
    };

    // 1. Sibling `..\User Data` when installed under `...\Application\*.exe`
    if let Some(exe) = exe_path {
        if let Some(app_dir) = exe.parent() {
            let app_folder = app_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if app_folder.eq_ignore_ascii_case("Application") {
                if let Some(product_dir) = app_dir.parent() {
                    let sibling_ud = product_dir.join("User Data");
                    let lower_ud = sibling_ud.to_string_lossy().to_ascii_lowercase();
                    if sibling_ud.is_dir()
                        && !lower_ud.contains("ferox")
                        && !lower_ud.contains("edgewebview")
                    {
                        return Some((
                            sanitize_slug(&entry.display_name),
                            entry.display_name.clone(),
                            BrowserEngineKind::Chromium,
                            sibling_ud,
                        ));
                    }
                }
            }
        }
    }

    // 2. Match against known rules using exe name / key / display name
    let haystack = format!(
        "{} {} {}",
        entry.key_name, entry.display_name, exe_str
    )
    .to_ascii_lowercase();

    if let Some(local) = local_app {
        let chromium_rules: &[(&[&str], &str, &str)] = &[
            (&["comet"], "comet", r"Perplexity\Comet\User Data"),
            (&["chrome sxs", "canary"], "chrome-canary", r"Google\Chrome SxS\User Data"),
            (&["chrome beta"], "chrome-beta", r"Google\Chrome Beta\User Data"),
            (&["google chrome", "chrome.exe"], "chrome", r"Google\Chrome\User Data"),
            (&["msedge beta", "edge beta"], "edge-beta", r"Microsoft\Edge Beta\User Data"),
            (&["msedge dev", "edge dev"], "edge-dev", r"Microsoft\Edge Dev\User Data"),
            (&["msedge.exe", "microsoft edge"], "edge", r"Microsoft\Edge\User Data"),
            (&["brave beta"], "brave-beta", r"BraveSoftware\Brave-Browser-Beta\User Data"),
            (&["brave nightly"], "brave-nightly", r"BraveSoftware\Brave-Browser-Nightly\User Data"),
            (&["brave.exe", "brave-browser", "brave"], "brave", r"BraveSoftware\Brave-Browser\User Data"),
            (&["coccoc", "cốc cốc", "browser.exe"], "coccoc", r"CocCoc\Browser\User Data"),
            (&["vivaldi"], "vivaldi", r"Vivaldi\User Data"),
            (&["thorium"], "thorium", r"Thorium\User Data"),
            (&["yandex"], "yandex", r"Yandex\YandexBrowser\User Data"),
            (&["chromium"], "chromium", r"Chromium\User Data"),
        ];
        for (patterns, slug, rel) in chromium_rules {
            if patterns.iter().any(|p| haystack.contains(p)) {
                let candidate = local.join(rel);
                if candidate.is_dir() {
                    return Some((
                        (*slug).to_string(),
                        entry.display_name.clone(),
                        BrowserEngineKind::Chromium,
                        candidate,
                    ));
                }
            }
        }
    }

    if let Some(roaming) = roaming_app {
        if haystack.contains("opera gx") {
            let p = roaming.join(r"Opera Software\Opera GX Stable");
            if p.is_dir() {
                return Some((
                    "opera-gx".to_string(),
                    entry.display_name.clone(),
                    BrowserEngineKind::Chromium,
                    p,
                ));
            }
        } else if haystack.contains("opera") {
            let p = roaming.join(r"Opera Software\Opera Stable");
            if p.is_dir() {
                return Some((
                    "opera".to_string(),
                    entry.display_name.clone(),
                    BrowserEngineKind::Chromium,
                    p,
                ));
            }
        }

        let gecko_rules: &[(&[&str], &str, &str)] = &[
            (&["zen browser", "zen.exe"], "zen", "zen"),
            (&["floorp"], "floorp", "Floorp"),
            (&["librewolf"], "librewolf", "librewolf"),
            (&["waterfox"], "waterfox", "Waterfox"),
            (&["mullvad"], "mullvad", r"Mullvad\MullvadBrowser"),
            (&["firefox", "mozilla"], "firefox", r"Mozilla\Firefox"),
        ];
        for (patterns, slug, rel) in gecko_rules {
            if patterns.iter().any(|p| haystack.contains(p)) {
                let candidate = roaming.join(rel);
                if candidate.is_dir() {
                    return Some((
                        (*slug).to_string(),
                        entry.display_name.clone(),
                        BrowserEngineKind::Gecko,
                        candidate,
                    ));
                }
            }
        }
    }

    // 3. Generic Program Files -> AppData heuristic
    if let Some(exe) = exe_path {
        let components: Vec<String> = exe
            .components()
            .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_string()))
            .collect();
        let pf_idx = components
            .iter()
            .position(|c| c.eq_ignore_ascii_case("Program Files") || c.eq_ignore_ascii_case("Program Files (x86)"));
        if let Some(idx) = pf_idx {
            let tail = &components[idx + 1..];
            // Expect [Vendor, Product, ..., *.exe] or [Product, ..., *.exe]
            let filtered: Vec<&str> = tail
                .iter()
                .map(|s| s.as_str())
                .filter(|s| {
                    !s.eq_ignore_ascii_case("Application")
                        && !s.to_ascii_lowercase().ends_with(".exe")
                })
                .collect();
            if let Some(local) = local_app {
                if filtered.len() >= 2 {
                    let p = local.join(filtered[0]).join(filtered[1]).join("User Data");
                    if p.is_dir() {
                        return Some((
                            sanitize_slug(&entry.display_name),
                            entry.display_name.clone(),
                            BrowserEngineKind::Chromium,
                            p,
                        ));
                    }
                }
                if let Some(first) = filtered.first() {
                    let p = local.join(first).join("User Data");
                    if p.is_dir() {
                        return Some((
                            sanitize_slug(&entry.display_name),
                            entry.display_name.clone(),
                            BrowserEngineKind::Chromium,
                            p,
                        ));
                    }
                }
            }
            if let Some(roaming) = roaming_app {
                let is_gecko_exe = exe.parent().is_some_and(|dir| {
                    dir.join("omni.ja").is_file()
                        || dir.join("xul.dll").is_file()
                        || dir.join("application.ini").is_file()
                });
                let engine = if is_gecko_exe {
                    BrowserEngineKind::Gecko
                } else {
                    BrowserEngineKind::Chromium
                };
                if filtered.len() >= 2 {
                    let p = roaming.join(filtered[0]).join(filtered[1]);
                    if p.join("profiles.ini").is_file() || p.join("Profiles").is_dir() {
                        return Some((
                            sanitize_slug(&entry.display_name),
                            entry.display_name.clone(),
                            engine,
                            p,
                        ));
                    }
                }
                if let Some(first) = filtered.first() {
                    let p = roaming.join(first);
                    if p.join("profiles.ini").is_file() || p.join("Profiles").is_dir() {
                        return Some((
                            sanitize_slug(&entry.display_name),
                            entry.display_name.clone(),
                            engine,
                            p,
                        ));
                    }
                }
            }
        }
    }

    None
}

fn should_skip_appdata_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "ferox"
            | "feroxbrowser"
            | "application data"
            | "history"
            | "temporary internet files"
            | "temp"
            | "packages"
            | "crashdumps"
            | "programs"
            | "pip"
            | "npm"
            | "node-gyp"
            | "squirreltemp"
            | "connecteddevicesplatform"
            | "d3dscache"
            | "diagnostics"
            | "fontcache"
            | "microsoft"
    ) || lower.starts_with('.')
}

fn looks_like_chromium_browser_dir(parent_dir: &Path, ud_dir: &Path) -> bool {
    if !ud_dir.join("Local State").is_file() {
        return false;
    }
    if parent_dir.join("Application").is_dir() {
        return true;
    }
    // Generic heuristic requires either Bookmarks in Default or multiple real profiles,
    // avoiding Electron/NW.js/RPG Maker games that only emit an empty Default/History.
    ud_dir.join("Default").join("Bookmarks").is_file()
        || ud_dir.join("Bookmarks").is_file()
}

#[allow(clippy::too_many_arguments)]
fn upsert_root(
    map: &mut BTreeMap<String, DiscoveredRoot>,
    slug: String,
    browser_name: String,
    kind: BrowserEngineKind,
    root_dir: PathBuf,
    exe_path: Option<String>,
    via_registry: bool,
    via_appdata: bool,
) {
    if !root_dir.is_dir() {
        return;
    }
    let key = normalize_path_key(&root_dir);
    if let Some(existing) = map.get_mut(&key) {
        if via_registry {
            existing.via_registry = true;
            if !browser_name.is_empty() {
                existing.browser_name = browser_name;
            }
            if existing.exe_path.is_none() {
                existing.exe_path = exe_path;
            }
        }
        if via_appdata {
            existing.via_appdata = true;
        }
    } else {
        map.insert(
            key,
            DiscoveredRoot {
                slug,
                browser_name,
                kind,
                root_dir,
                exe_path,
                via_registry,
                via_appdata,
            },
        );
    }
}

fn parse_chromium_local_state_profiles(root_dir: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let local_state = root_dir.join("Local State");
    let Ok(raw) = std::fs::read_to_string(&local_state) else {
        return map;
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return map;
    };
    let Some(info_cache) = json
        .get("profile")
        .and_then(|p| p.get("info_cache"))
        .and_then(|c| c.as_object())
    else {
        return map;
    };
    for (dir_key, meta) in info_cache {
        let label = meta
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                meta.get("gaia_name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(dir_key.as_str());
        map.insert(dir_key.clone(), label.to_string());
    }
    map
}

fn chromium_profile_sort_key(dir_key: &str) -> (u8, u32, String) {
    if dir_key.eq_ignore_ascii_case("Default") {
        return (0, 0, String::new());
    }
    if let Some(rest) = dir_key.strip_prefix("Profile ") {
        if let Ok(num) = rest.trim().parse::<u32>() {
            return (1, num, dir_key.to_ascii_lowercase());
        }
    }
    (2, u32::MAX, dir_key.to_ascii_lowercase())
}

fn discover_chromium_profiles(root_dir: &Path) -> Vec<DiscoveredProfile> {
    let mut profiles = Vec::new();
    let name_map = parse_chromium_local_state_profiles(root_dir);

    // Direct profile root (e.g. Opera Stable / Opera GX Stable)
    let direct_bm = file_info_nonzero(&root_dir.join("Bookmarks"));
    let direct_hist = file_info_nonzero(&root_dir.join("History"));
    if direct_bm.is_some() || direct_hist.is_some() {
        let (bookmarks_path, bookmarks_size) = match direct_bm {
            Some((p, sz)) => (Some(p), sz),
            None => (None, 0),
        };
        let (history_path, history_size) = match direct_hist {
            Some((p, sz)) => (Some(p), sz),
            None => (None, 0),
        };
        profiles.push(DiscoveredProfile {
            key: "Default".to_string(),
            profile_name: name_map
                .get("Default")
                .cloned()
                .unwrap_or_else(|| "Default".to_string()),
            profile_dir: root_dir.to_path_buf(),
            bookmarks_path,
            bookmarks_size,
            history_path,
            history_size,
            is_default: true,
        });
        return profiles;
    }

    let Ok(entries) = std::fs::read_dir(root_dir) else {
        return profiles;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let dir_key = entry.file_name().to_string_lossy().to_string();
        let lower = dir_key.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "guest profile"
                | "system profile"
                | "crashpad"
                | "shadercache"
                | "grshadercache"
                | "graphiteDawncache"
                | "component_crx_cache"
                | "extensions_crx_cache"
        ) {
            continue;
        }

        let bm = file_info_nonzero(&p.join("Bookmarks"));
        let hist = file_info_nonzero(&p.join("History"));
        if bm.is_none() && hist.is_none() {
            continue;
        }
        let (bookmarks_path, bookmarks_size) = match bm {
            Some((path, sz)) => (Some(path), sz),
            None => (None, 0),
        };
        let (history_path, history_size) = match hist {
            Some((path, sz)) => (Some(path), sz),
            None => (None, 0),
        };
        let display = name_map
            .get(&dir_key)
            .cloned()
            .unwrap_or_else(|| dir_key.clone());
        let is_default = dir_key.eq_ignore_ascii_case("Default");
        profiles.push(DiscoveredProfile {
            key: dir_key,
            profile_name: display,
            profile_dir: p,
            bookmarks_path,
            bookmarks_size,
            history_path,
            history_size,
            is_default,
        });
    }

    profiles.sort_by(|a, b| {
        chromium_profile_sort_key(&a.key).cmp(&chromium_profile_sort_key(&b.key))
    });
    profiles
}

struct GeckoIniProfile {
    name: String,
    is_relative: bool,
    path: String,
    is_default: bool,
}

fn parse_gecko_profiles_ini(root_dir: &Path) -> Vec<GeckoIniProfile> {
    let ini_path = root_dir.join("profiles.ini");
    let Ok(raw) = std::fs::read_to_string(&ini_path) else {
        return Vec::new();
    };
    let mut parsed = Vec::new();
    let mut in_profile = false;
    let mut cur = GeckoIniProfile {
        name: String::new(),
        is_relative: true,
        path: String::new(),
        is_default: false,
    };

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_profile && !cur.path.is_empty() {
                parsed.push(cur);
            }
            let sec = &line[1..line.len() - 1];
            in_profile = sec.to_ascii_lowercase().starts_with("profile");
            cur = GeckoIniProfile {
                name: String::new(),
                is_relative: true,
                path: String::new(),
                is_default: false,
            };
            continue;
        }
        if !in_profile {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Name") {
                cur.name = val.to_string();
            } else if key.eq_ignore_ascii_case("IsRelative") {
                cur.is_relative = val == "1";
            } else if key.eq_ignore_ascii_case("Path") {
                cur.path = val.to_string();
            } else if key.eq_ignore_ascii_case("Default") {
                cur.is_default = val == "1";
            }
        }
    }
    if in_profile && !cur.path.is_empty() {
        parsed.push(cur);
    }
    parsed
}

fn discover_gecko_profiles(root_dir: &Path) -> Vec<DiscoveredProfile> {
    let mut profiles = Vec::new();
    let mut seen_dirs = HashSet::new();

    for ini in parse_gecko_profiles_ini(root_dir) {
        let rel_normalized = ini.path.replace('/', r"\");
        let prof_dir = if ini.is_relative {
            root_dir.join(rel_normalized)
        } else {
            PathBuf::from(rel_normalized)
        };
        let norm_key = normalize_path_key(&prof_dir);
        if !seen_dirs.insert(norm_key) {
            continue;
        }
        let places = prof_dir.join("places.sqlite");
        if let Some((p_str, sz)) = file_info_nonzero(&places) {
            let dir_name = prof_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("default")
                .to_string();
            let label = if ini.name.trim().is_empty() {
                dir_name.clone()
            } else {
                ini.name.trim().to_string()
            };
            profiles.push(DiscoveredProfile {
                key: dir_name,
                profile_name: label,
                profile_dir: prof_dir,
                bookmarks_path: Some(p_str.clone()),
                bookmarks_size: sz,
                history_path: Some(p_str),
                history_size: sz,
                is_default: ini.is_default,
            });
        }
    }

    // Fallback scan inside `<root>/Profiles/*` or direct children
    let scan_parent = if root_dir.join("Profiles").is_dir() {
        root_dir.join("Profiles")
    } else {
        root_dir.to_path_buf()
    };
    if let Ok(entries) = std::fs::read_dir(&scan_parent) {
        for entry in entries.flatten() {
            let prof_dir = entry.path();
            if !prof_dir.is_dir() {
                continue;
            }
            let norm_key = normalize_path_key(&prof_dir);
            if !seen_dirs.insert(norm_key) {
                continue;
            }
            let places = prof_dir.join("places.sqlite");
            if let Some((p_str, sz)) = file_info_nonzero(&places) {
                let dir_name = entry.file_name().to_string_lossy().to_string();
                profiles.push(DiscoveredProfile {
                    key: dir_name.clone(),
                    profile_name: dir_name,
                    profile_dir: prof_dir,
                    bookmarks_path: Some(p_str.clone()),
                    bookmarks_size: sz,
                    history_path: Some(p_str),
                    history_size: sz,
                    is_default: false,
                });
            }
        }
    }

    profiles.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| b.history_size.cmp(&a.history_size))
    });
    profiles
}

pub fn detect_installed_browsers() -> Vec<DetectedBrowser> {
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming_app = std::env::var_os("APPDATA").map(PathBuf::from);
    let mut roots: BTreeMap<String, DiscoveredRoot> = BTreeMap::new();

    // Tier A: Windows Registry (`StartMenuInternet`)
    for reg_entry in win_reg::read_registry_browsers() {
        if let Some((slug, browser_name, kind, root_dir)) = resolve_root_from_registry_entry(
            &reg_entry,
            local_app.as_deref(),
            roaming_app.as_deref(),
        ) {
            upsert_root(
                &mut roots,
                slug,
                browser_name,
                kind,
                root_dir,
                reg_entry.exe_path,
                true,
                false,
            );
        }
    }

    // Tier B1: Known Chromium & Gecko AppData locations
    for (slug, name, root_dir) in
        known_chromium_appdata_dirs(local_app.as_deref(), roaming_app.as_deref())
    {
        upsert_root(
            &mut roots,
            slug.to_string(),
            name.to_string(),
            BrowserEngineKind::Chromium,
            root_dir,
            None,
            false,
            true,
        );
    }
    for (slug, name, root_dir) in known_gecko_appdata_dirs(roaming_app.as_deref()) {
        upsert_root(
            &mut roots,
            slug.to_string(),
            name.to_string(),
            BrowserEngineKind::Gecko,
            root_dir,
            None,
            false,
            true,
        );
    }

    // Tier B2: Bounded depth-2 scan of %LOCALAPPDATA% for Chromium (`Local State` + `User Data`)
    if let Some(ref local) = local_app {
        if let Ok(vendors) = std::fs::read_dir(local) {
            for v_entry in vendors.flatten() {
                let v_path = v_entry.path();
                if v_entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) || !v_path.is_dir() {
                    continue;
                }
                let v_name = v_entry.file_name().to_string_lossy().to_string();
                if should_skip_appdata_dir(&v_name) {
                    continue;
                }
                let direct_ud = v_path.join("User Data");
                if looks_like_chromium_browser_dir(&v_path, &direct_ud) {
                    upsert_root(
                        &mut roots,
                        sanitize_slug(&v_name),
                        v_name.clone(),
                        BrowserEngineKind::Chromium,
                        direct_ud,
                        None,
                        false,
                        true,
                    );
                }
                if let Ok(products) = std::fs::read_dir(&v_path) {
                    for p_entry in products.flatten() {
                        let p_path = p_entry.path();
                        if p_entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) || !p_path.is_dir() {
                            continue;
                        }
                        let p_name = p_entry.file_name().to_string_lossy().to_string();
                        if should_skip_appdata_dir(&p_name) {
                            continue;
                        }
                        let nested_ud = p_path.join("User Data");
                        if looks_like_chromium_browser_dir(&p_path, &nested_ud) {
                            upsert_root(
                                &mut roots,
                                sanitize_slug(&p_name),
                                p_name,
                                BrowserEngineKind::Chromium,
                                nested_ud,
                                None,
                                false,
                                true,
                            );
                        }
                    }
                }
            }
        }
    }

    // Tier B3: Bounded depth-2 scan of %APPDATA% for Gecko (`profiles.ini`)
    if let Some(ref roaming) = roaming_app {
        if let Ok(vendors) = std::fs::read_dir(roaming) {
            for v_entry in vendors.flatten() {
                let v_path = v_entry.path();
                if !v_path.is_dir() {
                    continue;
                }
                let v_name = v_entry.file_name().to_string_lossy().to_string();
                if should_skip_appdata_dir(&v_name) {
                    continue;
                }
                if v_path.join("profiles.ini").is_file() {
                    upsert_root(
                        &mut roots,
                        sanitize_slug(&v_name),
                        v_name.clone(),
                        BrowserEngineKind::Gecko,
                        v_path.clone(),
                        None,
                        false,
                        true,
                    );
                }
                if let Ok(products) = std::fs::read_dir(&v_path) {
                    for p_entry in products.flatten() {
                        let p_path = p_entry.path();
                        if !p_path.is_dir() {
                            continue;
                        }
                        let p_name = p_entry.file_name().to_string_lossy().to_string();
                        if should_skip_appdata_dir(&p_name) {
                            continue;
                        }
                        if p_path.join("profiles.ini").is_file() {
                            upsert_root(
                                &mut roots,
                                sanitize_slug(&p_name),
                                p_name,
                                BrowserEngineKind::Gecko,
                                p_path,
                                None,
                                false,
                                true,
                            );
                        }
                    }
                }
            }
        }
    }

    // Tier C: Enumerate profiles and locate exact files for every discovered root
    let mut found = Vec::new();
    let mut used_ids = HashSet::new();

    for root in roots.into_values() {
        let detected_via = match (root.via_registry, root.via_appdata) {
            (true, true) => "Registry + AppData",
            (true, false) => "Registry",
            (false, true) => "AppData",
            (false, false) => "Local",
        }
        .to_string();

        let profiles = match root.kind {
            BrowserEngineKind::Chromium => discover_chromium_profiles(&root.root_dir),
            BrowserEngineKind::Gecko => discover_gecko_profiles(&root.root_dir),
        };
        let multi = profiles.len() > 1;

        for prof in profiles {
            let base_id = format!("{}:{}", root.slug, sanitize_slug(&prof.key));
            let mut id = base_id.clone();
            let mut suffix = 2usize;
            while !used_ids.insert(id.clone()) {
                id = format!("{}-{}", base_id, suffix);
                suffix += 1;
            }

            let display_name = if multi {
                format!("{} — {}", root.browser_name, prof.profile_name)
            } else {
                root.browser_name.clone()
            };

            found.push(DetectedBrowser {
                id,
                name: display_name,
                browser_name: root.browser_name.clone(),
                profile_name: prof.profile_name,
                kind: root.kind,
                detected_via: detected_via.clone(),
                exe_path: root.exe_path.clone(),
                profile_dir: prof.profile_dir.to_string_lossy().to_string(),
                bookmarks_path: prof.bookmarks_path,
                bookmarks_size: prof.bookmarks_size,
                history_path: prof.history_path,
                history_size: prof.history_size,
            });
        }
    }

    found.sort_by(|a, b| {
        let a_reg = a.detected_via.starts_with("Registry");
        let b_reg = b.detected_via.starts_with("Registry");
        b_reg
            .cmp(&a_reg)
            .then_with(|| {
                let a_tot = a.bookmarks_size + a.history_size;
                let b_tot = b.bookmarks_size + b.history_size;
                b_tot.cmp(&a_tot)
            })
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    found
}

pub fn read_chromium_history(
    history_path: &Path,
    limit: usize,
) -> Result<Vec<(String, String, i64, i64)>, String> {
    let copy = TempSqliteCopy::from_source(history_path)?;
    let conn = Connection::open(&copy.db_path)
        .map_err(|e| format!("Không mở được CSDL lịch sử Chromium: {}", e))?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(NULLIF(TRIM(title), ''), url),
                    url,
                    CASE WHEN visit_count > 0 THEN visit_count ELSE 1 END,
                    CASE WHEN last_visit_time > 11644473600000000
                         THEN (last_visit_time - 11644473600000000) / 1000000
                         ELSE 0 END
             FROM urls
             WHERE (url LIKE 'http://%' OR url LIKE 'https://%') AND hidden = 0
             ORDER BY last_visit_time DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("Lỗi truy vấn lịch sử Chromium: {}", e))?;
    let rows = stmt
        .query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| format!("Không đọc được lịch sử Chromium: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

fn normalize_gecko_folder(raw: &str) -> String {
    match raw.trim() {
        "" | "menu" => "Menu dấu trang".to_string(),
        "toolbar" => "Thanh dấu trang".to_string(),
        "unfiled" => "Dấu trang khác".to_string(),
        "mobile" => "Di động".to_string(),
        other => other.to_string(),
    }
}

pub fn read_gecko_bookmarks(places_path: &Path) -> Result<Vec<(String, String, String)>, String> {
    let copy = TempSqliteCopy::from_source(places_path)?;
    let conn = Connection::open(&copy.db_path)
        .map_err(|e| format!("Không mở được places.sqlite: {}", e))?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(NULLIF(TRIM(b.title), ''), NULLIF(TRIM(p.title), ''), p.url),
                    p.url,
                    COALESCE(parent.title, '')
             FROM moz_bookmarks b
             JOIN moz_places p ON b.fk = p.id
             LEFT JOIN moz_bookmarks parent ON b.parent = parent.id
             WHERE b.type = 1
               AND (p.url LIKE 'http://%' OR p.url LIKE 'https://%')
             ORDER BY b.id ASC",
        )
        .map_err(|e| format!("Lỗi truy vấn dấu trang Firefox/Zen: {}", e))?;
    let rows = stmt
        .query_map([], |row| {
            let title: String = row.get(0)?;
            let url: String = row.get(1)?;
            let raw_folder: String = row.get(2)?;
            Ok((title, url, normalize_gecko_folder(&raw_folder)))
        })
        .map_err(|e| format!("Không đọc được dấu trang Firefox/Zen: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

pub fn read_gecko_history(
    places_path: &Path,
    limit: usize,
) -> Result<Vec<(String, String, i64, i64)>, String> {
    let copy = TempSqliteCopy::from_source(places_path)?;
    let conn = Connection::open(&copy.db_path)
        .map_err(|e| format!("Không mở được places.sqlite: {}", e))?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(NULLIF(TRIM(title), ''), url),
                    url,
                    CASE WHEN visit_count > 0 THEN visit_count ELSE 1 END,
                    COALESCE(last_visit_date / 1000000, 0)
             FROM moz_places
             WHERE (url LIKE 'http://%' OR url LIKE 'https://%')
               AND visit_count > 0
               AND hidden = 0
             ORDER BY last_visit_date DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("Lỗi truy vấn lịch sử Firefox/Zen: {}", e))?;
    let rows = stmt
        .query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| format!("Không đọc được lịch sử Firefox/Zen: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

#[allow(clippy::type_complexity)]
pub fn import_from_detected_browser(
    browser: &DetectedBrowser,
    want_bookmarks: bool,
    want_history: bool,
) -> Result<(Vec<(String, String, String)>, Vec<(String, String, i64, i64)>), String> {
    let mut bookmarks = Vec::new();
    let mut history = Vec::new();

    match browser.kind {
        BrowserEngineKind::Chromium => {
            if want_bookmarks {
                if let Some(ref p) = browser.bookmarks_path {
                    let raw = std::fs::read_to_string(p)
                        .map_err(|e| format!("Không đọc được dấu trang {}: {}", browser.name, e))?;
                    bookmarks = parse_chromium_bookmarks_json(&raw)?;
                }
            }
            if want_history {
                if let Some(ref p) = browser.history_path {
                    history = read_chromium_history(Path::new(p), DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
            }
        }
        BrowserEngineKind::Gecko => {
            if want_bookmarks {
                if let Some(ref p) = browser.bookmarks_path {
                    bookmarks = read_gecko_bookmarks(Path::new(p))?;
                }
            }
            if want_history {
                if let Some(ref p) = browser.history_path {
                    history = read_gecko_history(Path::new(p), DEFAULT_HISTORY_IMPORT_LIMIT)?;
                }
            }
        }
    }

    Ok((bookmarks, history))
}

fn collect_chromium_node(node: &Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if node_type == "url" {
        let url = node.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let title = node
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(url)
                .trim();
            out.push((
                if title.is_empty() { url.to_string() } else { title.to_string() },
                url.to_string(),
                folder.to_string(),
            ));
        }
        return;
    }

    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        let name = node.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let next_folder = if name.is_empty() {
            folder.to_string()
        } else {
            name.to_string()
        };
        for child in children {
            collect_chromium_node(child, &next_folder, out);
        }
    }
}

pub fn parse_chromium_bookmarks_json(raw: &str) -> Result<Vec<(String, String, String)>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("JSON dấu trang không hợp lệ: {}", e))?;
    let mut out = Vec::new();
    let Some(roots) = root.get("roots").and_then(|v| v.as_object()) else {
        return Ok(out);
    };
    for (root_key, root_val) in roots {
        let default_folder = match root_key.as_str() {
            "bookmark_bar" => "Thanh dấu trang",
            "other" => "Dấu trang khác",
            "synced" => "Đồng bộ",
            _ => "Đã nhập",
        };
        collect_chromium_node(root_val, default_folder, &mut out);
    }
    Ok(out)
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn extract_attr_ci(tag_body: &str, attr_name: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{}=", attr_name.to_ascii_lowercase());
    let idx = lower.find(&needle)?;
    let after = tag_body[idx + needle.len()..].trim_start();
    let quote = after.chars().next()?;
    if quote == '"' || quote == '\'' {
        let rest = &after[quote.len_utf8()..];
        let end = rest.find(quote)?;
        Some(decode_html_entities(&rest[..end]))
    } else {
        let end = after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len());
        Some(decode_html_entities(&after[..end]))
    }
}

pub fn parse_netscape_bookmarks_html(raw: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut current_folder = "Thanh dấu trang".to_string();
    let mut cursor = 0usize;
    let lower = raw.to_ascii_lowercase();

    while cursor < raw.len() {
        let Some(rel_lt) = raw[cursor..].find('<') else {
            break;
        };
        let tag_start = cursor + rel_lt;
        let Some(rel_gt) = raw[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + rel_gt;
        let tag_inner = &raw[tag_start + 1..tag_end];
        let tag_inner_lower = &lower[tag_start + 1..tag_end];
        let trimmed_lower = tag_inner_lower.trim_start();

        if trimmed_lower.starts_with("h3") {
            if let Some(close_rel) = lower[tag_end + 1..].find("</h3>") {
                let text = decode_html_entities(raw[tag_end + 1..tag_end + 1 + close_rel].trim());
                if !text.is_empty() {
                    current_folder = text;
                }
                cursor = tag_end + 1 + close_rel + 5;
                continue;
            }
        } else if trimmed_lower.starts_with("a ") || trimmed_lower.starts_with("a\t") {
            if let Some(href) = extract_attr_ci(tag_inner, "href") {
                if let Some(close_rel) = lower[tag_end + 1..].find("</a>") {
                    let href_trimmed = href.trim();
                    let hlow = href_trimmed.to_ascii_lowercase();
                    if hlow.starts_with("http://") || hlow.starts_with("https://") {
                        let title_raw =
                            decode_html_entities(raw[tag_end + 1..tag_end + 1 + close_rel].trim());
                        let title = if title_raw.is_empty() {
                            href_trimmed.to_string()
                        } else {
                            title_raw
                        };
                        out.push((title, href_trimmed.to_string(), current_folder.clone()));
                    }
                    cursor = tag_end + 1 + close_rel + 4;
                    continue;
                }
            }
        }
        cursor = tag_end + 1;
    }
    out
}

pub fn export_netscape_bookmarks_html(items: &[BookmarkItem]) -> String {
    use std::collections::BTreeMap;
    let mut grouped: BTreeMap<String, Vec<&BookmarkItem>> = BTreeMap::new();
    for item in items {
        let folder = if item.folder.trim().is_empty() {
            "Thanh dấu trang".to_string()
        } else {
            item.folder.clone()
        };
        grouped.entry(folder).or_default().push(item);
    }

    let mut html = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Ferox Bookmarks</TITLE>\n\
         <H1>Ferox Bookmarks</H1>\n\
         <DL><p>\n",
    );
    for (folder, entries) in grouped {
        html.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", escape_html(&folder)));
        for bm in entries {
            html.push_str(&format!(
                "        <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                escape_html(&bm.url),
                bm.created_at.max(0),
                escape_html(&bm.title)
            ));
        }
        html.push_str("    </DL><p>\n");
    }
    html.push_str("</DL><p>\n");
    html
}

pub fn default_export_path() -> PathBuf {
    let stamp = Local::now().format("%Y%m%d").to_string();
    let filename = format!("ferox-bookmarks-{}.html", stamp);
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let dl = profile.join("Downloads");
        if dl.is_dir() {
            return dl.join(filename);
        }
        return profile.join(filename);
    }
    PathBuf::from(filename)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_chromium_bookmarks_json_nested_and_filtered() {
        let sample = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/" },
                        { "type": "url", "name": "Bookmarklet", "url": "javascript:alert(1)" },
                        {
                            "type": "folder",
                            "name": "Dev",
                            "children": [
                                { "type": "url", "name": "GitHub", "url": "https://github.com/" }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "name": "Other bookmarks",
                    "children": []
                }
            }
        }"#;

        let parsed = parse_chromium_bookmarks_json(sample).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], ("Rust".to_string(), "https://www.rust-lang.org/".to_string(), "Bookmarks bar".to_string()));
        assert_eq!(parsed[1], ("GitHub".to_string(), "https://github.com/".to_string(), "Dev".to_string()));
    }

    #[test]
    fn test_netscape_html_export_import_roundtrip() {
        let items = vec![
            BookmarkItem {
                id: 1,
                title: "Docs & Guides <Ferox>".to_string(),
                url: "https://example.com/?a=1&b=2".to_string(),
                folder: "Work".to_string(),
                created_at: 1700000000,
            },
            BookmarkItem {
                id: 2,
                title: "Rust".to_string(),
                url: "https://www.rust-lang.org/".to_string(),
                folder: "Thanh dấu trang".to_string(),
                created_at: 1700000001,
            },
        ];

        let html = export_netscape_bookmarks_html(&items);
        let parsed = parse_netscape_bookmarks_html(&html);
        assert_eq!(parsed.len(), 2);
        assert!(parsed.iter().any(|(t, u, f)| {
            t == "Docs & Guides <Ferox>" && u == "https://example.com/?a=1&b=2" && f == "Work"
        }));
        assert!(parsed.iter().any(|(t, u, f)| {
            t == "Rust" && u == "https://www.rust-lang.org/" && f == "Thanh dấu trang"
        }));
    }

    #[test]
    fn test_read_chromium_history_and_gecko_places() {
        let dir = std::env::temp_dir().join(format!("ferox_imp_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let chrom_path = dir.join("History");
        {
            let c = Connection::open(&chrom_path).unwrap();
            c.execute_batch(
                "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
                 INSERT INTO urls VALUES(1, 'https://rust-lang.org/', 'Rust', 4, 1, 13380000000000000, 0);
                 INSERT INTO urls VALUES(2, 'https://hidden.example/', 'Hidden', 1, 0, 13380000000000000, 1);
                 INSERT INTO urls VALUES(3, 'chrome://settings', 'Settings', 2, 0, 13380000000000000, 0);",
            )
            .unwrap();
        }
        let chrom_hist = read_chromium_history(&chrom_path, 50).unwrap();
        assert_eq!(chrom_hist.len(), 1);
        assert_eq!(chrom_hist[0].0, "Rust");
        assert_eq!(chrom_hist[0].1, "https://rust-lang.org/");
        assert_eq!(chrom_hist[0].2, 4);
        assert_eq!(chrom_hist[0].3, (13_380_000_000_000_000i64 - 11_644_473_600_000_000i64) / 1_000_000);

        let places_path = dir.join("places.sqlite");
        {
            let c = Connection::open(&places_path).unwrap();
            c.execute_batch(
                "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, hidden INTEGER, last_visit_date INTEGER);
                 CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT);
                 INSERT INTO moz_places VALUES(10, 'https://zen-browser.app/', 'Zen', 7, 0, 1734000000000000);
                 INSERT INTO moz_places VALUES(11, 'about:config', 'Config', 3, 0, 1734000000000000);
                 INSERT INTO moz_bookmarks VALUES(1, 2, NULL, 0, 'toolbar');
                 INSERT INTO moz_bookmarks VALUES(2, 1, 10, 1, 'Zen Browser');
                 INSERT INTO moz_bookmarks VALUES(3, 1, 11, 1, 'Ignored About');",
            )
            .unwrap();
        }
        let gecko_bms = read_gecko_bookmarks(&places_path).unwrap();
        assert_eq!(gecko_bms.len(), 1);
        assert_eq!(
            gecko_bms[0],
            (
                "Zen Browser".to_string(),
                "https://zen-browser.app/".to_string(),
                "Thanh dấu trang".to_string()
            )
        );
        let gecko_hist = read_gecko_history(&places_path, 50).unwrap();
        assert_eq!(gecko_hist.len(), 1);
        assert_eq!(gecko_hist[0], ("Zen".to_string(), "https://zen-browser.app/".to_string(), 7, 1734000000));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_command_exe_path() {
        assert_eq!(
            parse_command_exe_path(r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#),
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string())
        );
        assert_eq!(
            parse_command_exe_path(r#"C:\Apps\Comet\Application\comet.exe --profile-directory=Default"#),
            Some(r"C:\Apps\Comet\Application\comet.exe".to_string())
        );
        assert_eq!(parse_command_exe_path("   "), None);
    }

    #[test]
    fn test_discover_chromium_multi_profile_with_local_state() {
        let dir = std::env::temp_dir().join(format!("ferox_chrom_prof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Default")).unwrap();
        std::fs::create_dir_all(dir.join("Profile 1")).unwrap();
        std::fs::create_dir_all(dir.join("Guest Profile")).unwrap();

        std::fs::write(
            dir.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"gaia_name":"Work Account"}}}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("Default").join("Bookmarks"), r#"{"roots":{}}"#).unwrap();
        std::fs::write(dir.join("Default").join("History"), b"sqlite-stub").unwrap();
        std::fs::write(dir.join("Profile 1").join("History"), b"sqlite-stub-2").unwrap();
        std::fs::write(dir.join("Guest Profile").join("History"), b"ignored").unwrap();

        let profiles = discover_chromium_profiles(&dir);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].key, "Default");
        assert_eq!(profiles[0].profile_name, "Personal");
        assert!(profiles[0].bookmarks_path.is_some());
        assert!(profiles[0].history_path.is_some());
        assert_eq!(profiles[1].key, "Profile 1");
        assert_eq!(profiles[1].profile_name, "Work Account");
        assert!(profiles[1].bookmarks_path.is_none());
        assert!(profiles[1].history_path.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_discover_gecko_profiles_ini_and_fallback() {
        let dir = std::env::temp_dir().join(format!("ferox_gecko_prof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p1 = dir.join("Profiles").join("abc.default-release");
        let p2 = dir.join("Profiles").join("xyz.extra");
        std::fs::create_dir_all(&p1).unwrap();
        std::fs::create_dir_all(&p2).unwrap();

        std::fs::write(p1.join("places.sqlite"), b"gecko-places-1").unwrap();
        std::fs::write(p2.join("places.sqlite"), b"gecko-places-2-larger").unwrap();
        std::fs::write(
            dir.join("profiles.ini"),
            "[Profile0]\nName=Main Zen\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n",
        )
        .unwrap();

        let profiles = discover_gecko_profiles(&dir);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].profile_name, "Main Zen");
        assert!(profiles[0].is_default);
        assert_eq!(profiles[1].profile_name, "xyz.extra");
        assert!(!profiles[1].is_default);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_detect_installed_browsers_runs_cleanly() {
        let detected = detect_installed_browsers();
        for b in &detected {
            assert!(!b.id.is_empty());
            assert!(!b.name.is_empty());
            assert!(b.bookmarks_path.is_some() || b.history_path.is_some());
            assert!(!b.browser_name.to_ascii_lowercase().contains("ferox"));
            println!(
                "[DETECT] {} | id={} | via={} | bm={:?} ({}) | hist={:?} ({})",
                b.name,
                b.id,
                b.detected_via,
                b.bookmarks_path,
                b.bookmarks_size,
                b.history_path,
                b.history_size
            );
        }
    }
}
