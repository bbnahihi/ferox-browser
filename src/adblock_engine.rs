use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use chrono::Utc;

use crate::ipc::{BlockedLogEntry, BrowserSettings, CustomRuleItem, FilterListInfo};
use crate::storage::{FilterListPref, Storage};
use crate::util::{
    extract_host, is_internal_scheme_url, is_virtual_host_url, write_atomic, USER_AGENT_BROWSER,
};

const DEFAULT_FILTERS: &str = include_str!("../assets/default_filters.txt");
const DEFAULT_THREAT_FILTERS: &str = "\
||testsafebrowsing.appspot.com^\n\
||malware.testing.google.test^\n\
||coinhive.com^\n\
||coin-hive.com^\n\
||cryptoloot.pro^\n\
||authedmine.com^\n\
||minero.cc^\n";
const MAX_BLOCKED_LOG: usize = 150;

#[cfg(test)]
#[derive(Debug, Clone)]
pub struct BlockDecision {
    pub blocked: bool,
}

struct BuiltinListDef {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    url: &'static str,
    default_enabled: bool,
    is_threat: bool,
}

const BUILTIN_LISTS: &[BuiltinListDef] = &[
    BuiltinListDef {
        id: "easylist",
        name: "EasyList",
        description: "Primary international ad-blocking filter list (banners, popups, video ads)",
        url: "https://easylist.to/easylist/easylist.txt",
        default_enabled: true,
        is_threat: false,
    },
    BuiltinListDef {
        id: "easyprivacy",
        name: "EasyPrivacy",
        description: "Blocks third-party trackers, analytics, and telemetry beacons",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        default_enabled: true,
        is_threat: false,
    },
    BuiltinListDef {
        id: "peterlowe",
        name: "Peter Lowe's Ad & Tracking List",
        description: "Lightweight, high-accuracy ad and tracking server blocklist",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
        default_enabled: true,
        is_threat: false,
    },
    BuiltinListDef {
        id: "ublock_quick_fixes",
        name: "uBlock Origin — Quick Fixes (YouTube & Anti-Adblock)",
        description: "Rapidly updated fixes for YouTube ads and anti-adblock overlays",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
        default_enabled: true,
        is_threat: false,
    },
    BuiltinListDef {
        id: "easylist_cookie",
        name: "EasyList Cookie (Cookie Banner Blocker)",
        description: "Automatically hides Cookie / GDPR consent banners across websites",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        default_enabled: true,
        is_threat: false,
    },
    BuiltinListDef {
        id: "urlhaus_malware",
        name: "URLHaus Malware Filter",
        description: "Blocks domains distributing malware (abuse.ch URLHaus)",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-online.txt",
        default_enabled: true,
        is_threat: true,
    },
    BuiltinListDef {
        id: "phishing_army",
        name: "Phishing Army Blocklist",
        description: "Blocks known credential-stealing and phishing websites",
        url: "https://phishing.army/download/phishing_army_blocklist.txt",
        default_enabled: true,
        is_threat: true,
    },
    BuiltinListDef {
        id: "ublock_badware",
        name: "uBlock Origin — Badware Risks",
        description: "Protects against badware, scams, and cryptojacking sites",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        default_enabled: true,
        is_threat: true,
    },
];

pub struct RebuildInputs {
    pub cache_dir: PathBuf,
    pub filter_lists: Vec<(String, bool)>,
    pub custom_rules: Vec<String>,
}

pub struct CompiledEngine {
    pub engine: Engine,
    pub threat_engine: Engine,
    pub compiled_rules_count: usize,
    pub list_rule_counts: Vec<(String, usize)>,
}

const COSMETIC_CACHE_CAP: usize = 64;

struct BlockedStats {
    total_blocked: u64,
    tab_blocked: HashMap<u64, u64>,
    recent_blocked: VecDeque<BlockedLogEntry>,
}

pub struct AdblockEngine {
    engine: Engine,
    threat_engine: Engine,
    enabled: bool,
    cosmetic_enabled: bool,
    cache_dir: PathBuf,
    whitelist: HashSet<String>,
    custom_rules: Vec<CustomRuleItem>,
    filter_lists: Vec<FilterListInfo>,
    compiled_rules_count: usize,
    stats: Mutex<BlockedStats>,
    cosmetic_cache: Mutex<HashMap<String, Option<String>>>,
    pub is_updating: bool,
}

