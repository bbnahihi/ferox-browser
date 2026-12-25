use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use pbkdf2::pbkdf2_hmac;
use psl::Psl;
use sha2::Sha256;
use url::Url;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
#[cfg(test)]
use windows::Win32::Security::Cryptography::CryptProtectData;
use windows::Win32::Security::Cryptography::{
    CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use zeroize::Zeroize;

use crate::ipc::BrowserSettings;
use crate::util::{extract_host, is_internal_scheme_url, sha256_hex, write_atomic};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpoofCheck {
    pub unicode_host: String,
    pub punycode_host: String,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRisk {
    pub level: &'static str, // "safe" | "warn" | "danger"
    pub reason_vi: String,
    pub reason_en: String,
}

pub fn sanitize_doh_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\'' || c == '\\')
    {
        return None;
    }
    let for_parse = trimmed.strip_suffix("{?dns}").unwrap_or(trimmed);
    if for_parse.contains('{') || for_parse.contains('}') {
        return None;
    }
    let parsed = Url::parse(for_parse).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

fn is_nextdns_host(url_str: &str) -> bool {
    let for_parse = url_str.strip_suffix("{?dns}").unwrap_or(url_str);
    let Ok(parsed) = Url::parse(for_parse) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    lower == "nextdns.io" || lower.ends_with(".nextdns.io")
}

fn resolve_doh_template(provider: &str, custom_url: &str) -> String {
    match provider.trim().to_ascii_lowercase().as_str() {
        "cloudflare" => "https://cloudflare-dns.com/dns-query".to_string(),
        "quad9" => "https://dns.quad9.net/dns-query".to_string(),
        "nextdns" => match sanitize_doh_url(custom_url) {
            Some(clean) if is_nextdns_host(&clean) => clean,
            _ => "https://dns.nextdns.io".to_string(),
        },
        "adguard" => "https://dns.adguard-dns.com/dns-query".to_string(),
        "google" => "https://dns.google/dns-query".to_string(),
        "mullvad" => "https://dns.mullvad.net/dns-query".to_string(),
        "custom" => sanitize_doh_url(custom_url)
            .unwrap_or_else(|| "https://cloudflare-dns.com/dns-query".to_string()),
        _ => "https://cloudflare-dns.com/dns-query".to_string(),
    }
}

/// Maps Zen-style DoH modes ("off" | "default" | "increased" | "max") to Chromium Local State values.
fn resolve_doh_config(mode: &str, provider: &str, custom_url: &str) -> (String, String) {
    match mode.trim().to_ascii_lowercase().as_str() {
        "off" => ("off".to_string(), String::new()),
        "increased" => (
            "automatic".to_string(),
            resolve_doh_template(provider, custom_url),
        ),
        "max" => (
            "secure".to_string(),
            resolve_doh_template(provider, custom_url),
        ),
        _ => ("automatic".to_string(), String::new()),
    }
}

pub fn apply_doh_to_local_state(
    profile_dir: &Path,
    mode: &str,
    provider: &str,
    custom_url: &str,
) -> Result<(), String> {
    let eb_dir = profile_dir.join("EBWebView");
    let _ = std::fs::create_dir_all(&eb_dir);
    let local_state_path = eb_dir.join("Local State");

    let mut root = match std::fs::read_to_string(&local_state_path) {
        Ok(raw) => serde_json::from_str::<serde_json::Value>(&raw)
            .map_err(|e| format!("Lỗi parse Local State: {}", e))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(format!("Lỗi đọc Local State: {}", e)),
    };
    if !root.is_object() {
        return Err("Local State không phải JSON object hợp lệ".to_string());
    }

    let (chromium_mode, templates) = resolve_doh_config(mode, provider, custom_url);
    if let Some(obj) = root.as_object_mut() {
        obj.insert(
            "dns_over_https".to_string(),
            serde_json::json!({
                "mode": chromium_mode,
                "templates": templates
            }),
        );
    }

    let payload = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("Lỗi serialize Local State: {}", e))?;
    write_atomic(&local_state_path, payload.as_bytes())
        .map_err(|e| format!("Lỗi ghi Local State: {}", e))?;
    Ok(())
}

pub fn build_browser_security_args(settings: &BrowserSettings) -> String {
    let mut disable_features = vec![
        "MediaRouter",
        "OptimizationHints",
        "Translate",
        "PreloadMediaEngagementData",
        "CalculateNativeWinOcclusion",
        "UseEcoQoSForBackgroundProcess",
    ];
    let (doh_mode, doh_templates) = resolve_doh_config(
        &settings.doh_mode,
        &settings.doh_provider,
        &settings.doh_custom_url,
    );
    if doh_mode == "off" {
        disable_features.push("DnsOverHttps");
    }

    let mut args = vec![
        "--disable-background-networking".to_string(),
        "--disable-domain-reliability".to_string(),
        "--disable-breakpad".to_string(),
        "--disable-sync".to_string(),
        "--disable-default-apps".to_string(),
        "--no-pings".to_string(),
        format!("--disable-features={}", disable_features.join(",")),
        "--enable-features=BackForwardCache".to_string(),
        "--renderer-process-limit=12".to_string(),
    ];

    if !doh_templates.is_empty() && doh_mode != "off" {
        if let Some(safe_tpl) = sanitize_doh_url(&doh_templates) {
            args.push(format!("--dns-over-https-templates={}", safe_tpl));
        }
    }
    if settings.webrtc_ip_protection {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string());
    }

    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("FEROX_SMOKE_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
    {
        args.push(format!("--remote-debugging-port={}", port));
    }

    args.join(" ")
}

pub fn is_local_or_private_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if clean.is_empty() {
        return false;
    }
    if clean == "localhost"
        || clean == "::1"
        || clean.ends_with(".localhost")
        || clean.ends_with(".local")
        || clean.ends_with(".localdomain")
        || clean.ends_with(".lan")
        || clean.ends_with(".internal")
        || clean.ends_with(".home.arpa")
        || clean.ends_with(".home")
        || clean.ends_with(".arpa")
        || clean.ends_with(".corp")
        || clean.ends_with(".intranet")
        || clean.ends_with(".router")
        || clean.ends_with(".wifi")
        || clean.ends_with(".hotspot")
    {
        return true;
    }
    if !clean.contains('.') && !clean.contains(':') {
        return true;
    }
    if let Ok(ip) = clean.parse::<Ipv4Addr>() {
        let oct = ip.octets();
        let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
        return ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || is_cgnat;
    }
    if let Ok(ip6) = clean.parse::<Ipv6Addr>() {
        if let Some(ip4) = ip6.to_ipv4_mapped() {
            return ip4.is_loopback() || ip4.is_private() || ip4.is_link_local();
        }
        let seg0 = ip6.segments()[0];
        let is_ula = (seg0 & 0xfe00) == 0xfc00;
        let is_link_local = (seg0 & 0xffc0) == 0xfe80;
        return ip6.is_loopback() || ip6.is_unspecified() || is_ula || is_link_local;
    }
    false
}

pub fn is_captive_portal_or_connectivity_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if clean.is_empty() {
        return false;
    }
    const CAPTIVE_HOSTS: &[&str] = &[
        "msftconnecttest.com",
        "msftncsi.com",
        "connectivitycheck.gstatic.com",
        "connectivitycheck.android.com",
        "clients1.google.com",
        "clients3.google.com",
        "clients4.google.com",
        "captive.apple.com",
        "detectportal.firefox.com",
        "detectportal.brave-http-only.com",
        "networkcheck.kde.org",
        "nmcheck.gnome.org",
        "connectivity-check.ubuntu.com",
        "neverssl.com",
        "httpforever.com",
        "routerlogin.net",
        "routerlogin.com",
        "tplinkwifi.net",
        "tplinklogin.net",
        "tplinkrepeater.net",
        "tendawifi.com",
        "mywifiext.net",
        "mywifiext.com",
        "miwifi.com",
        "fritz.box",
        "asusrouter.com",
        "router.asus.com",
        "linksyssmartwifi.com",
        "orbilogin.com",
        "orbilogin.net",
        "dlinkrouter.local",
        "setup.ubnt.com",
        "securelogin.arubanetworks.com",
        "securelogin.hpe.com",
        "login.meraki.com",
        "hotspot.ciscosystems.com",
        "wifi.cisco.com",
    ];
    CAPTIVE_HOSTS
        .iter()
        .any(|&h| clean == h || clean.ends_with(&format!(".{}", h)))
}

