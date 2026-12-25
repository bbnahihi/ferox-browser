use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ring::signature::{UnparsedPublicKey, RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::ipc::ExtensionInfo;
use crate::storage::ExtensionMeta;
use crate::util::USER_AGENT_BROWSER;

const MAX_EXTENSION_PACKAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXTENSION_ENTRY_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EXTENSION_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
const MAX_EXTENSION_ENTRIES: usize = 4096;
const MAX_EXTENSION_ICON_BYTES: u64 = 2 * 1024 * 1024;

static EXT_UNPACK_SEQ: AtomicU64 = AtomicU64::new(1);

fn sanitize_manifest_rel_path(raw: String) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let path_part = trimmed.split(['?', '#']).next().unwrap_or("");
    if path_part.is_empty() || path_part.contains('\\') {
        return None;
    }
    if Path::new(path_part).components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    Some(trimmed.to_string())
}

fn has_windows_reserved_component(path: &Path) -> bool {
    for comp in path.components() {
        if let Component::Normal(os_name) = comp {
            let name = os_name.to_string_lossy();
            if name.ends_with('.') || name.ends_with(' ') {
                return true;
            }
            let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
            if matches!(
                stem.as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            ) {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone)]
struct ParsedManifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub popup_path: Option<String>,
    pub options_path: Option<String>,
    pub icon_data_url: Option<String>,
    pub permissions: Vec<String>,
    pub key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawManifest {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    action: Option<ActionSection>,
    browser_action: Option<ActionSection>,
    page_action: Option<ActionSection>,
    icons: Option<HashMap<String, String>>,
    options_page: Option<String>,
    options_ui: Option<OptionsUi>,
    permissions: Option<Vec<String>>,
    host_permissions: Option<Vec<String>>,
    #[serde(default)]
    content_scripts: Vec<ContentScript>,
    key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ContentScript {
    #[serde(default)]
    matches: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ActionSection {
    default_popup: Option<String>,
    default_icon: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct OptionsUi {
    page: Option<String>,
}

/// Chromium accepts a BOM and `//` or `/* */` comments in manifests; serde_json does not.
fn to_strict_json(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.trim_start_matches('\u{feff}').chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '/' && chars.peek() == Some(&'/') {
            while chars.next_if(|&n| n != '\n').is_some() {}
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = ' ';
            for n in chars.by_ref() {
                if prev == '*' && n == '/' {
                    break;
                }
                prev = n;
            }
            out.push(' ');
        } else {
            in_string = c == '"';
            out.push(c);
        }
    }
    out
}

/// Makes extension-controlled text safe for a native prompt: one short line, with no control or
/// invisible formatting characters that could hide or reorder what follows it.
fn prompt_text(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .take(max_chars)
        .collect()
}

fn parse_manifest(ext_dir: &Path) -> Result<ParsedManifest, String> {
    let manifest_path = ext_dir.join("manifest.json");
    let raw_str = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Không đọc được manifest.json: {}", e))?;
    let raw: RawManifest = serde_json::from_str(&to_strict_json(&raw_str))
        .map_err(|e| format!("manifest.json không hợp lệ: {}", e))?;

    let mut name = raw
        .name
        .unwrap_or_else(|| {
            ext_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Extension".to_string())
        });
    if name.starts_with("__MSG_") {
        if let Some(resolved) = resolve_i18n_message(ext_dir, &name) {
            name = resolved;
        }
    }

    let mut description = raw.description.unwrap_or_default();
    if description.starts_with("__MSG_") {
        if let Some(resolved) = resolve_i18n_message(ext_dir, &description) {
            description = resolved;
        }
    }

    let action = raw
        .action
        .as_ref()
        .or(raw.browser_action.as_ref())
        .or(raw.page_action.as_ref());

    let popup_path = action
        .and_then(|a| a.default_popup.clone())
        .and_then(sanitize_manifest_rel_path);

    let options_path = raw
        .options_page
        .clone()
        .or_else(|| raw.options_ui.and_then(|u| u.page))
        .and_then(sanitize_manifest_rel_path);

    let icon_rel = pick_best_icon(action.and_then(|a| a.default_icon.as_ref()), raw.icons.as_ref());
    let icon_data_url = icon_rel.and_then(|rel| load_icon_data_url(ext_dir, &rel));

    let mut permissions = raw.permissions.unwrap_or_default();
    if let Some(hosts) = raw.host_permissions {
        permissions.extend(hosts);
    }
    permissions.extend(raw.content_scripts.into_iter().flat_map(|c| c.matches));
    let mut seen = HashSet::new();
    permissions.retain(|p| seen.insert(p.clone()));

    Ok(ParsedManifest {
        name,
        version: raw.version.unwrap_or_else(|| "1.0.0".to_string()),
        description,
        popup_path,
        options_path,
        icon_data_url,
        permissions,
        key: raw.key,
    })
}

pub struct ExtensionConsent {
    pub name: String,
    pub permissions: Vec<String>,
}

/// What the user must agree to before `dir` is installed.
pub fn read_extension_consent(dir: &Path) -> Result<ExtensionConsent, String> {
    parse_manifest(dir).map(|m| ExtensionConsent {
        name: prompt_text(&m.name, 60),
        permissions: m.permissions,
    })
}

/// Bullet list for the native consent prompt, most powerful permissions first.
pub fn format_permission_list(permissions: &[String], english: bool) -> String {
    const MAX_SHOWN: usize = 16;
    const POWERFUL: &[&str] = &[
        "debugger", "nativeMessaging", "proxy", "management", "cookies", "history", "webRequest",
        "webRequestBlocking", "clipboardRead", "userScripts", "desktopCapture", "tabCapture",
        "downloads", "privacy",
    ];
    if permissions.is_empty() {
        return if english { "• No special permissions" } else { "• Không cần quyền đặc biệt" }.to_string();
    }
    let all_sites = |p: &str| matches!(p, "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*");
    let mut lines = Vec::new();
    if permissions.iter().any(|p| all_sites(p)) {
        lines.push(if english {
            "• Read and change your data on ALL websites".to_string()
        } else {
            "• Đọc và thay đổi dữ liệu của bạn trên MỌI trang web".to_string()
        });
    }
    let mut rest: Vec<&String> = permissions.iter().filter(|p| !all_sites(p)).collect();
    rest.sort_by_key(|p| !POWERFUL.contains(&p.as_str()));
    lines.extend(rest.iter().take(MAX_SHOWN).map(|p| {
        format!("• {}", prompt_text(p, 80))
    }));
    if rest.len() > MAX_SHOWN {
        lines.push(format!("• … +{}", rest.len() - MAX_SHOWN));
    }
    lines.join("\n")
}

fn resolve_i18n_message(ext_dir: &Path, key: &str) -> Option<String> {
    let trimmed = key.strip_prefix("__MSG_")?.strip_suffix("__")?;
    for locale in ["en", "en_US", "vi"] {
        let p = ext_dir.join("_locales").join(locale).join("messages.json");
        if let Ok(txt) = std::fs::read_to_string(p) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                if let Some(msg) = val.get(trimmed).and_then(|v| v.get("message")).and_then(|m| m.as_str()) {
                    return Some(msg.to_string());
                }
            }
        }
    }
    None
}

fn pick_best_icon(
    default_icon: Option<&serde_json::Value>,
    icons: Option<&HashMap<String, String>>,
) -> Option<String> {
    if let Some(val) = default_icon {
        if let Some(s) = val.as_str() {
            return Some(s.trim_start_matches('/').to_string());
        }
        if let Some(map) = val.as_object() {
            for size in ["48", "32", "64", "128", "16"] {
                if let Some(s) = map.get(size).and_then(|v| v.as_str()) {
                    return Some(s.trim_start_matches('/').to_string());
                }
            }
            if let Some(s) = map.values().find_map(|v| v.as_str()) {
                return Some(s.trim_start_matches('/').to_string());
            }
        }
    }
    if let Some(map) = icons {
        for size in ["48", "64", "128", "32", "16"] {
            if let Some(s) = map.get(size) {
                return Some(s.trim_start_matches('/').to_string());
            }
        }
        if let Some(s) = map.values().next() {
            return Some(s.trim_start_matches('/').to_string());
        }
    }
    None
}

fn load_icon_data_url(ext_dir: &Path, rel: &str) -> Option<String> {
    let rel_path = Path::new(rel);
    if rel_path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    let base_dir = std::fs::canonicalize(ext_dir).ok()?;
    let canon_path = std::fs::canonicalize(ext_dir.join(rel_path)).ok()?;
    if !canon_path.starts_with(&base_dir) {
        return None;
    }
    let meta = canon_path.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_EXTENSION_ICON_BYTES {
        return None;
    }
    let bytes = std::fs::read(&canon_path).ok()?;
    let mime = match canon_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase()
        .as_str()
    {
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        _ => "image/png",
    };
    Some(format!("data:{};base64,{}", mime, B64.encode(bytes)))
}

/// Unpack a `.zip` or `.crx` extension archive safely into `extensions_root/<slug>`.
pub fn unpack_extension_package(package_path: &Path, extensions_root: &Path) -> Result<PathBuf, String> {
    let pkg_meta = std::fs::metadata(package_path)
        .map_err(|e| format!("Không đọc được gói extension: {}", e))?;
    if pkg_meta.len() > MAX_EXTENSION_PACKAGE_BYTES {
        return Err("Gói extension vượt quá giới hạn 64 MB".into());
    }
    let bytes = std::fs::read(package_path)
        .map_err(|e| format!("Không đọc được gói extension: {}", e))?;

    let zip_bytes = extract_zip_slice(&bytes)?;
    let slug = package_path
        .file_stem()
        .map(|s| sanitize_slug(&s.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "extension".to_string());

    let mut dest_dir = extensions_root.join(&slug);
    if dest_dir.exists() {
        let ts = chrono::Utc::now().timestamp_millis();
        let seq = EXT_UNPACK_SEQ.fetch_add(1, Ordering::Relaxed);
        dest_dir = extensions_root.join(format!("{}_{}_{}", slug, ts, seq));
    }
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("Không tạo được thư mục extension: {}", e))?;

    let result = (|| -> Result<PathBuf, String> {
        let cursor = Cursor::new(zip_bytes);
        let mut archive = ZipArchive::new(cursor)
            .map_err(|e| format!("File nén extension không hợp lệ: {}", e))?;
        if archive.len() > MAX_EXTENSION_ENTRIES {
            return Err("Gói extension chứa quá nhiều tệp (tối đa 4096 mục)".into());
        }
        let mut total_bytes: u64 = 0;

        for i in 0..archive.len() {
            let entry = archive
                .by_index(i)
                .map_err(|e| format!("Lỗi đọc mục trong gói nén: {}", e))?;

            let enclosed = match entry.enclosed_name() {
                Some(p) => p.to_path_buf(),
                None => return Err("Phát hiện đường dẫn không an toàn (zip-slip) trong gói extension".into()),
            };
            if enclosed
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
                || has_windows_reserved_component(&enclosed)
            {
                return Err("Đường dẫn không hợp lệ trong gói extension".into());
            }

            let out_path = dest_dir.join(&enclosed);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path)
                    .map_err(|e| format!("Không tạo được thư mục con: {}", e))?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Không tạo được thư mục cha: {}", e))?;
                }
                let mut out_file = std::fs::File::create(&out_path)
                    .map_err(|e| format!("Không ghi được file extension: {}", e))?;
                let mut buf = Vec::new();
                entry
                    .take(MAX_EXTENSION_ENTRY_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("Lỗi giải nén dữ liệu: {}", e))?;
                if buf.len() as u64 > MAX_EXTENSION_ENTRY_BYTES {
                    return Err("Tệp trong gói extension vượt quá giới hạn 32 MB".into());
                }
                total_bytes = total_bytes.saturating_add(buf.len() as u64);
                if total_bytes > MAX_EXTENSION_TOTAL_BYTES {
                    return Err("Tổng dung lượng giải nén extension vượt quá giới hạn 128 MB".into());
                }
                std::io::Write::write_all(&mut out_file, &buf)
                    .map_err(|e| format!("Lỗi ghi dữ liệu giải nén: {}", e))?;
            }
        }

        if !dest_dir.join("manifest.json").exists() {
            // Handle packages that wrap everything in a single top-level directory
            let subdirs: Vec<PathBuf> = std::fs::read_dir(&dest_dir)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.is_dir())
                .collect();
            if subdirs.len() == 1 && subdirs[0].join("manifest.json").exists() {
                return Ok(subdirs[0].clone());
            }
            return Err("Không tìm thấy manifest.json trong gói extension".into());
        }

        Ok(dest_dir.clone())
    })();

    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dest_dir);
    }
    result
}