pub struct AdblockInitConfig {
    enabled: bool,
    cosmetic_enabled: bool,
    whitelist: Vec<String>,
    custom_rules: Vec<CustomRuleItem>,
    prefs: Vec<FilterListPref>,
    total_blocked: u64,
}

impl AdblockEngine {
    pub fn collect_init_config(storage: &Storage, settings: &BrowserSettings) -> AdblockInitConfig {
        AdblockInitConfig {
            enabled: settings.adblock_enabled,
            cosmetic_enabled: settings.cosmetic_filtering,
            whitelist: storage.list_whitelist(),
            custom_rules: storage.list_custom_rules(),
            prefs: storage.list_filter_list_prefs(),
            total_blocked: storage.get_total_blocked(),
        }
    }

    pub fn from_init_config(cache_dir: PathBuf, cfg: AdblockInitConfig) -> Self {
        Self::new(
            cache_dir,
            cfg.enabled,
            cfg.cosmetic_enabled,
            cfg.whitelist,
            cfg.custom_rules,
            cfg.prefs,
            cfg.total_blocked,
        )
    }

    pub fn new(
        cache_dir: PathBuf,
        enabled: bool,
        cosmetic_enabled: bool,
        whitelist: Vec<String>,
        custom_rules: Vec<CustomRuleItem>,
        prefs: Vec<FilterListPref>,
        total_blocked: u64,
    ) -> Self {
        let _ = std::fs::create_dir_all(&cache_dir);
        let pref_map: HashMap<String, FilterListPref> =
            prefs.into_iter().map(|p| (p.id.clone(), p)).collect();

        let mut filter_lists: Vec<FilterListInfo> = BUILTIN_LISTS
            .iter()
            .map(|def| {
                let pref = pref_map.get(def.id);
                FilterListInfo {
                    id: def.id.to_string(),
                    name: def.name.to_string(),
                    description: def.description.to_string(),
                    url: def.url.to_string(),
                    enabled: pref.map(|p| p.enabled).unwrap_or(def.default_enabled),
                    rule_count: pref.map(|p| p.rule_count).unwrap_or(0),
                    updated_at: pref.map(|p| p.updated_at).unwrap_or(0),
                }
            })
            .collect();

        let inputs = RebuildInputs {
            cache_dir: cache_dir.clone(),
            filter_lists: filter_lists
                .iter()
                .map(|l| (l.id.clone(), l.enabled))
                .collect(),
            custom_rules: custom_rules.iter().map(|r| r.rule.clone()).collect(),
        };
        let compiled = compile_engine_off_thread(inputs);
        for (id, cnt) in compiled.list_rule_counts {
            if let Some(list) = filter_lists.iter_mut().find(|l| l.id == id) {
                list.rule_count = cnt;
            }
        }

        Self {
            engine: compiled.engine,
            threat_engine: compiled.threat_engine,
            enabled,
            cosmetic_enabled,
            cache_dir,
            whitelist: whitelist.into_iter().map(|h| h.to_ascii_lowercase()).collect(),
            custom_rules,
            filter_lists,
            compiled_rules_count: compiled.compiled_rules_count,
            stats: Mutex::new(BlockedStats {
                total_blocked,
                tab_blocked: HashMap::new(),
                recent_blocked: VecDeque::with_capacity(MAX_BLOCKED_LOG),
            }),
            cosmetic_cache: Mutex::new(HashMap::new()),
            is_updating: false,
        }
    }

    pub fn has_cached_lists(&self) -> bool {
        self.filter_lists
            .iter()
            .filter(|l| l.enabled)
            .any(|l| self.list_cache_path(&l.id).exists())
    }

    pub fn has_stale_lists(&self, max_age_secs: i64) -> bool {
        let now = Utc::now().timestamp();
        self.filter_lists.iter().filter(|l| l.enabled).any(|l| {
            !self.list_cache_path(&l.id).exists()
                || l.updated_at <= 0
                || now.saturating_sub(l.updated_at) > max_age_secs
        })
    }

    fn list_cache_path(&self, id: &str) -> PathBuf {
        self.cache_dir.join(format!("{}.txt", id))
    }

    pub fn prepare_rebuild_inputs(&self) -> RebuildInputs {
        RebuildInputs {
            cache_dir: self.cache_dir.clone(),
            filter_lists: self
                .filter_lists
                .iter()
                .map(|l| (l.id.clone(), l.enabled))
                .collect(),
            custom_rules: self.custom_rules.iter().map(|r| r.rule.clone()).collect(),
        }
    }

