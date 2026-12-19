use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};
use url::Url;

pub const VIRTUAL_HOST: &str = "ferox.app";
pub const DEFAULT_WORKSPACE_ID: &str = "default";
pub const DEFAULT_WORKSPACE_COLOR: &str = "#3b82f6";
pub const DEFAULT_BOOKMARK_FOLDER: &str = "Thanh dấu trang";
pub const OTHER_BOOKMARKS_FOLDER: &str = "Dấu trang khác";
pub const PERMISSION_KINDS: [&str; 5] = [
    "camera",
    "microphone",
    "geolocation",
    "notifications",
    "clipboard_read",
];
pub const MAIN_WINDOW_CLASS: &str = "FeroxBrowserMainWindow";
pub const MAIN_WINDOW_CLASS_DEV: &str = "FeroxBrowserMainWindowDev";
pub const USER_AGENT_BROWSER: &str = concat!(
    "FeroxBrowser/",
    env!("CARGO_PKG_VERSION"),
    " (Windows NT 10.0; Win64; x64)"
);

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

pub fn is_http_url(url: &str) -> bool {
    let bytes = url.as_bytes();
    (bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://"))
        || (bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://"))
}

pub fn is_virtual_host_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    rest == VIRTUAL_HOST
        || rest
            .strip_prefix(VIRTUAL_HOST)
            .is_some_and(|after| after.starts_with('/'))
}

pub fn is_allowed_tab_virtual_host_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some(after_host) = rest.strip_prefix(VIRTUAL_HOST) else {
        return false;
    };
    let path = after_host.split(['?', '#']).next().unwrap_or("");
    matches!(
        path,
        "/newtab.html"
            | "/adblock.html"
            | "/extensions.html"
            | "/history.html"
            | "/bookmarks.html"
            | "/downloads.html"
            | "/passwords.html"
            | "/settings.html"
            | "/blocked.html"
            | "/error.html"
    )
}

pub fn is_internal_scheme_url(url: &str) -> bool {
    url.starts_with("ferox://")
        || is_virtual_host_url(url)
        || url.starts_with("chrome-extension://")
        || url.starts_with("about:")
}

static WRITE_ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);

fn is_retryable_rename_err(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

pub fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = WRITE_ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut tmp_os = OsString::from(dest.as_os_str());
    tmp_os.push(format!(".{}.{}.tmp", std::process::id(), seq));
    let tmp = Path::new(&tmp_os);
    if let Err(e) = std::fs::write(tmp, bytes) {
        let _ = std::fs::remove_file(tmp);
        return Err(e);
    }
    let delays_ms = [15u64, 30, 60, 100, 150];
    let mut last_err = None;
    for attempt in 0..=delays_ms.len() {
        match std::fs::rename(tmp, dest) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if attempt < delays_ms.len() && is_retryable_rename_err(&e) {
                    last_err = Some(e);
                    std::thread::sleep(Duration::from_millis(delays_ms[attempt]));
                    continue;
                }
                let _ = std::fs::remove_file(tmp);
                return Err(e);
            }
        }
    }
    let _ = std::fs::remove_file(tmp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("atomic rename failed")))
}

/// Computes the lowercase hexadecimal SHA-256 digest according to FIPS 180-4.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{:02x}", b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_overwrites_cleanly_without_leftover_tmp() {
        let dir = std::env::temp_dir().join(format!("ferox_atomic_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let target = dir.join("state.json");

        write_atomic(&target, b"first").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        write_atomic(&target, b"second").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