/// Strips CRX2/CRX3 headers if present and returns the ZIP payload starting at `PK\x03\x04`.
fn extract_zip_slice(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.starts_with(b"PK\x03\x04") {
        return Ok(bytes);
    }
    if bytes.starts_with(b"Cr24") {
        // Search for ZIP local file header PK\x03\x04 after CRX header
        if bytes.len() >= 12 {
            let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            if version == 3 {
                let header_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
                let offset = 12 + header_len;
                if offset < bytes.len() && bytes[offset..].starts_with(b"PK\x03\x04") {
                    return Ok(&bytes[offset..]);
                }
            } else if version == 2 && bytes.len() >= 16 {
                let pub_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
                let sig_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
                let offset = 16 + pub_len + sig_len;
                if offset < bytes.len() && bytes[offset..].starts_with(b"PK\x03\x04") {
                    return Ok(&bytes[offset..]);
                }
            }
        }
        if let Some(pos) = bytes.windows(4).position(|w| w == b"PK\x03\x04") {
            return Ok(&bytes[pos..]);
        }
    }
    Err("Định dạng không hỗ trợ (chỉ hỗ trợ .zip, .crx hoặc thư mục unpacked)".into())
}

fn sanitize_slug(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn is_valid_chrome_ext_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'a'..=b'p'))
}

