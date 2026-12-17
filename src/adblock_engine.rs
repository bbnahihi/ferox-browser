use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use chrono::Utc;
use url::Url;

use crate::ipc::{BlockedLogEntry, CustomRuleItem, FilterListInfo};
use crate::storage::FilterListPref;

pub const DEFAULT_FILTERS: &str = include_str!("../assets/default_filters.txt");
const MAX_BLOCKED_LOG: usize = 150;

#[cfg(test)]
#[derive(Debug, Clone)]
pub struct BlockDecision {
    pub blocked: bool,
}

pub struct BuiltinListDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub url: &'static str,
    pub default_enabled: bool,
}

pub const BUILTIN_LISTS: &[BuiltinListDef] = &[
    BuiltinListDef {
        id: "easylist",
        name: "EasyList",
        description: "Bộ lọc quảng cáo quốc tế chuẩn (banner, popup, video ads)",
        url: "https://easylist.to/easylist/easylist.txt",
        default_enabled: true,
    },
    BuiltinListDef {
        id: "easyprivacy",
        name: "EasyPrivacy",
        description: "Chặn trình theo dõi, analytics, telemetry bên thứ ba",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        default_enabled: true,
    },
    BuiltinListDef {
        id: "peterlowe",
        name: "Peter Lowe's Ad & Tracking List",
        description: "Danh sách tên miền quảng cáo & theo dõi nhẹ, độ chính xác cao",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
        default_enabled: true,
    },
    BuiltinListDef {
        id: "ublock_quick_fixes",
        name: "uBlock Origin — Quick Fixes (YouTube & Anti-Adblock)",
        description: "Bộ lọc cập nhật nhanh chuyên trị quảng cáo YouTube & popup chặn trình chặn quảng cáo",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
        default_enabled: true,
    },
    BuiltinListDef {
        id: "easylist_cookie",
        name: "EasyList Cookie (Chặn thông báo Cookie)",
        description: "Tự động ẩn popup xin chấp nhận Cookie / GDPR trên các trang web",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        default_enabled: true,
    },
];

pub struct RebuildInputs {
    pub cache_dir: PathBuf,
    pub filter_lists: Vec<(String, bool)>,
    pub custom_rules: Vec<String>,
}

pub struct CompiledEngine {
    pub engine: Engine,
    pub compiled_rules_count: usize,
    pub list_rule_counts: Vec<(String, usize)>,
}

const COSMETIC_CACHE_CAP: usize = 64;

pub struct AdblockEngine {
    engine: Engine,
    enabled: bool,
    cosmetic_enabled: bool,
    cache_dir: PathBuf,
    whitelist: HashSet<String>,
    custom_rules: Vec<CustomRuleItem>,
    filter_lists: Vec<FilterListInfo>,
    compiled_rules_count: usize,
    total_blocked: u64,
    tab_blocked: HashMap<u64, u64>,
    recent_blocked: VecDeque<BlockedLogEntry>,
    cosmetic_cache: Mutex<HashMap<String, Option<String>>>,
    pub is_updating: bool,
}

impl AdblockEngine {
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

        let filter_lists: Vec<FilterListInfo> = BUILTIN_LISTS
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