pub fn should_upgrade_to_https(
    raw_url: &str,
    https_only: bool,
    exceptions: &HashSet<String>,
) -> Option<String> {
    if !https_only {
        return None;
    }
    let parsed = Url::parse(raw_url).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if is_local_or_private_host(&host)
        || is_captive_portal_or_connectivity_host(&host)
        || exceptions.contains(&host)
    {
        return None;
    }
    let mut upgraded = parsed;
    if upgraded.port() == Some(80) {
        let _ = upgraded.set_port(None);
    }
    let _ = upgraded.set_scheme("https");
    Some(upgraded.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScriptKind {
    Latin,
    Cyrillic,
    Greek,
    Other,
}

fn classify_char_script(c: char) -> Option<ScriptKind> {
    if c.is_ascii_digit() || c == '-' || c == '_' {
        return None;
    }
    let u = c as u32;
    if c.is_ascii_alphabetic()
        || (0x00C0..=0x024F).contains(&u) // Latin-1 Supplement & Latin Extended-A/B
        || (0x1E00..=0x1EFF).contains(&u) // Latin Extended Additional (Vietnamese diacritics)
    {
        Some(ScriptKind::Latin)
    } else if (0x0400..=0x052F).contains(&u) {
        Some(ScriptKind::Cyrillic)
    } else if (0x0370..=0x03FF).contains(&u) || (0x1F00..=0x1FFF).contains(&u) {
        Some(ScriptKind::Greek)
    } else {
        Some(ScriptKind::Other)
    }
}

fn decode_punycode_label(encoded: &str) -> Option<String> {
    let input = encoded.as_bytes();
    let delim = input.iter().rposition(|&b| b == b'-');
    let mut output: Vec<char> = match delim {
        Some(pos) => {
            let prefix = std::str::from_utf8(&input[..pos]).ok()?;
            prefix.chars().collect()
        }
        None => Vec::new(),
    };
    let mut idx_in = delim.map(|p| p + 1).unwrap_or(0);
    let mut n: u32 = 128;
    let mut i: u32 = 0;
    let mut bias: u32 = 72;

    while idx_in < input.len() {
        let oldi = i;
        let mut w: u32 = 1;
        let mut k: u32 = 36;
        loop {
            if idx_in >= input.len() {
                return None;
            }
            let b = input[idx_in];
            idx_in += 1;
            let digit: u32 = match b {
                b'a'..=b'z' => (b - b'a') as u32,
                b'A'..=b'Z' => (b - b'A') as u32,
                b'0'..=b'9' => (b - b'0' + 26) as u32,
                _ => return None,
            };
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = if k <= bias {
                1
            } else if k >= bias + 26 {
                26
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(36 - t)?;
            k += 36;
        }
        let out_len = (output.len() + 1) as u32;
        let mut delta = i - oldi;
        delta = if oldi == 0 { delta / 700 } else { delta / 2 };
        delta += delta / out_len;
        let mut k_adapt = 0;
        while delta > ((36 - 1) * 26) / 2 {
            delta /= 35;
            k_adapt += 36;
        }
        bias = k_adapt + (36 * delta) / (delta + 38);
        n = n.checked_add(i / out_len)?;
        i %= out_len;
        let ch = char::from_u32(n)?;
        output.insert(i as usize, ch);
        i += 1;
    }

    Some(output.into_iter().collect())
}

pub fn check_homograph_host(raw_url: &str) -> Option<SpoofCheck> {
    let host = extract_host(raw_url);
    if host.is_empty() || !host.contains("xn--") {
        return None;
    }
    let mut decoded_labels = Vec::new();
    let mut flagged_reason: Option<&'static str> = None;

    for label in host.split('.') {
        if let Some(puny_body) = label.strip_prefix("xn--") {
            let Some(decoded) = decode_punycode_label(puny_body) else {
                flagged_reason = Some("malformed_punycode");
                decoded_labels.push(label.to_string());
                continue;
            };
            let mut has_latin = false;
            let mut has_cyrillic = false;
            let mut has_greek = false;
            let mut has_other = false;
            for ch in decoded.chars() {
                match classify_char_script(ch) {
                    Some(ScriptKind::Latin) => has_latin = true,
                    Some(ScriptKind::Cyrillic) => has_cyrillic = true,
                    Some(ScriptKind::Greek) => has_greek = true,
                    Some(ScriptKind::Other) => has_other = true,
                    None => {}
                }
            }
            let script_kinds = [has_latin, has_cyrillic, has_greek, has_other]
                .into_iter()
                .filter(|&x| x)
                .count();
            if script_kinds > 1 {
                flagged_reason = Some("mixed_script");
            } else if (has_cyrillic || has_greek) && flagged_reason.is_none() {
                flagged_reason = Some("confusable_script");
            }
            decoded_labels.push(decoded);
        } else {
            decoded_labels.push(label.to_string());
        }
    }

    flagged_reason.map(|reason| SpoofCheck {
        unicode_host: decoded_labels.join("."),
        punycode_host: host,
        reason,
    })
}

const DANGEROUS_EXTS: &[&str] = &[
    "exe", "msi", "msix", "appx", "appinstaller", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse",
    "wsf", "wsh", "scr", "hta", "lnk", "pif", "com", "reg", "iso", "img", "vhd", "vhdx", "cab",
    "jar", "dll", "chm", "cpl", "msc", "url", "inf", "xll", "xlsm", "docm", "pptm", "py", "pyw",
    "svg",
];

const DECOY_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "png", "jpg", "jpeg", "gif",
    "webp", "mp3", "mp4", "zip",
];

pub fn assess_download_risk(url: &str, save_path: &str) -> DownloadRisk {
    let raw_name = Path::new(save_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim_end_matches(['.', ' ', '\t'])
        .to_ascii_lowercase();

    let parts: Vec<&str> = raw_name.split('.').filter(|s| !s.is_empty()).collect();
    let ext = if parts.len() >= 2 {
        parts[parts.len() - 1]
    } else {
        ""
    };
    let host = extract_host(url);
    let is_insecure_http = url
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        && !is_local_or_private_host(&host);

    if parts.len() >= 3 && DANGEROUS_EXTS.contains(&ext) {
        let prev_ext = parts[parts.len() - 2];
        if DECOY_EXTS.contains(&prev_ext) {
            return DownloadRisk {
                level: "danger",
                reason_vi: format!("Tệp giả mạo đuôi kép (.{}.{}) dễ là mã độc", prev_ext, ext),
                reason_en: format!("Suspicious double extension (.{}.{})", prev_ext, ext),
            };
        }
    }

    if DANGEROUS_EXTS.contains(&ext) {
        return DownloadRisk {
            level: "danger",
            reason_vi: format!("Tệp thực thi / kịch bản (.{}) có thể gây hại", ext),
            reason_en: format!("Executable or script file (.{}) may harm your PC", ext),
        };
    }

    if is_insecure_http {
        return DownloadRisk {
            level: "warn",
            reason_vi: "Tải qua HTTP không mã hóa — tệp có thể bị sửa đổi trên đường truyền".to_string(),
            reason_en: "Downloaded over unencrypted HTTP connection".to_string(),
        };
    }

    DownloadRisk {
        level: "safe",
        reason_vi: String::new(),
        reason_en: String::new(),
    }
}

fn fill_random_bytes(buf: &mut [u8]) {
    if getrandom::getrandom(buf).is_ok() {
        return;
    }
    static FALLBACK_COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
        ^ (std::process::id() as u64).wrapping_mul(0x517c_c1b7_2722_0a95)
        ^ FALLBACK_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    for chunk in buf.chunks_mut(8) {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let bytes = seed.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

/// Maximum positive integer representable losslessly in JavaScript IEEE-754 `Number` (`2^53 - 1`).
pub const JS_MAX_SAFE_INTEGER: u64 = (1u64 << 53) - 1;

pub fn generate_session_seed() -> u64 {
    let mut bytes = [0u8; 8];
    fill_random_bytes(&mut bytes);
    (u64::from_le_bytes(bytes) & JS_MAX_SAFE_INTEGER).max(1)
}

pub fn generate_nonce_u64() -> u64 {
    let mut bytes = [0u8; 8];
    fill_random_bytes(&mut bytes);
    (u64::from_le_bytes(bytes) & JS_MAX_SAFE_INTEGER).max(1)
}

const PRIVACY_SHIELD_TEMPLATE: &str = include_str!("scripts/privacy_shield.js");
const WEBVIEW_CLOAK_TEMPLATE: &str = include_str!("scripts/webview_cloak.js");

pub fn build_webview_cloak_script(internal_key: &str) -> String {
    WEBVIEW_CLOAK_TEMPLATE.replace("__FEROX_INTERNAL_KEY__", internal_key)
}

pub fn build_privacy_shield_script(
    fp_level: &str,
    seed: u64,
    internal_key: &str,
    whitelisted_hosts: &[String],
) -> String {
    let level = match fp_level.trim().to_ascii_lowercase().as_str() {
        "strict" => "strict",
        "off" => "off",
        _ => "standard",
    };
    let clean_wl: Vec<String> = whitelisted_hosts
        .iter()
        .map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    let wl_json = serde_json::to_string(&clean_wl).unwrap_or_else(|_| "[]".to_string());
    PRIVACY_SHIELD_TEMPLATE
        .replace("__FEROX_FP__", level)
        .replace("__FEROX_SEED__", &seed.to_string())
        .replace("__FEROX_INTERNAL_KEY__", internal_key)
        .replace("__FEROX_WHITELIST__", &wl_json)
}

pub fn generate_salt() -> String {
    let mut bytes = [0u8; 16];
    fill_random_bytes(&mut bytes);
    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
}

const PIN_PBKDF2_ITERS: u32 = 210_000;

fn hash_pin_v1_legacy(pin: &str, salt: &str) -> String {
    let mut current = format!("{}:{}", salt, pin);
    for _ in 0..10_000 {
        current = sha256_hex(current.as_bytes());
    }
    format!("v1${}${}", salt, current)
}

pub fn hash_pin(pin: &str, salt: &str) -> String {
    let mut dk = [0u8; 32];
    pbkdf2_hmac::<Sha256>(pin.as_bytes(), salt.as_bytes(), PIN_PBKDF2_ITERS, &mut dk);
    let mut hex = String::with_capacity(64);
    for b in dk {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    format!("v2${}${}", salt, hex)
}

pub fn pin_hash_needs_upgrade(stored: &str) -> bool {
    stored.starts_with("v1$")
}

pub fn verify_pin(pin: &str, stored: &str) -> bool {
    let mut parts = stored.splitn(3, '$');
    let Some(version) = parts.next() else {
        return false;
    };
    let Some(salt) = parts.next() else {
        return false;
    };
    let Some(expected_hash) = parts.next() else {
        return false;
    };
    let candidate = match version {
        "v2" => hash_pin(pin, salt),
        "v1" => hash_pin_v1_legacy(pin, salt),
        _ => return false,
    };
    let cand_bytes = candidate.as_bytes();
    let exp_bytes = stored.as_bytes();
    if expected_hash.is_empty() || cand_bytes.len() != exp_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in cand_bytes.iter().zip(exp_bytes.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

pub fn normalize_password_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    };
    let parsed = Url::parse(&candidate).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?.trim();
    if host.is_empty() {
        return None;
    }
    match parsed.port() {
        Some(port) => Some(format!("{}://{}:{}", scheme, host.to_ascii_lowercase(), port)),
        None => Some(format!("{}://{}", scheme, host.to_ascii_lowercase())),
    }
}

pub fn registrable_site_key(origin_or_url: &str) -> Option<String> {
    let parsed = Url::parse(origin_or_url.trim()).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed
        .host_str()?
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.parse::<Ipv4Addr>().is_ok()
        || host.parse::<Ipv6Addr>().is_ok()
    {
        return None;
    }
    let suffix = psl::List.suffix(host.as_bytes())?;
    // Private / multi-tenant suffixes (github.io, vercel.app, onrender.com, fly.dev, etc.)
    // return None so callers fall back safely to exact-origin matching.
    if suffix.typ() == Some(psl::Type::Private) {
        return None;
    }
    let domain = psl::List.domain(host.as_bytes())?;
    std::str::from_utf8(domain.as_bytes())
        .ok()
        .map(|s| s.to_string())
}

pub fn can_autofill_origin(page_origin: &str, cred_origin: &str) -> bool {
    if page_origin.is_empty() || cred_origin.is_empty() {
        return false;
    }
    if page_origin.eq_ignore_ascii_case(cred_origin) {
        return true;
    }
    if !page_origin.starts_with("https://") || !cred_origin.starts_with("https://") {
        return false;
    }
    match (
        registrable_site_key(page_origin),
        registrable_site_key(cred_origin),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

const FEROX_DPAPI_ENTROPY_V2: &[u8] = b"FeroxBrowser.DPAPI.VaultEntropy.v2";

#[cfg(test)]
pub fn encrypt_secret_dpapi(plaintext: &str) -> Result<String, String> {
    let bytes = plaintext.as_bytes();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: if bytes.is_empty() {
            std::ptr::null_mut()
        } else {
            bytes.as_ptr() as *mut u8
        },
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: FEROX_DPAPI_ENTROPY_V2.len() as u32,
        pbData: FEROX_DPAPI_ENTROPY_V2.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &in_blob,
            None,
            Some(&entropy_blob),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI encrypt failed: {:?}", e))?;
        let encrypted = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        if !out_blob.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        }
        Ok(format!("dpapi:v2:{}", B64.encode(encrypted)))
    }
}

fn dpapi_unprotect_raw(raw: &[u8], with_entropy: bool) -> Result<String, String> {
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: raw.len() as u32,
        pbData: if raw.is_empty() {
            std::ptr::null_mut()
        } else {
            raw.as_ptr() as *mut u8
        },
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: FEROX_DPAPI_ENTROPY_V2.len() as u32,
        pbData: FEROX_DPAPI_ENTROPY_V2.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            if with_entropy { Some(&entropy_blob) } else { None },
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI decrypt failed: {:?}", e))?;
        let mut plain = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        if !out_blob.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        }
        let decoded = String::from_utf8(plain.clone()).map_err(|e| format!("UTF-8 decode failed: {}", e));
        plain.zeroize();
        decoded
    }
}

pub fn decrypt_secret_dpapi(encoded: &str) -> Result<String, String> {
    if let Some(b64) = encoded.strip_prefix("dpapi:v2:") {
        let raw = B64
            .decode(b64)
            .map_err(|e| format!("Base64 decode failed: {}", e))?;
        return dpapi_unprotect_raw(&raw, true);
    }
    let b64 = encoded
        .strip_prefix("dpapi:")
        .ok_or_else(|| "Unsupported secret format".to_string())?;
    let raw = B64
        .decode(b64)
        .map_err(|e| format!("Base64 decode failed: {}", e))?;
    dpapi_unprotect_raw(&raw, false)
}

pub const PASSWORD_BRIDGE_SCRIPT_TEMPLATE: &str = include_str!("scripts/password_bridge.js");

pub fn build_password_bridge_script(
    bridge_token: &str,
    host_msg_token: &str,
    internal_key: &str,
) -> String {
    PASSWORD_BRIDGE_SCRIPT_TEMPLATE
        .replace("__FEROX_BRIDGE_TOKEN__", bridge_token)
        .replace("__FEROX_HOST_TOKEN__", host_msg_token)
        .replace("__FEROX_INTERNAL_KEY__", internal_key)
}

pub const POPUP_GUARD_SCRIPT_TEMPLATE: &str = include_str!("scripts/popup_guard.js");

pub fn build_popup_guard_script(
    bridge_token: &str,
    host_msg_token: &str,
    internal_key: &str,
) -> String {
    POPUP_GUARD_SCRIPT_TEMPLATE
        .replace("__FEROX_BRIDGE_TOKEN__", bridge_token)
        .replace("__FEROX_HOST_TOKEN__", host_msg_token)
        .replace("__FEROX_INTERNAL_KEY__", internal_key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupDecision {
    Allow,
    Block(&'static str),
}

pub fn is_trusted_auth_or_payment_host(host: &str) -> bool {
    let clean = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty() {
        return false;
    }
    const TRUSTED: &[&str] = &[
        "accounts.google.com",
        "apis.google.com",
        "login.microsoftonline.com",
        "login.live.com",
        "login.windows.net",
        "account.microsoft.com",
        "appleid.apple.com",
        "idmsa.apple.com",
        "github.com",
        "gitlab.com",
        "bitbucket.org",
        "facebook.com",
        "paypal.com",
        "checkout.stripe.com",
        "billing.stripe.com",
        "discord.com",
        "x.com",
        "twitter.com",
        "linkedin.com",
        "auth0.com",
        "okta.com",
        "oktapreview.com",
        "onelogin.com",
        "duosecurity.com",
        "pingidentity.com",
        "b2clogin.com",
        "amazoncognito.com",
        "clerk.accounts.dev",
        "clerk.com",
        "supabase.co",
        "firebaseapp.com",
        "workos.com",
        "stytch.com",
        "kinde.com",
        "frontegg.com",
        "descope.com",
        "id.atlassian.com",
        "login.salesforce.com",
        "signin.aws.amazon.com",
        "login.steampowered.com",
        "steamcommunity.com",
        "oauth.telegram.org",
        "accounts.spotify.com",
        "account.battle.net",
        "accounts.nintendo.com",
        "epicgames.com",
        "sonyentertainmentnetwork.com",
        "my.account.sony.com",
        "login.yahoo.com",
        "login.yahoo.co.jp",
        "id.zalo.me",
        "oauth.zaloapp.com",
        "twitch.tv",
        "slack.com",
        "accounts.snapchat.com",
        "access.line.me",
        "kakao.com",
        "accounts.kakao.com",
        "login.yandex.ru",
        "id.vk.com",
        "oauth.vk.com",
        "accounts.shopify.com",
    ];
    TRUSTED
        .iter()
        .any(|&h| clean == h || clean.ends_with(&format!(".{}", h)))
}

/// Hosts that legitimately render federated login or anti-bot challenge iframes.
pub fn is_auth_iframe_host(host: &str) -> bool {
    let clean = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty() {
        return false;
    }
    const AUTH_IFRAME_HOSTS: &[&str] = &[
        "accounts.google.com",
        "login.microsoftonline.com",
        "login.live.com",
        "appleid.apple.com",
        "idmsa.apple.com",
        "auth0.com",
        "okta.com",
        "oktapreview.com",
        "onelogin.com",
        "duosecurity.com",
        "b2clogin.com",
        "amazoncognito.com",
        "clerk.accounts.dev",
        "clerk.com",
        "firebaseapp.com",
        "id.zalo.me",
        "oauth.zaloapp.com",
        "oauth.telegram.org",
        "challenges.cloudflare.com",
        "hcaptcha.com",
        "recaptcha.net",
    ];
    AUTH_IFRAME_HOSTS
        .iter()
        .any(|&h| clean == h || clean.ends_with(&format!(".{}", h)))
}

/// Detects standard OAuth 2.0 / OIDC / SAML / SSO authorization endpoints.
pub fn is_oauth_like_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let path = parsed.path().to_ascii_lowercase();
    let query = parsed.query().unwrap_or("").to_ascii_lowercase();
    let has_auth_path = [
        "/oauth/",
        "/oauth2/",
        "/openid/",
        "/saml/",
        "/saml2/",
        "/sso/",
        "/__/auth/handler",
        "/connect/authorize",
        "/v1/authorize",
        "/v2/authorize",
        "/auth/login",
        "/auth/realms/",
        "/login/oauth",
    ]
    .iter()
    .any(|p| path.contains(p))
        || ["/oauth", "/oauth2", "/authorize", "/sso"]
            .iter()
            .any(|suffix| path.ends_with(suffix));
    let has_oauth_query = [
        "client_id=",
        "redirect_uri=",
        "response_type=",
        "code_challenge=",
        "samlrequest=",
        "id_token_hint=",
        "scope=openid",
    ]
    .iter()
    .any(|q| query.contains(q));
    has_auth_path || has_oauth_query
}

pub fn looks_like_ad_redirect_popup(target_url: &str) -> bool {
    let Ok(parsed) = Url::parse(target_url) else {
        return false;
    };
    if let Some(host) = parsed.host_str() {
        if let Ok(ip) = host.trim_matches(['[', ']']).parse::<Ipv4Addr>() {
            if !ip.is_loopback() && !ip.is_private() && !ip.is_link_local() {
                return true;
            }
        }
    }
    let path_and_q = format!(
        "{}?{}",
        parsed.path().to_ascii_lowercase(),
        parsed.query().unwrap_or("").to_ascii_lowercase()
    );
    const PATTERNS: &[&str] = &[
        "/afu.php",
        "/popunder",
        "/pop.php",
        "/pop/redirect",
        "/click.php?",
        "/clk?",
        "/adclick",
        "/go/ad",
    ];
    PATTERNS.iter().any(|p| path_and_q.contains(p))
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_popup_policy(
    popup_blocker_enabled: bool,
    source_allowed: bool,
    is_user_initiated: bool,
    source_url: &str,
    target_url: &str,
    has_window_features: bool,
    recent_cross_site_short: usize,
    recent_cross_site_window: usize,
    adblock_matched: bool,
    threat_matched: bool,
) -> PopupDecision {
    if threat_matched {
        return PopupDecision::Block("threat");
    }
    if source_allowed {
        return PopupDecision::Allow;
    }
    if adblock_matched {
        return PopupDecision::Block("adblock");
    }
    if !popup_blocker_enabled {
        return PopupDecision::Allow;
    }
    if !is_user_initiated {
        return PopupDecision::Block("unsolicited");
    }
    let lower_target = target_url.trim().to_ascii_lowercase();
    let is_blank_target = lower_target.is_empty() || lower_target == "about:blank";
    if lower_target.starts_with("javascript:") {
        return PopupDecision::Block("blank_popup");
    }
    if is_blank_target {
        // Many OAuth SDKs (Firebase, Google Sign-In, Auth0, Apple JS, MSAL) open a blank popup
        // synchronously inside a user click handler and then assign popup.location.href asynchronously.
        if has_window_features {
            return PopupDecision::Allow;
        }
        return PopupDecision::Block("blank_popup");
    }
    let same_origin = match (
        normalize_password_origin(source_url),
        normalize_password_origin(target_url),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    let same_site = is_internal_scheme_url(source_url)
        || same_origin
        || (registrable_site_key(source_url).is_some()
            && registrable_site_key(source_url) == registrable_site_key(target_url));
    if !same_site {
        let target_host = extract_host(target_url);
        if is_trusted_auth_or_payment_host(&target_host)
            || is_oauth_like_url(target_url)
            || (!target_host.is_empty() && is_local_or_private_host(&target_host))
        {
            return PopupDecision::Allow;
        }
        if has_window_features {
            return PopupDecision::Block("popunder_features");
        }
        if recent_cross_site_short >= 1 || recent_cross_site_window >= 2 {
            return PopupDecision::Block("burst");
        }
        if looks_like_ad_redirect_popup(target_url) {
            return PopupDecision::Block("ad_redirect");
        }
    }
    PopupDecision::Allow
}

pub fn generate_bridge_token() -> String {
    let mut bytes = [0u8; 16];
    fill_random_bytes(&mut bytes);
    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
}

const VAULT_FORMAT_V1: &str = "ferox-vault-v1";
const VAULT_FORMAT_V2: &str = "ferox-vault-v2";
const VAULT_PBKDF2_ITERS_V2: u32 = 600_000;

fn vault_v2_aad(format: &str, kdf: &str, iterations: u32, salt: &str, nonce: &str) -> String {
    format!("{}|{}|{}|{}|{}", format, kdf, iterations, salt, nonce)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct VaultEnvelope {
    format: String,
    kdf: String,
    iterations: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PortablePasswordRecord {
    pub origin: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub updated_at: i64,
}

pub fn encrypt_vault_payload(plaintext: &[u8], passphrase: &str) -> Result<String, String> {
    if passphrase.chars().count() < 6 {
        return Err("Mật khẩu bảo vệ phải có ít nhất 6 ký tự".into());
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    getrandom::getrandom(&mut salt).map_err(|e| format!("Lỗi sinh salt ngẫu nhiên: {}", e))?;
    getrandom::getrandom(&mut nonce_bytes)
        .map_err(|e| format!("Lỗi sinh nonce ngẫu nhiên: {}", e))?;

    let salt_b64 = B64.encode(salt);
    let nonce_b64 = B64.encode(nonce_bytes);
    let aad = vault_v2_aad(
        VAULT_FORMAT_V2,
        "pbkdf2-sha256",
        VAULT_PBKDF2_ITERS_V2,
        &salt_b64,
        &nonce_b64,
    );

    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, VAULT_PBKDF2_ITERS_V2, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| format!("Không khởi tạo được AES-GCM: {}", e));
    key.zeroize();
    let cipher = cipher?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|e| format!("Mã hóa vault thất bại: {}", e))?;

    let env = VaultEnvelope {
        format: VAULT_FORMAT_V2.to_string(),
        kdf: "pbkdf2-sha256".to_string(),
        iterations: VAULT_PBKDF2_ITERS_V2,
        salt: salt_b64,
        nonce: nonce_b64,
        ciphertext: B64.encode(ciphertext),
    };
    serde_json::to_string_pretty(&env).map_err(|e| format!("Lỗi serialize vault: {}", e))
}

pub fn decrypt_vault_payload(encoded_json: &str, passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("Vui lòng nhập mật khẩu giải mã".into());
    }
    let env: VaultEnvelope =
        serde_json::from_str(encoded_json).map_err(|_| "Định dạng tệp mã hóa không hợp lệ".to_string())?;
    let is_v2 = env.format == VAULT_FORMAT_V2;
    if (!is_v2 && env.format != VAULT_FORMAT_V1) || env.kdf != "pbkdf2-sha256" {
        return Err("Phiên bản hoặc thuật toán vault không được hỗ trợ".into());
    }
    if !(10_000..=2_000_000).contains(&env.iterations) {
        return Err("Số vòng PBKDF2 không hợp lệ".into());
    }
    let salt = B64
        .decode(env.salt.trim())
        .map_err(|_| "Salt Base64 không hợp lệ".to_string())?;
    let nonce_bytes = B64
        .decode(env.nonce.trim())
        .map_err(|_| "Nonce Base64 không hợp lệ".to_string())?;
    if nonce_bytes.len() != 12 {
        return Err("Độ dài nonce AES-GCM phải là 12 byte".to_string());
    }
    let ciphertext = B64
        .decode(env.ciphertext.trim())
        .map_err(|_| "Dữ liệu mã hóa Base64 không hợp lệ".to_string())?;

    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, env.iterations, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| format!("Không khởi tạo được AES-GCM: {}", e));
    key.zeroize();
    let cipher = cipher?;
    let res = if is_v2 {
        let aad = vault_v2_aad(&env.format, &env.kdf, env.iterations, env.salt.trim(), env.nonce.trim());
        cipher.decrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: ciphertext.as_ref(),
                aad: aad.as_bytes(),
            },
        )
    } else {
        cipher.decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_ref())
    };
    res.map_err(|_| "Sai mật khẩu bảo vệ hoặc tệp dữ liệu đã bị chỉnh sửa".to_string())
}

fn detect_csv_separator(clean: &str) -> char {
    let first_line = clean.lines().next().unwrap_or("");
    let commas = first_line.matches(',').count();
    let semis = first_line.matches(';').count();
    let tabs = first_line.matches('\t').count();
    if tabs > commas && tabs >= semis {
        '\t'
    } else if semis > commas {
        ';'
    } else {
        ','
    }
}

fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let clean = text.strip_prefix('\u{feff}').unwrap_or(text);
    let sep = detect_csv_separator(clean);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = clean.chars().peekable();
    let mut in_quotes = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' if field.is_empty() => in_quotes = true,
                ch if ch == sep => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                other => field.push(other),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn parse_import_timestamp(raw: &str) -> i64 {
    let Ok(v) = raw.trim().parse::<i64>() else {
        return 0;
    };
    if v > 10_000_000_000 {
        v / 1000
    } else if v > 0 {
        v
    } else {
        0
    }
}

pub fn parse_passwords_csv(csv_text: &str) -> Vec<PortablePasswordRecord> {
    let rows = parse_csv_rows(csv_text);
    let Some(header) = rows.first() else {
        return Vec::new();
    };
    let mut url_idx = None;
    let mut user_idx = None;
    let mut pass_idx = None;
    let mut ts_idx = None;

    for (idx, col) in header.iter().enumerate() {
        match col.trim().to_ascii_lowercase().as_str() {
            "url" | "origin" | "hostname" | "website" | "formsubmiturl" | "login_uri" | "uri"
            | "signon_realm" => {
                url_idx.get_or_insert(idx);
            }
            "username" | "user" | "login" | "email" | "usernamevalue" | "login_username"
            | "login name" | "account" => {
                user_idx.get_or_insert(idx);
            }
            "password" | "pass" | "passwordvalue" | "login_password" => {
                pass_idx.get_or_insert(idx);
            }
            "timepasswordchanged" | "updated_at" => {
                ts_idx.get_or_insert(idx);
            }
            _ => {}
        }
    }

    let (Some(ui), Some(pi)) = (url_idx, pass_idx) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for r in rows.iter().skip(1) {
        let Some(raw_url) = r.get(ui).map(|s| s.trim()) else {
            continue;
        };
        let Some(origin) = normalize_password_origin(raw_url) else {
            continue;
        };
        let password = r.get(pi).cloned().unwrap_or_default();
        if password.is_empty() {
            continue;
        }
        let username = user_idx
            .and_then(|i| r.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let updated_at = ts_idx
            .and_then(|i| r.get(i))
            .map(|s| parse_import_timestamp(s))
            .unwrap_or(0);
        out.push(PortablePasswordRecord {
            origin,
            username,
            password,
            updated_at,
        });
    }
    out
}

pub fn parse_passwords_universal(raw_text: &str) -> Vec<PortablePasswordRecord> {
    let trimmed = raw_text.strip_prefix('\u{feff}').unwrap_or(raw_text).trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let mut out = Vec::new();
            if let Some(items) = val.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    let Some(login) = item.get("login") else {
                        continue;
                    };
                    let password = login
                        .get("password")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if password.is_empty() {
                        continue;
                    }
                    let username = login
                        .get("username")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    let raw_uri = login
                        .get("uris")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.iter().find_map(|u| u.get("uri").and_then(|s| s.as_str())))
                        .unwrap_or_default();
                    if let Some(origin) = normalize_password_origin(raw_uri) {
                        out.push(PortablePasswordRecord {
                            origin,
                            username,
                            password,
                            updated_at: 0,
                        });
                    }
                }
                return out;
            }
            if let Some(arr) = val.as_array() {
                for item in arr {
                    let raw_url = item
                        .get("origin")
                        .or_else(|| item.get("url"))
                        .or_else(|| item.get("uri"))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let Some(origin) = normalize_password_origin(raw_url) else {
                        continue;
                    };
                    let password = item
                        .get("password")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if password.is_empty() {
                        continue;
                    }
                    let username = item
                        .get("username")
                        .or_else(|| item.get("user"))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    let updated_at = item
                        .get("updated_at")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    out.push(PortablePasswordRecord {
                        origin,
                        username,
                        password,
                        updated_at,
                    });
                }
                return out;
            }
        }
    }
    parse_passwords_csv(raw_text)
}