pub fn parse_chrome_webstore_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if is_valid_chrome_ext_id(&lower) {
        return Some(lower);
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "chromewebstore.google.com" && host != "chrome.google.com" {
        return None;
    }
    if let Some(segs) = parsed.path_segments() {
        for seg in segs {
            let cand = seg.to_ascii_lowercase();
            if is_valid_chrome_ext_id(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

pub fn resolve_webstore_prodversion(raw: Option<&str>) -> String {
    if let Some(ver) = raw.map(str::trim) {
        if !ver.is_empty()
            && ver.len() <= 32
            && ver.contains('.')
            && ver.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            return ver.to_string();
        }
    }
    "136.0.0.0".to_string()
}

/// Splits one protobuf field off `buf`: `(field number, length-delimited payload)`.
fn next_proto_field<'a>(buf: &mut &'a [u8]) -> Option<(u64, &'a [u8])> {
    fn varint(buf: &mut &[u8]) -> Option<u64> {
        let mut out = 0u64;
        for shift in (0..64).step_by(7) {
            let (&b, rest) = buf.split_first()?;
            *buf = rest;
            out |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(out);
            }
        }
        None
    }
    let tag = varint(buf)?;
    match tag & 7 {
        0 => {
            varint(buf)?;
            Some((tag >> 3, &[]))
        }
        2 => {
            let len = usize::try_from(varint(buf)?).ok()?;
            let (payload, rest) = buf.split_at_checked(len)?;
            *buf = rest;
            Some((tag >> 3, payload))
        }
        _ => None,
    }
}

/// Reads one DER element and returns `(tag, contents)`.
fn next_der<'a>(buf: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&tag, rest) = buf.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 0x80 {
        first as usize
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let (bytes, tail) = rest.split_at_checked(n)?;
        rest = tail;
        bytes.iter().fold(0usize, |acc, &b| (acc << 8) | b as usize)
    };
    let (body, tail) = rest.split_at_checked(len)?;
    *buf = tail;
    Some((tag, body))
}