    pub fn install_compiled_engine(&mut self, compiled: CompiledEngine) {
        self.engine = compiled.engine;
        self.threat_engine = compiled.threat_engine;
        self.compiled_rules_count = compiled.compiled_rules_count;
        for (id, cnt) in compiled.list_rule_counts {
            if let Some(list) = self.filter_lists.iter_mut().find(|l| l.id == id) {
                list.rule_count = cnt;
            }
        }
        self.clear_cosmetic_cache();
    }

    fn clear_cosmetic_cache(&self) {
        if let Ok(mut cache) = self.cosmetic_cache.lock() {
            cache.clear();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_cosmetic_enabled(&mut self, enabled: bool) {
        self.cosmetic_enabled = enabled;
        self.clear_cosmetic_cache();
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_whitelisted(&mut self, host: &str, whitelisted: bool) {
        let clean = host.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return;
        }
        if whitelisted {
            self.whitelist.insert(clean);
        } else {
            self.whitelist.remove(&clean);
        }
        self.clear_cosmetic_cache();
    }

    pub fn replace_whitelist(&mut self, hosts: &[String]) {
        self.whitelist = hosts
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        self.clear_cosmetic_cache();
    }

    pub fn list_whitelist(&self) -> Vec<String> {
        let mut out: Vec<String> = self.whitelist.iter().cloned().collect();
        out.sort();
        out
    }

    pub fn is_host_whitelisted(&self, host: &str) -> bool {
        if self.whitelist.is_empty() {
            return false;
        }
        let clean = host.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return false;
        }
        if self.whitelist.contains(&clean) {
            return true;
        }
        // Also match parent domain (e.g., www.example.com matches example.com)
        let mut remainder = clean.as_str();
        while let Some(pos) = remainder.find('.') {
            remainder = &remainder[pos + 1..];
            if self.whitelist.contains(remainder) {
                return true;
            }
        }
        false
    }

    pub fn set_custom_rules_no_rebuild(&mut self, rules: Vec<CustomRuleItem>) {
        self.custom_rules = rules;
    }

    pub fn set_list_enabled_no_rebuild(&mut self, id: &str, enabled: bool) -> Option<FilterListPref> {
        let mut updated = None;
        for list in &mut self.filter_lists {
            if list.id == id {
                list.enabled = enabled;
                updated = Some(FilterListPref {
                    id: list.id.clone(),
                    enabled: list.enabled,
                    rule_count: list.rule_count,
                    updated_at: list.updated_at,
                });
                break;
            }
        }
        updated
    }

    pub fn apply_downloaded_list(&mut self, id: &str, rule_count: usize, updated_at: i64) -> Option<FilterListPref> {
        let mut out = None;
        for list in &mut self.filter_lists {
            if list.id == id {
                list.rule_count = rule_count;
                list.updated_at = updated_at;
                out = Some(FilterListPref {
                    id: list.id.clone(),
                    enabled: list.enabled,
                    rule_count: list.rule_count,
                    updated_at: list.updated_at,
                });
                break;
            }
        }
        out
    }

    pub fn check_request_readonly(
        &self,
        url: &str,
        source_url: &str,
        resource_type: &str,
    ) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if is_virtual_host_url(url)
            || url.starts_with("chrome-extension://")
            || url.starts_with("data:")
            || url.starts_with("blob:")
            || url.starts_with("about:")
            || is_virtual_host_url(source_url)
        {
            return None;
        }

        // Never block top-level document navigation so user-entered URLs always load
        if resource_type == "document" {
            return None;
        }

        if !self.whitelist.is_empty() {
            let source_host = extract_host(source_url);
            if self.is_host_whitelisted(&source_host) {
                return None;
            }
        }

        let effective_source = if source_url.is_empty() { url } else { source_url };
        let req = Request::new(url, effective_source, resource_type, "get").ok()?;
        let result = self.engine.check_network_request(&req);
        if result.should_block() {
            Some(
                result
                    .filter
                    .as_ref()
                    .map(|f| format!("{:?}", f))
                    .unwrap_or_else(|| "network-rule".to_string()),
            )
        } else {
            None
        }
    }

    pub fn check_navigation_threat(&self, url: &str) -> Option<String> {
        if is_internal_scheme_url(url)
            || url.starts_with("data:")
            || url.starts_with("blob:")
        {
            return None;
        }
        let host = extract_host(url);
        if crate::security::is_local_or_private_host(&host)
            || crate::security::is_captive_portal_or_connectivity_host(&host)
        {
            return None;
        }
        let req = Request::new(url, url, "document", "get").ok()?;
        let res = self.threat_engine.check_network_request(&req);
        if res.should_block() {
            Some(
                res.filter
                    .as_ref()
                    .map(|f| format!("{:?}", f))
                    .unwrap_or_else(|| "threat-blocklist".to_string()),
            )
        } else {
            None
        }
    }

