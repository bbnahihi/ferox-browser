use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::registry::{is_ferox_entry, read_registry_browsers, RegistryBrowserEntry};
use super::{BrowserEngineKind, DetectedBrowser};

#[derive(Clone, Copy)]
enum AppDataBase {
    Local,
    Roaming,
}

struct KnownBrowserDef {
    slug: &'static str,
    display_name: &'static str,
    kind: BrowserEngineKind,
    base: AppDataBase,
    rel_dir: &'static str,
    registry_patterns: &'static [&'static str],
}

// Ordered specifically so more-specific variants (Canary/Beta/Dev/GX) match before base names.
const KNOWN_BROWSERS: &[KnownBrowserDef] = &[
    KnownBrowserDef {
        slug: "comet",
        display_name: "Comet",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Perplexity\Comet\User Data",
        registry_patterns: &["comet"],
    },
    KnownBrowserDef {
        slug: "chrome-canary",
        display_name: "Google Chrome Canary",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Google\Chrome SxS\User Data",
        registry_patterns: &["chrome sxs", "canary"],
    },
    KnownBrowserDef {
        slug: "chrome-beta",
        display_name: "Google Chrome Beta",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Google\Chrome Beta\User Data",
        registry_patterns: &["chrome beta"],
    },
    KnownBrowserDef {
        slug: "chrome",
        display_name: "Google Chrome",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Google\Chrome\User Data",
        registry_patterns: &["google chrome", "chrome.exe"],
    },
    KnownBrowserDef {
        slug: "edge-beta",
        display_name: "Microsoft Edge Beta",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Microsoft\Edge Beta\User Data",
        registry_patterns: &["msedge beta", "edge beta"],
    },
    KnownBrowserDef {
        slug: "edge-dev",
        display_name: "Microsoft Edge Dev",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Microsoft\Edge Dev\User Data",
        registry_patterns: &["msedge dev", "edge dev"],
    },
    KnownBrowserDef {
        slug: "edge",
        display_name: "Microsoft Edge",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Microsoft\Edge\User Data",
        registry_patterns: &["msedge.exe", "microsoft edge"],
    },
    KnownBrowserDef {
        slug: "brave-beta",
        display_name: "Brave Beta",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"BraveSoftware\Brave-Browser-Beta\User Data",
        registry_patterns: &["brave beta"],
    },
    KnownBrowserDef {
        slug: "brave-nightly",
        display_name: "Brave Nightly",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"BraveSoftware\Brave-Browser-Nightly\User Data",
        registry_patterns: &["brave nightly"],
    },
    KnownBrowserDef {
        slug: "brave",
        display_name: "Brave",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"BraveSoftware\Brave-Browser\User Data",
        registry_patterns: &["brave.exe", "brave-browser", "brave"],
    },
    KnownBrowserDef {
        slug: "yandex",
        display_name: "Yandex Browser",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Yandex\YandexBrowser\User Data",
        registry_patterns: &["yandex"],
    },
    KnownBrowserDef {
        slug: "coccoc",
        display_name: "Cốc Cốc",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"CocCoc\Browser\User Data",
        registry_patterns: &["coccoc", "cốc cốc", "browser.exe"],
    },
    KnownBrowserDef {
        slug: "vivaldi",
        display_name: "Vivaldi",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Vivaldi\User Data",
        registry_patterns: &["vivaldi"],
    },
    KnownBrowserDef {
        slug: "thorium",
        display_name: "Thorium",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Thorium\User Data",
        registry_patterns: &["thorium"],
    },
    KnownBrowserDef {
        slug: "chromium",
        display_name: "Chromium",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Local,
        rel_dir: r"Chromium\User Data",
        registry_patterns: &["chromium"],
    },
    KnownBrowserDef {
        slug: "opera-gx",
        display_name: "Opera GX",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Roaming,
        rel_dir: r"Opera Software\Opera GX Stable",
        registry_patterns: &["opera gx"],
    },
    KnownBrowserDef {
        slug: "opera",
        display_name: "Opera",
        kind: BrowserEngineKind::Chromium,
        base: AppDataBase::Roaming,
        rel_dir: r"Opera Software\Opera Stable",
        registry_patterns: &["opera"],
    },
    KnownBrowserDef {
        slug: "zen",
        display_name: "Zen Browser",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: "zen",
        registry_patterns: &["zen browser", "zen.exe"],
    },
    KnownBrowserDef {
        slug: "floorp",
        display_name: "Floorp",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: "Floorp",
        registry_patterns: &["floorp"],
    },
    KnownBrowserDef {
        slug: "librewolf",
        display_name: "LibreWolf",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: "librewolf",
        registry_patterns: &["librewolf"],
    },
    KnownBrowserDef {
        slug: "waterfox",
        display_name: "Waterfox",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: "Waterfox",
        registry_patterns: &["waterfox"],
    },
    KnownBrowserDef {
        slug: "mullvad",
        display_name: "Mullvad Browser",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: r"Mullvad\MullvadBrowser",
        registry_patterns: &["mullvad"],
    },
    KnownBrowserDef {
        slug: "firefox",
        display_name: "Firefox",
        kind: BrowserEngineKind::Gecko,
        base: AppDataBase::Roaming,
        rel_dir: r"Mozilla\Firefox",
        registry_patterns: &["firefox", "mozilla"],
    },
];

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
pub(super) struct DiscoveredProfile {
    pub(super) key: String,
    pub(super) profile_name: String,
    pub(super) profile_dir: PathBuf,
    pub(super) bookmarks_path: Option<String>,
    pub(super) bookmarks_size: u64,
    pub(super) history_path: Option<String>,
    pub(super) history_size: u64,
    pub(super) is_default: bool,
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

fn resolve_base_dir(
    base: AppDataBase,
    local: Option<&Path>,
    roaming: Option<&Path>,
) -> Option<PathBuf> {
    match base {
        AppDataBase::Local => local.map(Path::to_path_buf),
        AppDataBase::Roaming => roaming.map(Path::to_path_buf),
    }
}

fn resolve_root_from_registry_entry(
    entry: &RegistryBrowserEntry,
    local_app: Option<&Path>,
    roaming_app: Option<&Path>,
) -> Option<(String, String, BrowserEngineKind, PathBuf)> {
    let exe_str = entry.exe_path.as_deref().unwrap_or("");
    let exe_path = (!exe_str.is_empty()).then(|| Path::new(exe_str));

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
    let haystack = format!("{} {} {}", entry.key_name, entry.display_name, exe_str).to_ascii_lowercase();
    for def in KNOWN_BROWSERS {
        if def.registry_patterns.iter().any(|p| haystack.contains(p)) {
            if let Some(base_dir) = resolve_base_dir(def.base, local_app, roaming_app) {
                let candidate = base_dir.join(def.rel_dir);
                if candidate.is_dir() {
                    return Some((
                        def.slug.to_string(),
                        entry.display_name.clone(),
                        def.kind,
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
        let pf_idx = components.iter().position(|c| {
            c.eq_ignore_ascii_case("Program Files") || c.eq_ignore_ascii_case("Program Files (x86)")
        });
        if let Some(idx) = pf_idx {
            let tail = &components[idx + 1..];
            let filtered: Vec<&str> = tail
                .iter()
                .map(|s| s.as_str())
                .filter(|s| {
                    !s.eq_ignore_ascii_case("Application")
                        && !s.to_ascii_lowercase().ends_with(".exe")
                })
                .collect();
            if let Some(local) = local_app {
                for segs in [&filtered[..filtered.len().min(2)], &filtered[..filtered.len().min(1)]] {
                    if segs.is_empty() {
                        continue;
                    }
                    let mut p = local.to_path_buf();
                    for s in segs {
                        p.push(s);
                    }
                    p.push("User Data");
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
                for segs in [&filtered[..filtered.len().min(2)], &filtered[..filtered.len().min(1)]] {
                    if segs.is_empty() {
                        continue;
                    }
                    let mut p = roaming.to_path_buf();
                    for s in segs {
                        p.push(s);
                    }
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
    is_ferox_entry(&lower)
        || matches!(
            lower.as_str(),
            "application data"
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
        )
        || lower.starts_with('.')
}

fn looks_like_chromium_browser_dir(parent_dir: &Path, ud_dir: &Path) -> bool {
    if !ud_dir.join("Local State").is_file() {
        return false;
    }
    if parent_dir.join("Application").is_dir() {
        return true;
    }
    ud_dir.join("Default").join("Bookmarks").is_file() || ud_dir.join("Bookmarks").is_file()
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

fn scan_appdata_depth2(
    base_dir: Option<&Path>,
    kind: BrowserEngineKind,
    roots: &mut BTreeMap<String, DiscoveredRoot>,
) {
    let Some(base) = base_dir else { return };
    let Ok(vendors) = std::fs::read_dir(base) else {
        return;
    };
    let check_candidate = |dir: &Path, name: &str, roots: &mut BTreeMap<String, DiscoveredRoot>| {
        let root_dir = match kind {
            BrowserEngineKind::Chromium => {
                let ud = dir.join("User Data");
                if !looks_like_chromium_browser_dir(dir, &ud) {
                    return;
                }
                ud
            }
            BrowserEngineKind::Gecko => {
                if !dir.join("profiles.ini").is_file() {
                    return;
                }
                dir.to_path_buf()
            }
        };
        upsert_root(
            roots,
            sanitize_slug(name),
            name.to_string(),
            kind,
            root_dir,
            None,
            false,
            true,
        );
    };

    for v_entry in vendors.flatten() {
        let v_path = v_entry.path();
        if v_entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) || !v_path.is_dir() {
            continue;
        }
        let v_name = v_entry.file_name().to_string_lossy().to_string();
        if should_skip_appdata_dir(&v_name) {
            continue;
        }
        check_candidate(&v_path, &v_name, roots);
        if let Ok(products) = std::fs::read_dir(&v_path) {
            for p_entry in products.flatten() {
                let p_path = p_entry.path();
                if p_entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) || !p_path.is_dir()
                {
                    continue;
                }
                let p_name = p_entry.file_name().to_string_lossy().to_string();
                if should_skip_appdata_dir(&p_name) {
                    continue;
                }
                check_candidate(&p_path, &p_name, roots);
            }
        }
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

fn build_chromium_profile(
    key: String,
    profile_dir: PathBuf,
    name_map: &HashMap<String, String>,
) -> Option<DiscoveredProfile> {
    let bm = file_info_nonzero(&profile_dir.join("Bookmarks"));
    let hist = file_info_nonzero(&profile_dir.join("History"));
    if bm.is_none() && hist.is_none() {
        return None;
    }
    let (bookmarks_path, bookmarks_size) = bm.map_or((None, 0), |(p, sz)| (Some(p), sz));
    let (history_path, history_size) = hist.map_or((None, 0), |(p, sz)| (Some(p), sz));
    let profile_name = name_map.get(&key).cloned().unwrap_or_else(|| key.clone());
    let is_default = key.eq_ignore_ascii_case("Default");
    Some(DiscoveredProfile {
        key,
        profile_name,
        profile_dir,
        bookmarks_path,
        bookmarks_size,
        history_path,
        history_size,
        is_default,
    })
}

pub(super) fn discover_chromium_profiles(root_dir: &Path) -> Vec<DiscoveredProfile> {
    let mut profiles = Vec::new();
    let name_map = parse_chromium_local_state_profiles(root_dir);

    if let Some(direct) =
        build_chromium_profile("Default".to_string(), root_dir.to_path_buf(), &name_map)
    {
        profiles.push(direct);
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
                | "graphitedawncache"
                | "component_crx_cache"
                | "extensions_crx_cache"
        ) {
            continue;
        }
        if let Some(prof) = build_chromium_profile(dir_key, p, &name_map) {
            profiles.push(prof);
        }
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

fn build_gecko_profile(
    prof_dir: PathBuf,
    ini_name: Option<&str>,
    is_default: bool,
) -> Option<DiscoveredProfile> {
    let (p_str, sz) = file_info_nonzero(&prof_dir.join("places.sqlite"))?;
    let dir_name = prof_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("default")
        .to_string();
    let label = ini_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| dir_name.clone());
    Some(DiscoveredProfile {
        key: dir_name,
        profile_name: label,
        profile_dir: prof_dir,
        bookmarks_path: Some(p_str.clone()),
        bookmarks_size: sz,
        history_path: Some(p_str),
        history_size: sz,
        is_default,
    })
}

pub(super) fn discover_gecko_profiles(root_dir: &Path) -> Vec<DiscoveredProfile> {
    let mut profiles = Vec::new();
    let mut seen_dirs = HashSet::new();

    for ini in parse_gecko_profiles_ini(root_dir) {
        let rel_normalized = ini.path.replace('/', r"\");
        let prof_dir = if ini.is_relative {
            let rel_path = Path::new(&rel_normalized);
            if rel_path.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            }) {
                continue;
            }
            root_dir.join(rel_path)
        } else {
            PathBuf::from(rel_normalized)
        };
        if !seen_dirs.insert(normalize_path_key(&prof_dir)) {
            continue;
        }
        if let Some(prof) = build_gecko_profile(prof_dir, Some(&ini.name), ini.is_default) {
            profiles.push(prof);
        }
    }

    let scan_parent = if root_dir.join("Profiles").is_dir() {
        root_dir.join("Profiles")
    } else {
        root_dir.to_path_buf()
    };
    if let Ok(entries) = std::fs::read_dir(&scan_parent) {
        for entry in entries.flatten() {
            let prof_dir = entry.path();
            if !prof_dir.is_dir() || !seen_dirs.insert(normalize_path_key(&prof_dir)) {
                continue;
            }
            if let Some(prof) = build_gecko_profile(prof_dir, None, false) {
                profiles.push(prof);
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
    for reg_entry in read_registry_browsers() {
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
    for def in KNOWN_BROWSERS {
        if let Some(base_dir) = resolve_base_dir(def.base, local_app.as_deref(), roaming_app.as_deref()) {
            upsert_root(
                &mut roots,
                def.slug.to_string(),
                def.display_name.to_string(),
                def.kind,
                base_dir.join(def.rel_dir),
                None,
                false,
                true,
            );
        }
    }
    if let Some(ref local) = local_app {
        if let Ok(entries) = std::fs::read_dir(local.join("Packages")) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("TheBrowserCompany.Arc_") {
                    upsert_root(
                        &mut roots,
                        "arc".to_string(),
                        "Arc".to_string(),
                        BrowserEngineKind::Chromium,
                        entry.path().join(r"LocalCache\Local\Arc\User Data"),
                        None,
                        false,
                        true,
                    );
                }
            }
        }
    }

    // Tier B2 & B3: Bounded depth-2 scan of %LOCALAPPDATA% (Chromium) and %APPDATA% (Gecko)
    scan_appdata_depth2(local_app.as_deref(), BrowserEngineKind::Chromium, &mut roots);
    scan_appdata_depth2(roaming_app.as_deref(), BrowserEngineKind::Gecko, &mut roots);

    // Tier C: Enumerate profiles and locate exact files for every discovered root
    let mut found: Vec<(bool, DetectedBrowser)> = Vec::new();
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

            found.push((
                root.via_registry,
                DetectedBrowser {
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
                },
            ));
        }
    }

    found.sort_by(|(a_reg, a), (b_reg, b)| {
        b_reg
            .cmp(a_reg)
            .then_with(|| (b.bookmarks_size + b.history_size).cmp(&(a.bookmarks_size + a.history_size)))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    found.into_iter().map(|(_, b)| b).collect()
}