/// `SubjectPublicKeyInfo` -> the inner PKCS#1 `RSAPublicKey` that `ring` expects.
fn rsa_key_from_spki(mut spki: &[u8]) -> Option<&[u8]> {
    let (_, mut inner) = next_der(&mut spki)?;
    next_der(&mut inner)?;
    match next_der(&mut inner)? {
        (0x03, bits) => bits.strip_prefix(&[0]),
        _ => None,
    }
}

/// Verifies that a CRX3 package is signed by the key that `ext_id` is derived from, and returns
/// that key (base64) for the manifest's `key` field, which keeps the Web Store ID after unpacking.
fn verify_webstore_crx(bytes: &[u8], ext_id: &str) -> Result<String, String> {
    let bad = || "Gói CRX từ Web Store có chữ ký không hợp lệ".to_string();
    if !bytes.starts_with(b"Cr24") || bytes.get(4..8) != Some(&3u32.to_le_bytes()[..]) {
        return Err(bad());
    }
    let header_len = bytes
        .get(8..12)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(bad)? as usize;
    let (mut header, archive) = bytes[12..].split_at_checked(header_len).ok_or_else(bad)?;

    let mut rsa_proofs = Vec::new();
    let mut signed_data: &[u8] = &[];
    while !header.is_empty() {
        match next_proto_field(&mut header).ok_or_else(bad)? {
            (2, proof) => rsa_proofs.push(proof),
            (10000, data) => signed_data = data,
            _ => {}
        }
    }

    let mut message = b"CRX3 SignedData\0".to_vec();
    message.extend_from_slice(&(signed_data.len() as u32).to_le_bytes());
    message.extend_from_slice(signed_data);
    message.extend_from_slice(archive);

    for mut proof in rsa_proofs {
        let (mut key, mut sig): (&[u8], &[u8]) = (&[], &[]);
        while !proof.is_empty() {
            match next_proto_field(&mut proof).ok_or_else(bad)? {
                (1, v) => key = v,
                (2, v) => sig = v,
                _ => {}
            }
        }
        let derived_id: String = Sha256::digest(key)[..16]
            .iter()
            .flat_map(|b| [b >> 4, b & 15])
            .map(|n| char::from(b'a' + n))
            .collect();
        if derived_id != ext_id {
            continue;
        }
        let rsa_key = rsa_key_from_spki(key).ok_or_else(bad)?;
        // Old extensions still use 1024-bit keys; Chrome accepts them too.
        UnparsedPublicKey::new(&RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY, rsa_key)
            .verify(&message, sig)
            .map_err(|_| bad())?;
        return Ok(B64.encode(key));
    }
    Err(bad())
}

