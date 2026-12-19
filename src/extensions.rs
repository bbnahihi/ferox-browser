use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::Deserialize;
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

fn parse_manifest(ext_dir: &Path) -> Result<ParsedManifest, String> {
    let manifest_path = ext_dir.join("manifest.json");
    let raw_str = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Không đọc được manifest.json: {}", e))?;
    let raw: RawManifest = serde_json::from_str(&raw_str)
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

    Ok(ParsedManifest {
        name,
        version: raw.version.unwrap_or_else(|| "1.0.0".to_string()),
        description,
        popup_path,
        options_path,
        icon_data_url,
        permissions,
    })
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

pub fn download_and_unpack_webstore_crx(
    ext_id: &str,
    extensions_root: &Path,
    browser_version: Option<&str>,
) -> Result<PathBuf, String> {
    if !is_valid_chrome_ext_id(ext_id) {
        return Err("ID extension Chrome Web Store không hợp lệ".into());
    }
    let prodversion = resolve_webstore_prodversion(browser_version);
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

    let tmp_dir = extensions_root.join(".tmp_crx");
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;
    let crx_path = tmp_dir.join(format!("{}_{}.crx", ext_id, chrono::Utc::now().timestamp_millis()));
    std::fs::write(&crx_path, &bytes)
        .map_err(|e| format!("Không lưu được file CRX tạm: {}", e))?;

    let unpacked = unpack_extension_package(&crx_path, extensions_root);
    let _ = std::fs::remove_file(&crx_path);
    unpacked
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