    pub fn check_popup_target(&self, target_url: &str, source_url: &str) -> Option<(bool, String)> {
        if target_url.is_empty()
            || is_internal_scheme_url(target_url)
            || target_url.starts_with("data:")
            || target_url.starts_with("blob:")
            || is_virtual_host_url(source_url)
        {
            return None;
        }
        if let Some(reason) = self.check_navigation_threat(target_url) {
            return Some((true, reason));
        }
        if !self.enabled {
            return None;
        }
        if !self.whitelist.is_empty() {
            let source_host = extract_host(source_url);
            if self.is_host_whitelisted(&source_host) {
                return None;
            }
        }
        let src_key = crate::security::registrable_site_key(source_url);
        let dst_key = crate::security::registrable_site_key(target_url);
        let is_cross_site = source_url.is_empty() || src_key.is_none() || src_key != dst_key;
        if !is_cross_site {
            return None;
        }
        let effective_source = if source_url.is_empty() {
            target_url
        } else {
            source_url
        };
        for rtype in ["document", "other"] {
            if let Ok(req) = Request::new(target_url, effective_source, rtype, "get") {
                let res = self.engine.check_network_request(&req);
                if res.should_block() {
                    let filter_str = res
                        .filter
                        .as_ref()
                        .map(|f| format!("{:?}", f))
                        .unwrap_or_else(|| "popup-rule".to_string());
                    return Some((false, filter_str));
                }
            }
        }
        None
    }

    pub fn record_blocked_count_only(&self, tab_id: u64) {
        let mut stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        stats.total_blocked += 1;
        *stats.tab_blocked.entry(tab_id).or_insert(0) += 1;
    }

    pub fn record_blocked(
        &self,
        tab_id: u64,
        url: &str,
        source_url: &str,
        resource_type: &str,
        filter_str: String,
    ) {
        let source_host = extract_host(source_url);
        let mut stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        stats.total_blocked += 1;
        *stats.tab_blocked.entry(tab_id).or_insert(0) += 1;

        if stats.recent_blocked.len() >= MAX_BLOCKED_LOG {
            stats.recent_blocked.pop_back();
        }
        stats.recent_blocked.push_front(BlockedLogEntry {
            timestamp: Utc::now().timestamp(),
            tab_id,
            url: url.to_string(),
            source_host,
            resource_type: resource_type.to_string(),
            filter: filter_str,
        });
    }

    #[cfg(test)]
    pub fn should_block(
        &mut self,
        tab_id: u64,
        url: &str,
        source_url: &str,
        resource_type: &str,
    ) -> BlockDecision {
        if let Some(filter_str) = self.check_request_readonly(url, source_url, resource_type) {
            self.record_blocked(tab_id, url, source_url, resource_type, filter_str);
            BlockDecision { blocked: true }
        } else {
            BlockDecision { blocked: false }
        }
    }

    pub fn cosmetic_css(&self, page_url: &str) -> Option<String> {
        if !self.enabled || !self.cosmetic_enabled {
            return None;
        }
        if is_virtual_host_url(page_url)
            || page_url.starts_with("chrome-extension://")
            || page_url.starts_with("about:")
        {
            return None;
        }
        let host = extract_host(page_url);
        if self.is_host_whitelisted(&host) {
            return None;
        }

        if let Ok(cache) = self.cosmetic_cache.lock() {
            if let Some(cached) = cache.get(page_url) {
                return cached.clone();
            }
        }

        let resources = self.engine.url_cosmetic_resources(page_url);
        let computed = if resources.hide_selectors.is_empty() {
            None
        } else {
            let mut std_selectors: Vec<&str> = Vec::new();
            let mut pseudo_el_selectors: Vec<&str> = Vec::new();
            for raw in &resources.hide_selectors {
                let s = raw.trim();
                if s.is_empty() || !is_safe_standard_css_selector(s) {
                    continue;
                }
                if s.contains("::") {
                    pseudo_el_selectors.push(s);
                } else {
                    std_selectors.push(s);
                }
            }
            std_selectors.sort_unstable();
            pseudo_el_selectors.sort_unstable();

            let mut css = String::new();
            // Forgiving `:is(...)` ensures one unsupported selector never drops siblings.
            for chunk in std_selectors.chunks(100) {
                css.push_str(":is(");
                css.push_str(&chunk.join(", "));
                css.push_str(") { display: none !important; }\n");
            }
            for sel in pseudo_el_selectors {
                css.push_str(sel);
                css.push_str(" { display: none !important; }\n");
            }
            if css.is_empty() { None } else { Some(css) }
        };

        if let Ok(mut cache) = self.cosmetic_cache.lock() {
            if cache.len() >= COSMETIC_CACHE_CAP {
                cache.clear();
            }
            cache.insert(page_url.to_string(), computed.clone());
        }
        computed
    }