fn escape_csv_cell(val: &str) -> String {
    if val.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

pub fn format_passwords_csv(items: &[PortablePasswordRecord]) -> String {
    let mut out = String::from("name,url,username,password\n");
    for item in items {
        let host = extract_host(&item.origin);
        let name = if host.is_empty() {
            item.origin.as_str()
        } else {
            host.as_str()
        };
        out.push_str(&escape_csv_cell(name));
        out.push(',');
        out.push_str(&escape_csv_cell(&item.origin));
        out.push(',');
        out.push_str(&escape_csv_cell(&item.username));
        out.push(',');
        out.push_str(&escape_csv_cell(&item.password));
        out.push('\n');
    }
    out
}

/// `expected_origin` is the origin the host approved. The script refuses to run in any other
/// document, because the tab can navigate between the host check and script execution.
pub fn build_fill_password_script(
    internal_key: &str,
    expected_origin: &str,
    username: &str,
    password: &str,
    is_auto: bool,
) -> String {
    let key_json = serde_json::to_string(internal_key).unwrap_or_else(|_| "\"\"".to_string());
    let origin_json =
        serde_json::to_string(expected_origin).unwrap_or_else(|_| "\"\"".to_string());
    let u_json = serde_json::to_string(username).unwrap_or_else(|_| "\"\"".to_string());
    let p_json = serde_json::to_string(password).unwrap_or_else(|_| "\"\"".to_string());
    let auto_js = if is_auto { "true" } else { "false" };
    format!(
        r#"(() => {{
  if (window.location.origin !== {origin_json}) return false;
  const ns = window[Symbol.for({key_json})];
  const U = {u_json};
  const P = {p_json};
  const IS_AUTO = {auto_js};
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  function flashField(el) {{
    try {{
      const prevShadow = el.style.boxShadow;
      const prevTrans = el.style.transition;
      el.style.transition = 'box-shadow 180ms ease';
      el.style.boxShadow = '0 0 0 2px rgba(59,130,246,0.45)';
      setTimeout(() => {{
        try {{
          el.style.boxShadow = prevShadow;
          el.style.transition = prevTrans;
        }} catch (_) {{}}
      }}, 650);
    }} catch (_) {{}}
  }}
  function setVal(el, v) {{
    if (!el) return;
    const prev = el.value;
    if (setter) setter.call(el, v); else el.value = v;
    if (el._valueTracker && typeof el._valueTracker.setValue === 'function') {{
      el._valueTracker.setValue(prev);
    }}
    try {{
      el.dispatchEvent(new InputEvent('input', {{ bubbles: true, composed: true, inputType: 'insertText', data: v }}));
    }} catch (_) {{
      el.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
    }}
    el.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
    flashField(el);
  }}
  function isVis(el) {{
    if (!el || el.disabled || el.readOnly || el.type === 'hidden') return false;
    const st = getComputedStyle(el);
    if (st.display === 'none' || st.visibility === 'hidden') return false;
    const r = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
    if (r && (r.width <= 0 || r.height <= 0)) return false;
    return true;
  }}
  function scoreUsernameInput(el) {{
    if (!isVis(el)) return -1;
    const t = (el.type || 'text').toLowerCase();
    if (t !== 'email' && t !== 'text' && t !== 'tel') return -1;
    if ((el.getAttribute('role') || '').toLowerCase() === 'searchbox') return -1;
    if ((el.getAttribute('role') || '').toLowerCase() === 'combobox') return -1;
    const meta = [el.name, el.id, el.placeholder, el.getAttribute('aria-label'), el.autocomplete]
      .filter(Boolean).join(' ').toLowerCase();
    if (/search|query|filter|captcha|otp|totp|2fa|coupon|promo|tìm kiếm/.test(meta)) return -1;
    let score = 0;
    const ac = (el.autocomplete || '').toLowerCase();
    if (ac.includes('username') || ac.includes('email')) score += 100;
    if (t === 'email') score += 70;
    if (/user|email|e-mail|login|account|identifier|phone|mobile|signin|tài khoản/.test(meta)) score += 50;
    if (t === 'text' || t === 'tel') score += 10;
    return score;
  }}
  function querySelectorAllDeep(root, sel) {{
    const out = [];
    const seen = new Set();
    function walk(node) {{
      if (!node || seen.has(node)) return;
      seen.add(node);
      if (node.querySelectorAll) {{
        node.querySelectorAll(sel).forEach((el) => out.push(el));
        node.querySelectorAll('*').forEach((el) => {{
          if (el.shadowRoot) walk(el.shadowRoot);
        }});
      }}
    }}
    walk(root || document);
    return out;
  }}
  const activeHint = (ns && ns.pwActiveInput && ns.pwActiveInput.isConnected && isVis(ns.pwActiveInput))
    ? ns.pwActiveInput
    : (document.activeElement && document.activeElement.tagName === 'INPUT' && isVis(document.activeElement) ? document.activeElement : null);
  let targetPw = null;
  if (activeHint && (activeHint.type || '').toLowerCase() === 'password') {{
    targetPw = activeHint;
  }} else if (activeHint) {{
    const activeScope = activeHint.form || activeHint.getRootNode?.() || document;
    const scopedPws = querySelectorAllDeep(activeScope, 'input[type="password"]').filter(isVis);
    if (scopedPws.length > 0) targetPw = scopedPws[0];
  }}
  const visPws = querySelectorAllDeep(document, 'input[type="password"]').filter(isVis);
  if (!targetPw) {{
    targetPw = visPws[0] || querySelectorAllDeep(document, 'input[type="password"]')[0] || null;
  }}
  if (!targetPw || !isVis(targetPw)) {{
    if (IS_AUTO || !U) return false;
    let bestEl = (activeHint && scoreUsernameInput(activeHint) >= 0) ? activeHint : null;
    if (!bestEl) {{
      const candidates = querySelectorAllDeep(document, 'input[type="email"], input[type="text"], input:not([type]), input[type="tel"]')
        .map((el) => ({{ el, s: scoreUsernameInput(el) }}))
        .filter((x) => x.s >= 50)
        .sort((a, b) => b.s - a.s);
      bestEl = candidates[0]?.el || querySelectorAllDeep(document, 'input[type="email"], input[type="text"], input:not([type]), input[type="tel"]').find((el) => scoreUsernameInput(el) >= 0) || null;
    }}
    if (!bestEl) return false;
    setVal(bestEl, U);
    if (ns && ns.pwMarkFilled) ns.pwMarkFilled(null, bestEl, U, '');
    return true;
  }}
  const scope = targetPw.form || targetPw.getRootNode?.() || document;
  const scopeVisPws = querySelectorAllDeep(scope, 'input[type="password"]').filter(isVis);
  if (IS_AUTO) {{
    const pwAc = (targetPw.autocomplete || '').toLowerCase();
    if (pwAc.includes('new-password') || scopeVisPws.length >= 2 || (targetPw.value && targetPw.value.length > 0)) {{
      return false;
    }}
  }}
  let filledUserEl = null;
  if (U) {{
    const all = querySelectorAllDeep(scope, 'input');
    const idx = all.indexOf(targetPw);
    let bestScore = -1;
    for (let i = (idx >= 0 ? idx - 1 : all.length - 1); i >= 0; i--) {{
      const cand = all[i];
      const sc = scoreUsernameInput(cand);
      if (sc > bestScore) {{
        bestScore = sc;
        filledUserEl = cand;
      }}
    }}
    if (!filledUserEl && activeHint && activeHint !== targetPw && scoreUsernameInput(activeHint) >= 0) {{
      filledUserEl = activeHint;
    }}
    if (filledUserEl && (!IS_AUTO || !(filledUserEl.value || '').trim())) {{
      setVal(filledUserEl, U);
    }}
  }}
  setVal(targetPw, P);
  if (ns && ns.pwMarkFilled) ns.pwMarkFilled(targetPw, filledUserEl, U, P);
  return true;
}})();"#,
        origin_json = origin_json,
        key_json = key_json,
        u_json = u_json,
        p_json = p_json,
        auto_js = auto_js
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doh_config_matches_zen_modes() {
        assert_eq!(
            resolve_doh_config("off", "cloudflare", ""),
            ("off".to_string(), String::new())
        );
        assert_eq!(
            resolve_doh_config("default", "quad9", ""),
            ("automatic".to_string(), String::new())
        );
        assert_eq!(
            resolve_doh_config("increased", "quad9", ""),
            (
                "automatic".to_string(),
                "https://dns.quad9.net/dns-query".to_string()
            )
        );
        assert_eq!(
            resolve_doh_config("max", "custom", "https://dns.example.org/dns-query"),
            (
                "secure".to_string(),
                "https://dns.example.org/dns-query".to_string()
            )
        );
    }

    #[test]
    fn doh_rejects_argument_injection_and_non_https_urls() {
        assert!(sanitize_doh_url("https://dns.nextdns.io/abc123").is_some());
        assert!(sanitize_doh_url("https://doh.example.com/dns-query{?dns}").is_some());
        assert!(sanitize_doh_url("https://dns.nextdns.io/abc --disable-web-security").is_none());
        assert!(sanitize_doh_url("https://dns.nextdns.io/abc\t--foo").is_none());
        assert!(sanitize_doh_url("https://dns.nextdns.io/abc\n--bar").is_none());
        assert!(sanitize_doh_url("https://dns.nextdns.io/abc\"--baz").is_none());
        assert!(sanitize_doh_url("http://dns.example.com/dns-query").is_none());
        assert!(sanitize_doh_url("https://evil.com/nextdns").is_some());
        assert_eq!(
            resolve_doh_template("nextdns", "https://evil.com/nextdns"),
            "https://dns.nextdns.io"
        );
        assert_eq!(
            resolve_doh_template("nextdns", "https://dns.nextdns.io/a1b2c3 --disable-gpu"),
            "https://dns.nextdns.io"
        );
        assert_eq!(
            resolve_doh_template("custom", "https://doh.example.org/dns\t--disable-web-security"),
            "https://cloudflare-dns.com/dns-query"
        );
    }

    #[test]
    fn local_state_preserves_keys_and_writes_doh() {
        let dir = std::env::temp_dir().join(format!("ferox_doh_test_{}", std::process::id()));
        let eb = dir.join("EBWebView");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&eb).unwrap();
        std::fs::write(eb.join("Local State"), r#"{"custom_key":42}"#).unwrap();

        apply_doh_to_local_state(&dir, "max", "cloudflare", "").unwrap();
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(eb.join("Local State")).unwrap())
                .unwrap();
        assert_eq!(written["custom_key"], 42);
        assert_eq!(written["dns_over_https"]["mode"], "secure");
        assert_eq!(
            written["dns_over_https"]["templates"],
            "https://cloudflare-dns.com/dns-query"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn https_upgrade_skips_local_and_exceptions() {
        let mut ex = HashSet::new();
        assert_eq!(
            should_upgrade_to_https("http://example.com/a?b=1", true, &ex),
            Some("https://example.com/a?b=1".to_string())
        );
        assert_eq!(should_upgrade_to_https("http://localhost:8080/", true, &ex), None);
        assert_eq!(should_upgrade_to_https("http://192.168.1.1/", true, &ex), None);
        ex.insert("example.com".to_string());
        assert_eq!(should_upgrade_to_https("http://example.com/a", true, &ex), None);
        assert_eq!(should_upgrade_to_https("http://other.com/", false, &ex), None);
    }

    #[test]
    fn homograph_flags_cyrillic_and_allows_vietnamese_latin() {
        // Cyrillic small "а" in "аpple.com" -> xn--pple-43d.com
        let spoof = check_homograph_host("https://xn--pple-43d.com/login");
        assert!(spoof.is_some());
        assert_eq!(spoof.unwrap().reason, "mixed_script");

        // Pure Cyrillic label (e.g. Russian characters) flagged as confusable_script
        assert_eq!(decode_punycode_label("80akhbyknj4f").as_deref(), Some("испытание"));
        let cyr = check_homograph_host("https://xn--80akhbyknj4f.xn--p1ai/");
        assert!(cyr.is_some());

        // Vietnamese domain "tiếngviệt.vn" -> pure Latin Extended, must NOT trigger warning
        let vn_url = url::Url::parse("https://tiếngviệt.vn/").unwrap();
        assert!(vn_url.as_str().contains("xn--"));
        let vn = check_homograph_host(vn_url.as_str());
        assert!(vn.is_none());
    }

    #[test]
    fn download_risk_detects_double_ext_exe_and_http() {
        assert_eq!(
            assess_download_risk("https://site.com/a", "C:\\dl\\invoice.pdf.exe").level,
            "danger"
        );
        assert_eq!(
            assess_download_risk("https://site.com/app.msi", "C:\\dl\\setup.msi").level,
            "danger"
        );
        assert_eq!(
            assess_download_risk("http://site.com/doc.pdf", "C:\\dl\\doc.pdf").level,
            "warn"
        );
        assert_eq!(
            assess_download_risk("https://site.com/doc.pdf", "C:\\dl\\doc.pdf").level,
            "safe"
        );
    }

    #[test]
    fn pin_hash_and_verify_work() {
        let salt = generate_salt();
        assert_eq!(salt.len(), 32);
        assert_ne!(salt, generate_salt());

        let hash = hash_pin("2580", &salt);
        assert!(hash.starts_with("v2$"));
        assert!(!pin_hash_needs_upgrade(&hash));
        assert!(verify_pin("2580", &hash));
        assert!(!verify_pin("9999", &hash));
        assert!(!verify_pin("2580", "invalid"));

        let legacy = hash_pin_v1_legacy("2580", "abcd1234");
        assert!(legacy.starts_with("v1$"));
        assert!(pin_hash_needs_upgrade(&legacy));
        assert!(verify_pin("2580", &legacy));
        assert!(!verify_pin("9999", &legacy));
    }

    #[test]
    fn ipv6_local_extensionless_and_corrupt_local_state_handled() {
        assert!(is_local_or_private_host("[fd12:3456:789a::1]"));
        assert!(is_local_or_private_host("[fe80::1]"));
        assert_eq!(
            assess_download_risk("https://site.com/file", "C:\\dl\\exe").level,
            "safe"
        );
        assert_eq!(
            assess_download_risk("HTTP://site.com/doc.pdf", "C:\\dl\\doc.pdf").level,
            "warn"
        );

        let dir = std::env::temp_dir().join(format!("ferox_corrupt_ls_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let eb = dir.join("EBWebView");
        std::fs::create_dir_all(&eb).unwrap();
        std::fs::write(eb.join("Local State"), "{not valid json").unwrap();
        assert!(apply_doh_to_local_state(&dir, "max", "cloudflare", "").is_err());
        assert_eq!(
            std::fs::read_to_string(eb.join("Local State")).unwrap(),
            "{not valid json"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dpapi_roundtrip_and_origin_normalization_work() {
        let enc = encrypt_secret_dpapi("S3cr3t!Pass#2026").unwrap();
        assert!(enc.starts_with("dpapi:"));
        assert_eq!(decrypt_secret_dpapi(&enc).unwrap(), "S3cr3t!Pass#2026");
        assert!(decrypt_secret_dpapi("plaintext:not_allowed").is_err());

        assert_eq!(
            normalize_password_origin("github.com/login").as_deref(),
            Some("https://github.com")
        );
        assert_eq!(
            normalize_password_origin("http://LOCALHOST:3000/auth").as_deref(),
            Some("http://localhost:3000")
        );
        assert!(normalize_password_origin("javascript:alert(1)").is_none());
    }

    #[test]
    fn vault_payload_roundtrip_and_tamper_rejected() {
        let secret = b"{\"hello\":\"ferox\"}";
        let encoded = encrypt_vault_payload(secret, "strongPass!99").unwrap();
        assert_eq!(decrypt_vault_payload(&encoded, "strongPass!99").unwrap(), secret);
        assert!(decrypt_vault_payload(&encoded, "wrongPass!99").is_err());

        let mut val: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        val["ciphertext"] = serde_json::Value::String("AAAA".to_string());
        assert!(decrypt_vault_payload(&val.to_string(), "strongPass!99").is_err());
        assert!(encrypt_vault_payload(secret, "123").is_err());
    }

    #[test]
    fn password_csv_parse_and_format_roundtrip() {
        let sample = "\u{feff}name,url,username,password\n\
            \"GitHub, Inc.\",https://github.com/login,\"user@example.com\",\"pa\"\"ss,word\"\n\
            Invalid,javascript:alert(1),bob,123\n";
        let parsed = parse_passwords_csv(sample);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].origin, "https://github.com");
        assert_eq!(parsed[0].username, "user@example.com");
        assert_eq!(parsed[0].password, "pa\"ss,word");

        let exported = format_passwords_csv(&parsed);
        let reparsed = parse_passwords_csv(&exported);
        assert_eq!(reparsed, parsed);
    }

    #[test]
    fn universal_password_parser_handles_zen_bitwarden_and_semicolon() {
        let zen_csv = "url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged\n\
            https://accounts.google.com,alice@example.com,zenPass!1,,,{111},1700000000000,1700000100000,1700000200000\n";
        let zen = parse_passwords_universal(zen_csv);
        assert_eq!(zen.len(), 1);
        assert_eq!(zen[0].origin, "https://accounts.google.com");
        assert_eq!(zen[0].username, "alice@example.com");
        assert_eq!(zen[0].password, "zenPass!1");
        assert_eq!(zen[0].updated_at, 1_700_000_200);

        let bw_csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
            ,,login,GitLab,,,,https://gitlab.com/users/sign_in,dev@gitlab.com,glPass!2,\n";
        let bw = parse_passwords_universal(bw_csv);
        assert_eq!(bw.len(), 1);
        assert_eq!(bw[0].origin, "https://gitlab.com");
        assert_eq!(bw[0].username, "dev@gitlab.com");
        assert_eq!(bw[0].password, "glPass!2");

        let bw_json = r#"{"encrypted":false,"items":[{"login":{"username":"bw@ex.com","password":"secretBW","uris":[{"uri":"https://vault.example.org/login"}]}}]}"#;
        let bwj = parse_passwords_universal(bw_json);
        assert_eq!(bwj.len(), 1);
        assert_eq!(bwj[0].origin, "https://vault.example.org");
        assert_eq!(bwj[0].username, "bw@ex.com");
        assert_eq!(bwj[0].password, "secretBW");

        let semi_csv = "url;username;password\nhttps://semi.example.com;alice;pass;semi\n";
        let semi = parse_passwords_universal(semi_csv);
        assert_eq!(semi.len(), 1);
        assert_eq!(semi[0].origin, "https://semi.example.com");
        assert_eq!(semi[0].username, "alice");
        assert_eq!(semi[0].password, "pass");
    }

    #[test]
    fn registrable_site_key_and_autofill_origin_rules() {
        assert_eq!(
            registrable_site_key("https://login.example.com").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            registrable_site_key("https://mail.corp.com.vn").as_deref(),
            Some("corp.com.vn")
        );
        assert_eq!(
            registrable_site_key("https://auth.service.co.uk").as_deref(),
            Some("service.co.uk")
        );
        assert!(registrable_site_key("https://user.github.io").is_none());
        assert!(registrable_site_key("https://127.0.0.1:8080").is_none());
        assert!(registrable_site_key("http://localhost:3000").is_none());

        assert!(can_autofill_origin(
            "https://app.example.com",
            "https://login.example.com"
        ));
        assert!(can_autofill_origin(
            "https://portal.edu.vn",
            "https://sso.portal.edu.vn"
        ));
        // PSL protects two-part ccTLDs and private multi-tenant PaaS domains
        assert_eq!(
            registrable_site_key("https://victim.co.id").as_deref(),
            Some("victim.co.id")
        );
        assert!(!can_autofill_origin(
            "https://attacker.co.id",
            "https://victim.co.id"
        ));
        assert!(!can_autofill_origin(
            "https://evil.onrender.com",
            "https://app.onrender.com"
        ));
        assert!(!can_autofill_origin(
            "https://evil.fly.dev",
            "https://app.fly.dev"
        ));
        assert!(can_autofill_origin(
            "https://user.github.io",
            "https://user.github.io"
        ));
        assert!(!can_autofill_origin(
            "https://other.github.io",
            "https://user.github.io"
        ));
        assert!(!can_autofill_origin(
            "http://app.example.com",
            "https://login.example.com"
        ));
        assert!(!can_autofill_origin(
            "https://app.example.com",
            "http://login.example.com"
        ));
    }

    #[test]
    fn fill_password_script_embeds_auto_flag_and_react_tracker() {
        let manual = build_fill_password_script("k1", "https://ex.com", "alice@ex.com", "p\"ass", false);
        let guard = manual
            .find("if (window.location.origin !== \"https://ex.com\") return false;")
            .expect("origin guard");
        assert!(guard < manual.find("const ns =").unwrap());
        assert!(guard < manual.find("const P =").unwrap());
        assert!(manual.contains("const IS_AUTO = false;"));
        assert!(manual.contains("_valueTracker"));
        assert!(manual.contains("alice@ex.com"));

        let auto = build_fill_password_script("k1", "https://ex.com", "alice@ex.com", "p\"ass", true);
        assert!(auto.contains("const IS_AUTO = true;"));
        assert!(auto.contains("new-password"));
    }

    #[test]
    fn test_evaluate_popup_policy() {
        let src = "https://movie-site.example/watch";
        // Threat always blocked even if source_allowed
        assert_eq!(
            evaluate_popup_policy(true, true, true, src, "https://bad.test/", false, 0, 0, false, true),
            PopupDecision::Block("threat")
        );
        // source_allowed overrides non-threat blocks
        assert_eq!(
            evaluate_popup_policy(true, true, false, src, "https://ads.test/", true, 3, 5, true, false),
            PopupDecision::Allow
        );
        // Adblock match blocks even with user click
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "https://popads.net/p", false, 0, 0, true, false),
            PopupDecision::Block("adblock")
        );
        // Unsolicited popup blocked
        assert_eq!(
            evaluate_popup_policy(true, false, false, src, "https://other.org/", false, 0, 0, false, false),
            PopupDecision::Block("unsolicited")
        );
        // Blank popup without window features blocked; user-initiated blank popup WITH features allowed for OAuth SDKs
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "about:blank", false, 0, 0, false, false),
            PopupDecision::Block("blank_popup")
        );
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "about:blank", true, 0, 0, false, false),
            PopupDecision::Allow
        );
        assert_eq!(
            evaluate_popup_policy(true, false, false, src, "about:blank", true, 0, 0, false, false),
            PopupDecision::Block("unsolicited")
        );
        // Cross-site popunder with window features blocked
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "https://other.org/", true, 0, 0, false, false),
            PopupDecision::Block("popunder_features")
        );
        // Custom enterprise SSO / OAuth2 popup allowed with window features
        assert_eq!(
            evaluate_popup_policy(
                true,
                false,
                true,
                src,
                "https://sso.company.org/oauth2/authorize?client_id=abc&response_type=code",
                true,
                0,
                0,
                false,
                false
            ),
            PopupDecision::Allow
        );
        // Captive portal & local router URLs skip HTTPS-Only upgrade
        let empty_exc = HashSet::new();
        assert_eq!(
            should_upgrade_to_https("http://www.msftconnecttest.com/redirect", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://captive.apple.com/hotspot-detect.html", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://connectivitycheck.gstatic.com/generate_204", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://neverssl.com/", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://router/", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://tplinkwifi.net/", true, &empty_exc),
            None
        );
        assert_eq!(
            should_upgrade_to_https("http://example.com/", true, &empty_exc),
            Some("https://example.com/".to_string())
        );
        // Empty host must never be treated as local/private (prevents adblock/popup bypass)
        assert!(!is_local_or_private_host(""));
        assert!(!is_local_or_private_host("   "));
        // data:/blob: popups with windowFeatures must not bypass popup blocker
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "data:text/html,hi", true, 0, 0, false, false),
            PopupDecision::Block("popunder_features")
        );
        // Blog/docs URLs mentioning oauth must not be misclassified as OAuth endpoints
        assert!(!is_oauth_like_url("https://example.com/blog/oauth-tutorial"));
        assert!(is_oauth_like_url("https://sso.company.org/oauth2/authorize?client_id=abc"));
        // Trusted OAuth/payment host allowed even with window features
        assert_eq!(
            evaluate_popup_policy(
                true,
                false,
                true,
                src,
                "https://accounts.google.com/o/oauth2/v2/auth",
                true,
                0,
                0,
                false,
                false
            ),
            PopupDecision::Allow
        );
        // Same-site navigation allowed
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "https://cdn.movie-site.example/ep2", true, 0, 0, false, false),
            PopupDecision::Allow
        );
        // Burst limiting blocks rapid cross-site popups
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "https://other.org/", false, 1, 1, false, false),
            PopupDecision::Block("burst")
        );
        // Same-origin localhost popup with window features allowed
        assert_eq!(
            evaluate_popup_policy(
                true,
                false,
                true,
                "http://localhost:3000/app",
                "http://localhost:3000/oauth",
                true,
                0,
                0,
                false,
                false
            ),
            PopupDecision::Allow
        );
        // Trailing-dot executable risk detection
        assert_eq!(
            assess_download_risk("https://example.com/a", "C:\\Downloads\\payload.exe.").level,
            "danger"
        );
        assert_eq!(
            assess_download_risk("https://example.com/a", "C:\\Downloads\\disk.vhdx").level,
            "danger"
        );
        // Ad redirect path pattern blocked
        assert_eq!(
            evaluate_popup_policy(true, false, true, src, "https://redir.xyz/afu.php?zone=1", false, 0, 0, false, false),
            PopupDecision::Block("ad_redirect")
        );
    }

    #[test]
    fn test_browser_security_args_disables_eco_qos() {
        let settings = BrowserSettings::default();
        let args = build_browser_security_args(&settings);
        assert!(args.contains("UseEcoQoSForBackgroundProcess"));
        assert!(args.contains("--disable-features=") && args.contains("UseEcoQoSForBackgroundProcess"));
        assert!(!args.contains("--enable-features=BackForwardCache,UseEcoQoSForBackgroundProcess"));
        assert!(args.contains("--enable-features=BackForwardCache"));
    }

    #[test]
    fn test_js_safe_nonce_and_session_seed_roundtrip_f64() {
        assert_eq!(JS_MAX_SAFE_INTEGER, 9_007_199_254_740_991);
        for _ in 0..256 {
            let nonce = generate_nonce_u64();
            assert!((1..=JS_MAX_SAFE_INTEGER).contains(&nonce));
            assert_eq!((nonce as f64) as u64, nonce);

            let seed = generate_session_seed();
            assert!((1..=JS_MAX_SAFE_INTEGER).contains(&seed));
            assert_eq!((seed as f64) as u64, seed);
        }
    }

    #[test]
    fn test_twitch_compatibility_scripts_preserve_native_prototypes() {
        // Popup guard must not monkey-patch window.open or HTMLAnchorElement.prototype.click
        let pg = build_popup_guard_script("bt", "ht", "ik");
        assert!(!pg.contains("window.open ="));
        assert!(!pg.contains("HTMLAnchorElement.prototype.click ="));
        assert!(!pg.contains("window.__ferox"));
        assert!(pg.contains("twitch.tv"));
        assert!(is_trusted_auth_or_payment_host("twitch.tv"));
        assert!(is_trusted_auth_or_payment_host("passport.twitch.tv"));

        // Privacy shield must only activate in strict mode, respect whitelist, and never spoof Worker-mismatched hardware props
        let ps = build_privacy_shield_script(
            "strict",
            12345,
            "ik",
            &["Twitch.TV".to_string(), "example.com".to_string()],
        );
        assert!(ps.contains("if (FP !== 'strict') return;"));
        assert!(ps.contains("twitch.tv"));
        assert!(!ps.contains("hardwareConcurrency"));
        assert!(!ps.contains("deviceMemory"));
        assert!(!ps.contains("globalPrivacyControl"));
        assert!(!ps.contains("window.__ferox"));

        // WebView cloak removes window.chrome.webview on external pages while sparing ferox.app
        let cloak = build_webview_cloak_script("ik");
        assert!(cloak.contains("delete window.chrome.webview"));
        assert!(cloak.contains("ferox.app"));
        assert!(!cloak.contains("window.__ferox"));
    }
}