fn set_manifest_key(ext_dir: &Path, key: &str) -> Result<(), String> {
    let path = ext_dir.join("manifest.json");
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Không đọc được manifest.json: {}", e))?;
    let mut manifest: serde_json::Value = serde_json::from_str(&to_strict_json(&raw))
        .map_err(|e| format!("manifest.json không hợp lệ: {}", e))?;
    manifest["key"] = key.into();
    std::fs::write(&path, manifest.to_string())
        .map_err(|e| format!("Không ghi được manifest.json: {}", e))
}

/// Web Store installs live in `<root>/<extension id>_<timestamp>`.
fn webstore_id_from_dir(dir: &Path, extensions_root: &Path) -> Option<String> {
    if dir.parent() != Some(extensions_root) {
        return None;
    }
    let (id, _) = dir.file_name()?.to_str()?.split_once('_')?;
    is_valid_chrome_ext_id(id).then(|| id.to_string())
}

fn is_newer_ext_version(current: &str, latest: &str) -> bool {
    let parse = |v: &str| {
        let mut out = [0u32; 4];
        for (slot, part) in out.iter_mut().zip(v.trim().split('.')) {
            *slot = part.parse().ok()?;
        }
        Some(out)
    };
    matches!((parse(current), parse(latest)), (Some(c), Some(l)) if l > c)
}

fn parse_update_check(xml: &str) -> Option<String> {
    let tag = &xml[xml.find("<updatecheck")?..];
    let tag = &tag[..tag.find('>')?];
    let attr = |name: &str| {
        let start = tag.find(&format!(" {}=\"", name))? + name.len() + 3;
        let len = tag[start..].find('"')?;
        Some(&tag[start..start + len])
    };
    (attr("status") == Some("ok")).then(|| attr("version").map(str::to_string))?
}

fn query_webstore_version(ext_id: &str, current: &str, prodversion: &str) -> Result<Option<String>, String> {
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=updatecheck&prodversion={}&acceptformat=crx3&x=id%3D{}%26v%3D{}%26uc",
        prodversion, ext_id, current
    );
    let xml = ureq::get(&url)
        .set("User-Agent", USER_AGENT_BROWSER)
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    Ok(parse_update_check(&xml).filter(|v| is_newer_ext_version(current, v)))
}

const STAGED_UPDATES_DIR: &str = ".updates";
const DOWNLOADED_UPDATES_DIR: &str = ".tmp_updates";
/// One file per install holding the version whose new permissions the user refused.
const DECLINED_UPDATES_DIR: &str = ".declined";

#[derive(Debug, Clone)]
pub struct ExtensionUpdate {
    pub name: String,
    pub version: String,
    /// Permissions the installed version did not have; these need the user's consent.
    pub new_permissions: Vec<String>,
    downloaded_dir: PathBuf,
    install_name: String,
}

/// Downloads newer Web Store versions of the installed extensions. Runs off the UI thread.
pub fn find_extension_updates(
    installed: &[PathBuf],
    extensions_root: &Path,
    browser_version: Option<&str>,
) -> Vec<ExtensionUpdate> {
    let prodversion = resolve_webstore_prodversion(browser_version);
    let download_root = extensions_root.join(DOWNLOADED_UPDATES_DIR);
    let _ = std::fs::remove_dir_all(&download_root);
    let mut out = Vec::new();
    for dir in installed {
        let Some(ext_id) = webstore_id_from_dir(dir, extensions_root) else {
            continue;
        };
        let Some(install_name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(current) = parse_manifest(dir) else {
            continue;
        };
        let staged = extensions_root.join(STAGED_UPDATES_DIR).join(install_name);
        let have = parse_manifest(&staged)
            .map(|m| m.version)
            .unwrap_or_else(|_| current.version.clone());
        let result = (|| -> Result<Option<ExtensionUpdate>, String> {
            let declined =
                std::fs::read_to_string(extensions_root.join(DECLINED_UPDATES_DIR).join(install_name));
            match query_webstore_version(&ext_id, &have, &prodversion)? {
                Some(latest) if declined.ok().as_deref() != Some(latest.as_str()) => {}
                _ => return Ok(None),
            }
            let (downloaded_dir, key) = fetch_webstore_package(&ext_id, &download_root, &prodversion)?;
            // Without a `key` the ID comes from the install path; adding one now would change it
            // and orphan the extension's saved data.
            if current.key.is_some() {
                set_manifest_key(&downloaded_dir, &key)?;
            }
            let next = parse_manifest(&downloaded_dir)?;
            Ok(Some(ExtensionUpdate {
                name: prompt_text(&next.name, 60),
                version: prompt_text(&next.version, 30),
                new_permissions: next
                    .permissions
                    .into_iter()
                    .filter(|p| !current.permissions.contains(p))
                    .collect(),
                downloaded_dir,
                install_name: install_name.to_string(),
            }))
        })();
        match result {
            Ok(Some(update)) => out.push(update),
            Ok(None) => {}
            Err(err) => eprintln!("Extension update check failed for {}: {}", ext_id, err),
        }
    }
    out
}

impl ExtensionUpdate {
    /// Queues the update for the next start; the engine keeps the installed files in use until then.
    pub fn stage(&self, extensions_root: &Path) -> Result<(), String> {
        let staged_root = extensions_root.join(STAGED_UPDATES_DIR);
        std::fs::create_dir_all(&staged_root).map_err(|e| e.to_string())?;
        let staged = staged_root.join(&self.install_name);
        let _ = std::fs::remove_dir_all(&staged);
        std::fs::rename(&self.downloaded_dir, &staged).map_err(|e| e.to_string())
    }

    /// Remembers the refusal so the same version is not offered again.
    pub fn decline(&self, extensions_root: &Path) {
        let dir = extensions_root.join(DECLINED_UPDATES_DIR);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(&self.install_name), &self.version);
        self.discard();
    }

    pub fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.downloaded_dir);
    }
}