    pub fn reset_tab_count(&mut self, tab_id: u64) {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tab_blocked
            .insert(tab_id, 0);
    }

    pub fn remove_tab_count(&mut self, tab_id: u64) {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tab_blocked
            .remove(&tab_id);
    }

    pub fn tab_blocked_count(&self, tab_id: u64) -> u64 {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tab_blocked
            .get(&tab_id)
            .copied()
            .unwrap_or(0)
    }

    pub fn total_blocked_count(&self) -> u64 {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total_blocked
    }

    pub fn clear_log(&mut self) {
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recent_blocked
            .clear();
    }

    pub fn snapshot(&self, tab_id: u64, current_host: &str) -> crate::ipc::AdblockStatePayload {
        let mut whitelist: Vec<String> = self.whitelist.iter().cloned().collect();
        whitelist.sort();
        let stats = self.stats.lock().unwrap_or_else(|e| e.into_inner());
        crate::ipc::AdblockStatePayload {
            enabled: self.enabled,
            current_host: current_host.to_string(),
            site_whitelisted: self.is_host_whitelisted(current_host),
            tab_blocked_count: stats.tab_blocked.get(&tab_id).copied().unwrap_or(0),
            total_blocked_count: stats.total_blocked,
            compiled_rules_count: self.compiled_rules_count,
            is_updating: self.is_updating,
            whitelist,
            custom_rules: self.custom_rules.clone(),
            filter_lists: self.filter_lists.clone(),
            recent_blocked: stats.recent_blocked.iter().cloned().collect(),
        }
    }

    pub fn enabled_list_targets(&self) -> Vec<(String, String, PathBuf)> {
        self.filter_lists
            .iter()
            .filter(|l| l.enabled)
            .map(|l| (l.id.clone(), l.url.clone(), self.list_cache_path(&l.id)))
            .collect()
    }
}

fn fnv1a_hex(chunks: &[&[u8]]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in chunks {
        for b in *chunk {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:016x}", h)
}

fn is_safe_standard_css_selector(sel: &str) -> bool {
    if sel.contains('\n') || sel.contains('\r') || sel.contains('{') || sel.contains('}') {
        return false;
    }
    let lower = sel.to_ascii_lowercase();
    for bad in [
        ":has-text(",
        ":-abp-",
        ":xpath(",
        ":upward(",
        ":matches-css",
        ":matches-path(",
        ":min-text-length(",
        ":watch-attr(",
        ":remove(",
        ":style(",
        ":others(",
        "+js(",
    ] {
        if lower.contains(bad) {
            return false;
        }
    }
    true
}

fn compute_snapshot_signature(
    cache_dir: &Path,
    filter_lists: &[(String, bool)],
    custom_rules: &[String],
) -> String {
    let mut sig = String::from("v5|");
    sig.push_str(&fnv1a_hex(&[
        DEFAULT_FILTERS.as_bytes(),
        DEFAULT_THREAT_FILTERS.as_bytes(),
    ]));
    for (id, enabled) in filter_lists {
        if !*enabled {
            continue;
        }
        let path = cache_dir.join(format!("{}.txt", id));
        if let Ok(meta) = std::fs::metadata(&path) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            sig.push('|');
            sig.push_str(id);
            sig.push(':');
            sig.push_str(&meta.len().to_string());
            sig.push(':');
            sig.push_str(&mtime.to_string());
        }
    }
    sig.push('|');
    let custom_chunks: Vec<&[u8]> = custom_rules.iter().map(|r| r.as_bytes()).collect();
    sig.push_str(&fnv1a_hex(&custom_chunks));
    sig
}