        let mut this = Self {
            engine: Engine::new_with_filter_set(FilterSet::new(false)),
            enabled,
            cosmetic_enabled,
            cache_dir,
            whitelist: whitelist.into_iter().map(|h| h.to_ascii_lowercase()).collect(),
            custom_rules,
            filter_lists,
            compiled_rules_count: 0,
            total_blocked,
            tab_blocked: HashMap::new(),
            recent_blocked: VecDeque::with_capacity(MAX_BLOCKED_LOG),
            cosmetic_cache: Mutex::new(HashMap::new()),
            is_updating: false,
        };
        this.rebuild_engine();
        this
    }

    pub fn has_cached_lists(&self) -> bool {
        self.filter_lists
            .iter()
            .filter(|l| l.enabled)
            .any(|l| self.list_cache_path(&l.id).exists())
    }

    pub fn list_cache_path(&self, id: &str) -> PathBuf {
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
        self.compiled_rules_count = compiled.compiled_rules_count;
        for (id, cnt) in compiled.list_rule_counts {
            if let Some(list) = self.filter_lists.iter_mut().find(|l| l.id == id) {
                list.rule_count = cnt;
            }
        }
        self.clear_cosmetic_cache();
    }

    pub fn rebuild_engine(&mut self) {
        let compiled = compile_engine_off_thread(self.prepare_rebuild_inputs());
        self.install_compiled_engine(compiled);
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

    #[allow(dead_code)]
    pub fn set_custom_rules(&mut self, rules: Vec<CustomRuleItem>) {
        self.set_custom_rules_no_rebuild(rules);
        self.rebuild_engine();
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

    #[allow(dead_code)]
    pub fn set_list_enabled(&mut self, id: &str, enabled: bool) -> Option<FilterListPref> {
        let updated = self.set_list_enabled_no_rebuild(id, enabled);
        self.rebuild_engine();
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
        if url.starts_with("https://ferox.app/")
            || url.starts_with("chrome-extension://")
            || url.starts_with("data:")
            || url.starts_with("blob:")
            || url.starts_with("about:")
            || source_url.starts_with("https://ferox.app/")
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

    pub fn record_blocked(
        &mut self,
        tab_id: u64,
        url: &str,
        source_url: &str,
        resource_type: &str,
        filter_str: String,
    ) {
        let source_host = extract_host(source_url);
        self.total_blocked += 1;
        *self.tab_blocked.entry(tab_id).or_insert(0) += 1;

        if self.recent_blocked.len() >= MAX_BLOCKED_LOG {
            self.recent_blocked.pop_back();
        }
        self.recent_blocked.push_front(BlockedLogEntry {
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
        if page_url.starts_with("https://ferox.app/")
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
            let mut selectors: Vec<&str> = resources
                .hide_selectors
                .iter()
                .map(|s| s.as_str())
                .collect();
            selectors.sort_unstable();

            let mut css = String::new();
            for chunk in selectors.chunks(200) {
                css.push_str(&chunk.join(", "));
                css.push_str(" { display: none !important; }\n");
            }
            Some(css)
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
        self.tab_blocked.insert(tab_id, 0);
    }

    pub fn remove_tab_count(&mut self, tab_id: u64) {
        self.tab_blocked.remove(&tab_id);
    }

    pub fn tab_blocked_count(&self, tab_id: u64) -> u64 {
        self.tab_blocked.get(&tab_id).copied().unwrap_or(0)
    }

    pub fn total_blocked_count(&self) -> u64 {
        self.total_blocked
    }

    pub fn clear_log(&mut self) {
        self.recent_blocked.clear();
    }

    pub fn snapshot(&self, tab_id: u64, current_host: &str) -> crate::ipc::AdblockStatePayload {
        let mut whitelist: Vec<String> = self.whitelist.iter().cloned().collect();
        whitelist.sort();
        crate::ipc::AdblockStatePayload {
            enabled: self.enabled,
            current_host: current_host.to_string(),
            site_whitelisted: self.is_host_whitelisted(current_host),
            tab_blocked_count: self.tab_blocked_count(tab_id),
            total_blocked_count: self.total_blocked,
            compiled_rules_count: self.compiled_rules_count,
            is_updating: self.is_updating,
            whitelist,
            custom_rules: self.custom_rules.clone(),
            filter_lists: self.filter_lists.clone(),
            recent_blocked: self.recent_blocked.iter().cloned().collect(),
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

fn compute_snapshot_signature(
    cache_dir: &Path,
    filter_lists: &[(String, bool)],
    custom_rules: &[String],
) -> String {
    let mut sig = String::from("v2");
    sig.push('|');
    sig.push_str(&DEFAULT_FILTERS.len().to_string());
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
    for r in custom_rules {
        sig.push_str(r);
        sig.push('\n');
    }
    sig
}

pub fn compile_engine_off_thread(inputs: RebuildInputs) -> CompiledEngine {
    let sig = compute_snapshot_signature(
        &inputs.cache_dir,
        &inputs.filter_lists,
        &inputs.custom_rules,
    );
    let dat_path = inputs.cache_dir.join("engine.dat");
    let sig_path = inputs.cache_dir.join("engine.sig");

    if let (Ok(sig_text), Ok(dat_bytes)) =
        (std::fs::read_to_string(&sig_path), std::fs::read(&dat_path))
    {
        let mut lines = sig_text.splitn(2, '\n');
        let cached_sig = lines.next().unwrap_or("");
        let cached_count = lines
            .next()
            .and_then(|s| s.trim().parse::<usize>().ok());
        if cached_sig == sig {
            let mut cached_engine = Engine::default();
            if cached_engine.deserialize(&dat_bytes).is_ok() {
                return CompiledEngine {
                    engine: cached_engine,
                    compiled_rules_count: cached_count.unwrap_or(0),
                    list_rule_counts: Vec::new(),
                };
            }
        }
    }

    let mut filter_set = FilterSet::new(false);
    let mut rule_count = count_effective_rules_str(DEFAULT_FILTERS);
    filter_set.add_filter_list(DEFAULT_FILTERS.to_string(), ParseOptions::default());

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
            filter_set.add_filter_list(content, ParseOptions::default());
        }
    }

    if !inputs.custom_rules.is_empty() {
        let joined = inputs.custom_rules.join("\n");
        rule_count += count_effective_rules_str(&joined);
        filter_set.add_filter_list(joined, ParseOptions::default());
    }

    let engine = Engine::new_with_filter_set(filter_set);
    let serialized = engine.serialize();
    if write_atomic(&dat_path, &serialized).is_ok() {
        let sig_payload = format!("{}\n{}", sig, rule_count);
        let _ = write_atomic(&sig_path, sig_payload.as_bytes());
    }

    CompiledEngine {
        engine,
        compiled_rules_count: rule_count,
        list_rule_counts,
    }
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
            .set("User-Agent", "FeroxBrowser/0.1 (Windows NT 10.0; Win64; x64)")
            .call()
        {
            Ok(r) => r,
            Err(_) => continue,
        };
        let text = match resp.into_string() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if text.trim().is_empty() {
            continue;
        }
        let count = count_effective_rules_str(&text);
        if write_atomic(&dest, text.as_bytes()).is_ok() {
            results.push((id, count, Utc::now().timestamp()));
        }
    }
    results
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

pub fn count_effective_rules_str(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('!') && !t.starts_with('[')
        })
        .count()
}

#[allow(dead_code)]
pub fn count_effective_rules(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('!') && !t.starts_with('[')
        })
        .count()
}

pub fn extract_host(raw_url: &str) -> String {
    let rest = if let Some(s) = raw_url.strip_prefix("https://") {
        s
    } else if let Some(s) = raw_url.strip_prefix("http://") {
        s
    } else {
        return Url::parse(raw_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_default();
    };
    let authority = rest.split(&['/', '?', '#'][..]).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    if host_port.starts_with('[') {
        return Url::parse(raw_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_default();
    }
    host_port
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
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
}
