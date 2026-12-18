use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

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

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
        w[i] = u32::from_be_bytes(*chunk);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;

    for (&k, &wi) in SHA256_K.iter().zip(w.iter()) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(k)
            .wrapping_add(wi);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

/// Computes the lowercase hexadecimal SHA-256 digest according to FIPS 180-4.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let (blocks, rem) = data.as_chunks::<64>();
    for block in blocks {
        sha256_compress(&mut state, block);
    }

    let mut tail = [0u8; 128];
    let rem_len = rem.len();
    tail[..rem_len].copy_from_slice(rem);
    tail[rem_len] = 0x80;

    let total_blocks_len = if rem_len + 1 + 8 <= 64 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    tail[total_blocks_len - 8..total_blocks_len].copy_from_slice(&bit_len.to_be_bytes());

    for block in tail[..total_blocks_len].as_chunks::<64>().0 {
        sha256_compress(&mut state, block);
    }

    let mut out = String::with_capacity(64);
    for word in state {
        let _ = write!(out, "{:08x}", word);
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