pub fn compile_engine_off_thread(inputs: RebuildInputs) -> CompiledEngine {
    let sig = compute_snapshot_signature(
        &inputs.cache_dir,
        &inputs.filter_lists,
        &inputs.custom_rules,
    );
    let dat_path = inputs.cache_dir.join("engine.dat");
    let threat_dat_path = inputs.cache_dir.join("threat_engine.dat");
    let sig_path = inputs.cache_dir.join("engine.sig");

    if let (Ok(sig_text), Ok(dat_bytes), Ok(threat_bytes)) = (
        std::fs::read_to_string(&sig_path),
        std::fs::read(&dat_path),
        std::fs::read(&threat_dat_path),
    ) {
        let mut lines = sig_text.splitn(2, '\n');
        let cached_sig = lines.next().unwrap_or("");
        let cached_count = lines
            .next()
            .and_then(|s| s.trim().parse::<usize>().ok());
        if cached_sig == sig {
            let mut cached_engine = Engine::default();
            let mut cached_threat = Engine::default();
            if cached_engine.deserialize(&dat_bytes).is_ok()
                && cached_threat.deserialize(&threat_bytes).is_ok()
            {
                return CompiledEngine {
                    engine: cached_engine,
                    threat_engine: cached_threat,
                    compiled_rules_count: cached_count.unwrap_or(0),
                    list_rule_counts: Vec::new(),
                };
            }
        }
    }

    let mut filter_set = FilterSet::new(false);
    let mut threat_set = FilterSet::new(false);
    let mut rule_count = count_effective_rules_str(DEFAULT_FILTERS);
    filter_set.add_filter_list(DEFAULT_FILTERS.to_string(), ParseOptions::default());
    threat_set.add_filter_list(DEFAULT_THREAT_FILTERS.to_string(), ParseOptions::default());

    let mut list_rule_counts = Vec::new();
    for (id, enabled) in &inputs.filter_lists {
        if !*enabled {
            continue;
        }
        let path = inputs.cache_dir.join(format!("{}.txt", id));
        if let Ok(content) = std::fs::read_to_string(&path) {
            let effective = count_effective_rules_str(&content);
            rule_count += effective;
            list_rule_counts.push((id.clone(), effective));
            if BUILTIN_LISTS.iter().any(|d| d.id == id && d.is_threat) {
                threat_set.add_filter_list(content.clone(), ParseOptions::default());
            }
            filter_set.add_filter_list(content, ParseOptions::default());
        }
    }

    if !inputs.custom_rules.is_empty() {
        let joined = inputs.custom_rules.join("\n");
        rule_count += count_effective_rules_str(&joined);
        filter_set.add_filter_list(joined, ParseOptions::default());
    }

    let engine = Engine::new_with_filter_set(filter_set);
    let threat_engine = Engine::new_with_filter_set(threat_set);
    let serialized = engine.serialize();
    let threat_serialized = threat_engine.serialize();
    if write_atomic(&dat_path, &serialized).is_ok()
        && write_atomic(&threat_dat_path, &threat_serialized).is_ok()
    {
        let sig_payload = format!("{}\n{}", sig, rule_count);
        let _ = write_atomic(&sig_path, sig_payload.as_bytes());
    }

    CompiledEngine {
        engine,
        threat_engine,
        compiled_rules_count: rule_count,
        list_rule_counts,
    }
}

const MAX_FILTER_LIST_BYTES: u64 = 32 * 1024 * 1024;

fn looks_like_html_error_page(text: &str) -> bool {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let prefix: String = trimmed.chars().take(64).collect();
    let lower = prefix.to_ascii_lowercase();
    lower.starts_with("<!doctype html")
        || lower.starts_with("<html")
        || lower.starts_with("<head")
        || lower.starts_with("<?xml")
}

pub fn download_filter_lists(targets: Vec<(String, String, PathBuf)>) -> Vec<(String, usize, i64)> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();

    let mut results = Vec::new();
    for (id, url, dest) in targets {
        let resp = match agent
            .get(&url)
            .set("User-Agent", USER_AGENT_BROWSER)
            .call()
        {
            Ok(r) if (200..300).contains(&r.status()) => r,
            _ => continue,
        };
        let mut buf = Vec::new();
        if resp
            .into_reader()
            .take(MAX_FILTER_LIST_BYTES + 1)
            .read_to_end(&mut buf)
            .is_err()
        {
            continue;
        }
        if buf.is_empty() || (buf.len() as u64) > MAX_FILTER_LIST_BYTES {
            continue;
        }
        let text = String::from_utf8_lossy(&buf);
        if text.trim().is_empty() || looks_like_html_error_page(&text) {
            continue;
        }
        let count = count_effective_rules_str(&text);
        if count == 0 {
            continue;
        }
        if write_atomic(&dest, text.as_bytes()).is_ok() {
            results.push((id, count, Utc::now().timestamp()));
        }
    }
    results
}