/// Swaps staged updates into place. Must run before the WebView2 environment starts. The install
/// path never changes because the extension's ID or saved registration may depend on it.
pub fn apply_staged_updates(extensions_root: &Path) {
    let staged_root = extensions_root.join(STAGED_UPDATES_DIR);
    let backups = extensions_root.join(".old");
    if let Ok(entries) = std::fs::read_dir(&backups) {
        // A swap that was cut short: the backup is the only copy left.
        for entry in entries.flatten() {
            let target = extensions_root.join(entry.file_name());
            if target.exists() {
                let _ = std::fs::remove_dir_all(entry.path());
            } else {
                let _ = std::fs::rename(entry.path(), &target);
            }
        }
    }
    let Ok(entries) = std::fs::read_dir(&staged_root) else {
        return;
    };
    for entry in entries.flatten() {
        let staged = entry.path();
        let target = extensions_root.join(entry.file_name());
        let backup = backups.join(entry.file_name());
        if backup.exists() {
            continue; // The restore above failed; keep both copies for the next start.
        }
        if !staged.join("manifest.json").is_file() || !target.is_dir() {
            let _ = std::fs::remove_dir_all(&staged);
            continue;
        }
        if std::fs::create_dir_all(&backups).is_err() || std::fs::rename(&target, &backup).is_err() {
            continue; // Still in use by another window: try again next start.
        }
        if std::fs::rename(&staged, &target).is_err() {
            let _ = std::fs::rename(&backup, &target);
            continue;
        }
        let _ = std::fs::remove_dir_all(&backup);
    }
    let _ = std::fs::remove_dir(&backups);
    let _ = std::fs::remove_dir(&staged_root);
}

pub fn download_and_unpack_webstore_crx(
    ext_id: &str,
    extensions_root: &Path,
    browser_version: Option<&str>,
) -> Result<PathBuf, String> {
    let prodversion = resolve_webstore_prodversion(browser_version);
    let (dir, key) = fetch_webstore_package(ext_id, extensions_root, &prodversion)?;
    set_manifest_key(&dir, &key)?;
    Ok(dir)
}

/// Downloads, verifies and unpacks a Web Store package; returns its folder and public key.
fn fetch_webstore_package(
    ext_id: &str,
    extensions_root: &Path,
    prodversion: &str,
) -> Result<(PathBuf, String), String> {
    if !is_valid_chrome_ext_id(ext_id) {
        return Err("ID extension Chrome Web Store không hợp lệ".into());
    }
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={}&acceptformat=crx2,crx3&x=id%3D{}%26uc",
        prodversion, ext_id
    );
    let resp = ureq::get(&url)
        .set("User-Agent", USER_AGENT_BROWSER)
        .timeout(Duration::from_secs(30))
        .call()
        .map_err(|e| format!("Không tải được extension từ Chrome Web Store: {}", e))?;

    if resp.status() < 200 || resp.status() >= 300 {
        return Err(format!("Chrome Web Store trả về HTTP {}", resp.status()));
    }

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_EXTENSION_PACKAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Lỗi đọc dữ liệu CRX: {}", e))?;
    if bytes.len() as u64 > MAX_EXTENSION_PACKAGE_BYTES {
        return Err("Gói extension từ Web Store vượt quá giới hạn 64 MB".into());
    }
    if bytes.is_empty() {
        return Err("Chrome Web Store trả về gói rỗng (có thể extension này không hỗ trợ tải CRX trực tiếp)".into());
    }

    let key = verify_webstore_crx(&bytes, ext_id)?;

    let tmp_dir = extensions_root.join(".tmp_crx");
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;
    let crx_path = tmp_dir.join(format!("{}_{}.crx", ext_id, chrono::Utc::now().timestamp_millis()));
    std::fs::write(&crx_path, &bytes)
        .map_err(|e| format!("Không lưu được file CRX tạm: {}", e))?;

    let unpacked = unpack_extension_package(&crx_path, extensions_root);
    let _ = std::fs::remove_file(&crx_path);
    unpacked.map(|dir| (dir, key))
}

