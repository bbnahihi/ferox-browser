use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use url::Url;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

use crate::ipc::BrowserSettings;
use crate::util::{extract_host, sha256_hex, write_atomic};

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

fn resolve_doh_template(provider: &str, custom_url: &str) -> String {
    match provider.trim().to_ascii_lowercase().as_str() {
        "cloudflare" => "https://cloudflare-dns.com/dns-query".to_string(),
        "quad9" => "https://dns.quad9.net/dns-query".to_string(),
        "nextdns" => {
            let trimmed = custom_url.trim();
            if trimmed.starts_with("https://") && trimmed.contains("nextdns") {
                trimmed.to_string()
            } else {
                "https://dns.nextdns.io".to_string()
            }
        }
        "adguard" => "https://dns.adguard-dns.com/dns-query".to_string(),
        "google" => "https://dns.google/dns-query".to_string(),
        "mullvad" => "https://dns.mullvad.net/dns-query".to_string(),
        "custom" => {
            let trimmed = custom_url.trim();
            if trimmed.starts_with("https://") && trimmed.len() > 10 && !trimmed.contains(' ') {
                trimmed.to_string()
            } else {
                "https://cloudflare-dns.com/dns-query".to_string()
            }
        }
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
        "--disable-component-update".to_string(),
        "--disable-domain-reliability".to_string(),
        "--disable-breakpad".to_string(),
        "--disable-sync".to_string(),
        "--disable-default-apps".to_string(),
        "--no-pings".to_string(),
        format!("--disable-features={}", disable_features.join(",")),
        "--enable-features=BackForwardCache,UseEcoQoSForBackgroundProcess".to_string(),
        "--renderer-process-limit=12".to_string(),
    ];

    if !doh_templates.is_empty() && doh_mode != "off" {
        let safe_tpl = doh_templates.replace('"', "");
        args.push(format!("--dns-over-https-templates={}", safe_tpl));
    }
    if settings.webrtc_ip_protection {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string());
    }

    args.join(" ")
}

fn is_local_or_private_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if clean.is_empty()
        || clean == "localhost"
        || clean == "::1"
        || clean.ends_with(".localhost")
        || clean.ends_with(".local")
        || clean.ends_with(".lan")
        || clean.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = clean.parse::<Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local();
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
    if is_local_or_private_host(&host) || exceptions.contains(&host) {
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
            let decoded = decode_punycode_label(puny_body)?;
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
            } else if has_cyrillic || has_greek {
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
    "exe", "msi", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "scr", "hta",
    "lnk", "pif", "com", "reg", "iso", "img", "cab", "jar", "dll",
];

const DECOY_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "png", "jpg", "jpeg", "gif",
    "webp", "mp3", "mp4", "zip",
];

pub fn assess_download_risk(url: &str, save_path: &str) -> DownloadRisk {
    let filename = Path::new(save_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let parts: Vec<&str> = filename.split('.').collect();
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

pub fn generate_session_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let pid = std::process::id() as u64;
    nanos ^ pid.wrapping_mul(0x517c_c1b7_2722_0a95)
}

const PRIVACY_SHIELD_TEMPLATE: &str = include_str!("scripts/privacy_shield.js");

pub fn build_privacy_shield_script(gpc_enabled: bool, fp_level: &str, seed: u64) -> String {
    let level = match fp_level.trim().to_ascii_lowercase().as_str() {
        "off" => "off",
        "strict" => "strict",
        _ => "standard",
    };
    let gpc_js = if gpc_enabled { "true" } else { "false" };
    PRIVACY_SHIELD_TEMPLATE
        .replace("__FEROX_GPC__", gpc_js)
        .replace("__FEROX_FP__", level)
        .replace("__FEROX_SEED__", &seed.to_string())
}

pub fn generate_salt() -> String {
    let seed = generate_session_seed();
    let hex = sha256_hex(format!("ferox-salt-{}-{}", seed, std::process::id()).as_bytes());
    hex.chars().take(16).collect()
}

pub fn hash_pin(pin: &str, salt: &str) -> String {
    let mut current = format!("{}:{}", salt, pin);
    for _ in 0..10_000 {
        current = sha256_hex(current.as_bytes());
    }
    format!("v1${}${}", salt, current)
}

pub fn verify_pin(pin: &str, stored: &str) -> bool {
    let mut parts = stored.splitn(3, '$');
    let Some("v1") = parts.next() else {
        return false;
    };
    let Some(salt) = parts.next() else {
        return false;
    };
    let Some(expected_hash) = parts.next() else {
        return false;
    };
    let candidate = hash_pin(pin, salt);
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
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &in_blob,
            None,
            None,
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
        Ok(format!("dpapi:{}", B64.encode(encrypted)))
    }
}

pub fn decrypt_secret_dpapi(encoded: &str) -> Result<String, String> {
    let b64 = encoded
        .strip_prefix("dpapi:")
        .ok_or_else(|| "Unsupported secret format".to_string())?;
    let raw = B64
        .decode(b64)
        .map_err(|e| format!("Base64 decode failed: {}", e))?;
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: raw.len() as u32,
        pbData: if raw.is_empty() {
            std::ptr::null_mut()
        } else {
            raw.as_ptr() as *mut u8
        },
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI decrypt failed: {:?}", e))?;
        let plain = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        if !out_blob.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        }
        String::from_utf8(plain).map_err(|e| format!("UTF-8 decode failed: {}", e))
    }
}

pub const PASSWORD_BRIDGE_SCRIPT: &str = include_str!("scripts/password_bridge.js");

pub fn build_fill_password_script(username: &str, password: &str) -> String {
    let u_json = serde_json::to_string(username).unwrap_or_else(|_| "\"\"".to_string());
    let p_json = serde_json::to_string(password).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const U = {u_json};
  const P = {p_json};
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  function setVal(el, v) {{
    if (!el) return;
    if (setter) setter.call(el, v); else el.value = v;
    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }}
  const pws = Array.from(document.querySelectorAll('input[type="password"]'))
    .filter((el) => !el.disabled && getComputedStyle(el).display !== 'none' && getComputedStyle(el).visibility !== 'hidden');
  const targetPw = pws[0] || document.querySelector('input[type="password"]');
  if (!targetPw) return false;
  if (U) {{
    const scope = targetPw.form || document;
    const all = Array.from(scope.querySelectorAll('input'));
    const idx = all.indexOf(targetPw);
    for (let i = (idx >= 0 ? idx - 1 : all.length - 1); i >= 0; i--) {{
      const el = all[i];
      const t = (el.type || 'text').toLowerCase();
      if (!el.disabled && (t === 'email' || t === 'text' || t === 'tel') && getComputedStyle(el).display !== 'none') {{
        setVal(el, U);
        break;
      }}
    }}
  }}
  setVal(targetPw, P);
  return true;
}})();"#,
        u_json = u_json,
        p_json = p_json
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
        let hash = hash_pin("2580", "abcd1234");
        assert!(verify_pin("2580", &hash));
        assert!(!verify_pin("9999", &hash));
        assert!(!verify_pin("2580", "invalid"));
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
}