fn count_effective_rules_str(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('!') && !t.starts_with('[')
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ferox_test_adblock_{}_{}", name, std::process::id()))
    }

    #[test]
    fn test_blocks_ads_and_allows_legit_sites() {
        let dir = temp_cache_dir("block");
        let mut engine = AdblockEngine::new(
            dir.clone(),
            true,
            true,
            vec![],
            vec![],
            vec![],
            0,
        );

        let ad = engine.should_block(
            1,
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://news.example.com/article",
            "script",
        );
        assert!(ad.blocked, "Expected adsbygoogle script to be blocked");

        let tracker = engine.should_block(
            1,
            "https://www.google-analytics.com/analytics.js",
            "https://news.example.com/article",
            "script",
        );
        assert!(tracker.blocked, "Expected google-analytics script to be blocked");

        let legit = engine.should_block(
            1,
            "https://news.example.com/static/app.js",
            "https://news.example.com/article",
            "script",
        );
        assert!(!legit.blocked, "Legitimate first-party script should load");
        assert_eq!(engine.tab_blocked_count(1), 2);
        assert_eq!(engine.total_blocked_count(), 2);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_whitelist_and_custom_rules_and_cosmetic_css() {
        let dir = temp_cache_dir("whitelist");
        let mut engine = AdblockEngine::new(
            dir.clone(),
            true,
            true,
            vec!["trusted.org".into()],
            vec![CustomRuleItem {
                id: 1,
                rule: "||custom-tracker.test^".into(),
            }],
            vec![],
            0,
        );

        // Whitelisted parent domain allows subdomain
        let on_whitelisted = engine.should_block(
            2,
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://sub.trusted.org/page",
            "script",
        );
        assert!(!on_whitelisted.blocked);

        // Custom rule blocks custom-tracker.test on non-whitelisted site
        let custom = engine.should_block(
            2,
            "https://custom-tracker.test/pixel.js",
            "https://other.org/",
            "script",
        );
        assert!(custom.blocked);

        // Cosmetic CSS returned for normal site, omitted for whitelisted site
        let css = engine.cosmetic_css("https://other.org/");
        assert!(css.is_some());
        assert!(css.unwrap().contains("display: none !important"));
        assert!(engine.cosmetic_css("https://trusted.org/").is_none());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_snapshot_cache_and_fast_extract_host() {
        assert_eq!(extract_host("https://Sub.Example.com:8443/path?a=1"), "sub.example.com");
        assert_eq!(extract_host("http://news.example.org/"), "news.example.org");
        assert_eq!(extract_host("https://[::1]:8080/test"), "[::1]");
        assert_eq!(extract_host("ferox://newtab"), "newtab");

        let dir = temp_cache_dir("snapshot");
        let _ = std::fs::remove_dir_all(&dir);
        let first = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);
        let count1 = first.compiled_rules_count;
        assert!(dir.join("engine.dat").exists());
        assert!(dir.join("engine.sig").exists());

        let mut second = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);
        assert_eq!(second.compiled_rules_count, count1);
        let ad = second.should_block(
            1,
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.com/",
            "script",
        );
        assert!(ad.blocked);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_empty_whitelist_and_cosmetic_cache_invalidation() {
        let dir = temp_cache_dir("cosmetic_cache");
        let _ = std::fs::remove_dir_all(&dir);
        let mut engine = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);

        assert!(!engine.is_host_whitelisted("example.com"));
        assert_eq!(
            count_effective_rules_str("! comment\n[Adblock Plus 2.0]\n||ads.test^\n\n||trk.test^"),
            2
        );

        let first_css = engine.cosmetic_css("https://other.org/article");
        assert!(first_css.is_some());
        // Cached hit returns identical CSS
        assert_eq!(engine.cosmetic_css("https://other.org/article"), first_css);

        // Whitelisting invalidates cosmetic cache immediately
        engine.set_whitelisted("other.org", true);
        assert!(engine.cosmetic_css("https://other.org/article").is_none());

        // Removing whitelist restores cosmetic CSS
        engine.set_whitelisted("other.org", false);
        assert_eq!(engine.cosmetic_css("https://other.org/article"), first_css);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_youtube_ad_endpoints_blocked_while_playback_allowed() {
        let dir = temp_cache_dir("yt_rules");
        let _ = std::fs::remove_dir_all(&dir);
        let mut engine = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);

        for ad_url in [
            "https://www.youtube.com/pagead/viewthroughconversion/123/",
            "https://www.youtube.com/api/stats/ads?event=start",
            "https://www.youtube.com/ptracking?html5=1",
            "https://www.youtube.com/get_midroll_info?v=abc",
            "https://googleads.g.doubleclick.net/pagead/id",
        ] {
            let dec = engine.should_block(1, ad_url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "xhr");
            assert!(dec.blocked, "Expected blocked: {}", ad_url);
        }

        for safe_url in [
            "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
            "https://rr1---sn-abc.googlevideo.com/videoplayback?itag=137",
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
        ] {
            let dec = engine.should_block(1, safe_url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "xhr");
            assert!(!dec.blocked, "Expected allowed: {}", safe_url);
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_easylist_cookie_builtin_and_cmp_default_filters() {
        assert!(
            BUILTIN_LISTS.iter().any(|item| item.id == "easylist_cookie"),
            "BUILTIN_LISTS should include easylist_cookie"
        );
        assert!(
            DEFAULT_FILTERS.contains("#onetrust-consent-sdk"),
            "DEFAULT_FILTERS should contain #onetrust-consent-sdk"
        );
    }

    #[test]
    fn test_threat_engine_flags_malware_and_allows_clean_site() {
        let dir = temp_cache_dir("threat");
        let _ = std::fs::remove_dir_all(&dir);
        let engine = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);
        assert!(
            engine
                .check_navigation_threat("https://testsafebrowsing.appspot.com/s/malware.html")
                .is_some(),
            "Expected built-in threat filter to flag malware test URL"
        );
        assert!(
            engine
                .check_navigation_threat("https://example.com/")
                .is_none(),
            "Expected clean domain to pass threat check"
        );

        let mut engine_wl = engine;
        engine_wl.set_whitelisted("testsafebrowsing.appspot.com", true);
        assert!(
            engine_wl
                .check_navigation_threat("https://testsafebrowsing.appspot.com/s/malware.html")
                .is_some(),
            "Adblock whitelist must not bypass navigation threat protection"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_check_popup_target_blocks_popunder_and_threat_allows_normal() {
        let dir = temp_cache_dir("popup_target");
        let _ = std::fs::remove_dir_all(&dir);
        let mut engine = AdblockEngine::new(dir.clone(), true, true, vec![], vec![], vec![], 0);
        assert_eq!(
            engine
                .check_popup_target("https://popads.net/pop?id=123", "https://example.com/watch")
                .map(|(threat, _)| threat),
            Some(false)
        );
        assert_eq!(
            engine
                .check_popup_target("https://clickadu.com/afu.php", "https://example.com/watch")
                .map(|(threat, _)| threat),
            Some(false)
        );
        assert_eq!(
            engine
                .check_popup_target(
                    "https://testsafebrowsing.appspot.com/s/malware.html",
                    "https://example.com/watch"
                )
                .map(|(threat, _)| threat),
            Some(true)
        );
        assert!(engine
            .check_popup_target("https://github.com/rust-lang", "https://example.com/watch")
            .is_none());

        engine.set_whitelisted("example.com", true);
        assert!(engine
            .check_popup_target("https://popads.net/pop?id=123", "https://example.com/watch")
            .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_snapshot_signature_single_line_with_custom_rules() {
        let dir = temp_cache_dir("sig_custom");
        let _ = std::fs::remove_dir_all(&dir);
        let rules = vec![
            CustomRuleItem {
                id: 1,
                rule: "||ads1.example^".into(),
            },
            CustomRuleItem {
                id: 2,
                rule: "||ads2.example^".into(),
            },
        ];
        let first = AdblockEngine::new(dir.clone(), true, true, vec![], rules.clone(), vec![], 0);
        let sig_text = std::fs::read_to_string(dir.join("engine.sig")).unwrap();
        assert_eq!(sig_text.lines().count(), 2, "engine.sig must always have exactly 2 lines");
        let second = AdblockEngine::new(dir.clone(), true, true, vec![], rules, vec![], 0);
        assert_eq!(second.compiled_rules_count, first.compiled_rules_count);
        assert!(!is_safe_standard_css_selector("div:has-text(Sponsored)"));
        assert!(is_safe_standard_css_selector("div.ad-banner"));
        assert!(looks_like_html_error_page("  <!DOCTYPE html><html><body>502</body></html>"));
        assert!(!looks_like_html_error_page("[Adblock Plus 2.0]\n||ads.example^"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