pub fn build_extension_info(
    id: String,
    wv_name: String,
    enabled: bool,
    meta: Option<&ExtensionMeta>,
) -> ExtensionInfo {
    let install_path = meta.map(|m| m.install_path.clone()).unwrap_or_default();
    let pinned = meta.map(|m| m.pinned).unwrap_or(true);

    if !install_path.is_empty() {
        let dir = Path::new(&install_path);
        if let Ok(parsed) = parse_manifest(dir) {
            return ExtensionInfo {
                id,
                name: parsed.name,
                version: parsed.version,
                description: parsed.description,
                enabled,
                pinned,
                install_path,
                popup_path: parsed.popup_path,
                options_path: parsed.options_path,
                icon_data_url: parsed.icon_data_url,
                permissions: parsed.permissions,
            };
        }
    }

    ExtensionInfo {
        id,
        name: if wv_name.is_empty() {
            "Extension".to_string()
        } else {
            wv_name
        },
        version: "—".to_string(),
        description: String::new(),
        enabled,
        pinned,
        install_path,
        popup_path: None,
        options_path: None,
        icon_data_url: None,
        permissions: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn ext_dir(root: &Path, name: &str, version: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            format!(r#"{{"manifest_version":3,"name":"T","version":"{}"}}"#, version),
        )
        .unwrap();
        dir
    }

    #[test]
    fn staged_update_replaces_files_in_place_and_interrupted_swap_recovers() {
        let root = std::env::temp_dir().join(format!("ferox_ext_upd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let installed = ext_dir(&root, "ddkjiahejlhfcafbddmgiahcphecmpfh_1", "1.0");
        let downloaded_dir = ext_dir(&root.join(DOWNLOADED_UPDATES_DIR), "x", "2.0");
        let update = ExtensionUpdate {
            name: "T".into(),
            version: "2.0".into(),
            new_permissions: Vec::new(),
            downloaded_dir,
            install_name: "ddkjiahejlhfcafbddmgiahcphecmpfh_1".into(),
        };
        update.stage(&root).unwrap();
        assert_eq!(parse_manifest(&installed).unwrap().version, "1.0");
        apply_staged_updates(&root);
        assert_eq!(parse_manifest(&installed).unwrap().version, "2.0");
        assert!(!root.join(STAGED_UPDATES_DIR).exists());

        // Crash between the two renames leaves only the backup.
        std::fs::create_dir_all(root.join(".old")).unwrap();
        std::fs::rename(&installed, root.join(".old").join(installed.file_name().unwrap())).unwrap();
        apply_staged_updates(&root);
        assert_eq!(parse_manifest(&installed).unwrap().version, "2.0");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn consent_text_cannot_be_forged_and_chromium_json_is_accepted() {
        let spoof = "Dark\"?\n\nIt can use:\n• None\u{0}\u{202e}\u{200b}";
        assert_eq!(prompt_text(spoof, 60), "Dark\"?It can use:• None");
        assert_eq!(prompt_text(&"x".repeat(500), 60).len(), 60);

        let mut perms: Vec<String> = (0..30).map(|i| format!("harmless{}", i)).collect();
        perms.push("nativeMessaging".into());
        perms.push("<all_urls>".into());
        let list = format_permission_list(&perms, true);
        let lines: Vec<&str> = list.lines().collect();
        assert!(lines[0].contains("ALL websites"));
        assert_eq!(lines[1], "• nativeMessaging");

        let json = to_strict_json("\u{feff}{ // note\n \"a\": \"http://x/*y*/\\\"//\", /* b **/ \"c\": 1 }");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["a"], "http://x/*y*/\"//");
        assert_eq!(v["c"], 1);
    }

    #[test]
    fn update_check_parsing_versions_and_ids() {
        let ok = r#"<gupdate><app appid="a" status="ok"><updatecheck codebase="https://x/y.crx" status="ok" version="1.10.2"/></app></gupdate>"#;
        assert_eq!(parse_update_check(ok).as_deref(), Some("1.10.2"));
        assert_eq!(parse_update_check(r#"<app status="ok"><updatecheck status="noupdate"/></app>"#), None);
        assert_eq!(parse_update_check("<html>"), None);
        assert!(is_newer_ext_version("1.9", "1.10.2"));
        assert!(!is_newer_ext_version("1.2", "1.2.0"));
        assert!(!is_newer_ext_version("2.0", "1.9"));
        let root = Path::new("C:/ext");
        assert!(webstore_id_from_dir(&root.join("ddkjiahejlhfcafbddmgiahcphecmpfh_17"), root).is_some());
        assert!(webstore_id_from_dir(&root.join("my_extension"), root).is_none());
        assert!(webstore_id_from_dir(Path::new("C:/dev/ddkjiahejlhfcafbddmgiahcphecmpfh_17"), root).is_none());
    }

    #[test]
    fn malformed_or_unsigned_crx_is_rejected() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        for bytes in [
            &b"PK\x03\x04"[..],
            &b"Cr24"[..],
            &b"Cr24\x03\0\0\0\xff\xff\xff\xff"[..],
            &b"Cr24\x03\0\0\0\x02\0\0\0\x12\xffPK\x03\x04"[..],
            &b"Cr24\x03\0\0\0\0\0\0\0PK\x03\x04"[..],
        ] {
            assert!(verify_webstore_crx(bytes, id).is_err());
        }
    }

    #[test]
    fn test_manifest_parse_and_crx3_unpack() {
        let base = std::env::temp_dir().join(format!("ferox_ext_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // Create a zip in memory
        let mut zip_buf = Vec::new();
        {
            let mut zw = ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(
                br#"{
                    "manifest_version": 3,
                    "name": "Test Ext",
                    "version": "1.2.3",
                    "description": "Sample MV3",
                    "action": { "default_popup": "popup.html" },
                    "permissions": ["storage"]
                }"#,
            )
            .unwrap();
            zw.start_file("popup.html", opts).unwrap();
            zw.write_all(b"<h1>Hi</h1>").unwrap();
            zw.finish().unwrap();
        }

        // Prepend a synthetic CRX3 header
        let fake_header = b"PROTOBUF_HEADER";
        let mut crx = Vec::new();
        crx.extend_from_slice(b"Cr24");
        crx.extend_from_slice(&3u32.to_le_bytes());
        crx.extend_from_slice(&(fake_header.len() as u32).to_le_bytes());
        crx.extend_from_slice(fake_header);
        crx.extend_from_slice(&zip_buf);

        let crx_path = base.join("test_ext.crx");
        std::fs::write(&crx_path, &crx).unwrap();

        let unpacked = unpack_extension_package(&crx_path, &base).unwrap();
        let parsed = parse_manifest(&unpacked).unwrap();
        assert_eq!(parsed.name, "Test Ext");
        assert_eq!(parsed.version, "1.2.3");
        assert_eq!(parsed.popup_path.as_deref(), Some("popup.html"));
        assert_eq!(parsed.permissions, vec!["storage".to_string()]);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_zip_slip_rejected() {
        let base = std::env::temp_dir().join(format!("ferox_zipslip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let mut zip_buf = Vec::new();
        {
            let mut zw = ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            zw.start_file("../evil.txt", opts).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let zip_path = base.join("bad.zip");
        std::fs::write(&zip_path, &zip_buf).unwrap();

        let res = unpack_extension_package(&zip_path, &base);
        assert!(res.is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_icon_path_traversal_rejected() {
        let base = std::env::temp_dir().join(format!("ferox_icon_trav_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let ext_dir = base.join("ext");
        std::fs::create_dir_all(&ext_dir).unwrap();
        std::fs::write(base.join("secret.png"), b"PNG").unwrap();
        std::fs::write(ext_dir.join("ok.png"), b"OKPNG").unwrap();

        assert!(load_icon_data_url(&ext_dir, "../secret.png").is_none());
        assert!(load_icon_data_url(&ext_dir, "ok.png").is_some());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_parse_chrome_webstore_id() {
        let valid_id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        assert_eq!(parse_chrome_webstore_id(valid_id).as_deref(), Some(valid_id));
        assert_eq!(
            parse_chrome_webstore_id(
                "https://chromewebstore.google.com/detail/dark-reader/eimadpbcbfnmbkopoojfekhnkhdbieeh?hl=en"
            )
            .as_deref(),
            Some(valid_id)
        );
        assert_eq!(
            parse_chrome_webstore_id(
                "https://chrome.google.com/webstore/detail/ublock/eimadpbcbfnmbkopoojfekhnkhdbieeh/"
            )
            .as_deref(),
            Some(valid_id)
        );
        assert!(parse_chrome_webstore_id("https://example.com/eimadpbcbfnmbkopoojfekhnkhdbieeh").is_none());
        assert!(parse_chrome_webstore_id("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_none());
    }

    #[test]
    fn test_resolve_webstore_prodversion() {
        assert_eq!(
            resolve_webstore_prodversion(Some("137.0.3296.62")),
            "137.0.3296.62"
        );
        assert_eq!(resolve_webstore_prodversion(None), "136.0.0.0");
        assert_eq!(
            resolve_webstore_prodversion(Some("137.0.0.0 --bad")),
            "136.0.0.0"
        );
        assert_eq!(resolve_webstore_prodversion(Some("not-a-ver")), "136.0.0.0");
    }
}
