use std::fmt::Write as _;
use std::io::Read as _;
use std::path::PathBuf;
use std::time::Duration;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/bbnahihi/ferox-browser/releases/latest";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpdateReleaseInfo {
    pub latest_version: String,
    pub tag_name: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub checksums_url: Option<String>,
    pub release_notes: String,
    pub published_at: String,
    pub update_available: bool,
}

#[derive(Debug, serde::Deserialize)]
struct GitHubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, serde::Deserialize)]
struct GitHubAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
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

/// Parses standard `sha256sum` output (`<64-hex>  <filename>` or `<64-hex> *<filename>`)
/// and returns the matching lowercase 64-character hex digest for `filename`.
pub fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    if target.is_empty() {
        return None;
    }
    let target_base = target.rsplit(['/', '\\']).next().unwrap_or(target);

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash_part, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        if hash_part.len() != 64 || !hash_part.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let entry_raw = rest.trim().trim_start_matches('*').trim_matches('"').trim();
        if entry_raw.is_empty() {
            continue;
        }
        let entry_base = entry_raw.rsplit(['/', '\\']).next().unwrap_or(entry_raw);
        if entry_raw.eq_ignore_ascii_case(target) || entry_base.eq_ignore_ascii_case(target_base) {
            return Some(hash_part.to_ascii_lowercase());
        }
    }
    None
}

fn parse_semver(raw: &str) -> Option<((u64, u64, u64), bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, is_prerelease) = match without_build.split_once('-') {
        Some((c, p)) => (c, !p.is_empty()),
        None => (without_build, false),
    };
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = match parts.next() {
        Some(part) => part.parse().ok()?,
        None => 0,
    };
    let patch: u64 = match parts.next() {
        Some(part) => part.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(((major, minor, patch), is_prerelease))
}

/// Returns `true` if `latest` represents a newer semver version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cur_core, cur_pre)), Some((lat_core, lat_pre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    if lat_core != cur_core {
        return lat_core > cur_core;
    }
    cur_pre && !lat_pre
}

/// Queries the latest GitHub release for Ferox Browser and evaluates whether an update is available.
pub fn check_latest_release(current_version: &str) -> Result<UpdateReleaseInfo, String> {
    let user_agent = format!("FeroxBrowser/{}", current_version.trim());
    let resp = ureq::get(GITHUB_LATEST_RELEASE_URL)
        .set("User-Agent", &user_agent)
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(12))
        .call()
        .map_err(|e| format!("Failed to check for updates: {}", e))?;

    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read update response: {}", e))?;
    let release: GitHubRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Failed to parse GitHub release JSON: {}", e))?;

    let tag_name = release.tag_name.trim().to_string();
    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();

    let mut setup_asset: Option<&GitHubAsset> = None;
    let mut fallback_exe: Option<&GitHubAsset> = None;
    let mut checksums_url: Option<String> = None;

    for asset in &release.assets {
        let lower = asset.name.to_ascii_lowercase();
        if lower == "sha256sums.txt" && !asset.browser_download_url.is_empty() {
            checksums_url = Some(asset.browser_download_url.clone());
            continue;
        }
        if lower.ends_with(".exe") && !asset.browser_download_url.is_empty() {
            if lower.contains("setup") && setup_asset.is_none() {
                setup_asset = Some(asset);
            } else if fallback_exe.is_none() {
                fallback_exe = Some(asset);
            }
        }
    }

    let chosen_asset = setup_asset.or(fallback_exe);
    let asset_name = chosen_asset.map(|a| a.name.clone());
    let download_url = chosen_asset.map(|a| a.browser_download_url.clone());
    let update_available = is_newer_version(current_version, &tag_name);

    Ok(UpdateReleaseInfo {
        latest_version,
        tag_name,
        asset_name,
        download_url,
        checksums_url,
        release_notes: release.body.unwrap_or_default(),
        published_at: release.published_at.unwrap_or_default(),
        update_available,
    })
}

/// Downloads the installer asset to `%TEMP%\FeroxBrowser-Update.exe` and verifies its SHA-256
/// digest against `SHA256SUMS.txt` when `checksums_url` is present.
pub fn download_and_verify_installer(info: &UpdateReleaseInfo) -> Result<PathBuf, String> {
    let download_url = info
        .download_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| "No installer download URL found in release".to_string())?;

    let resp = ureq::get(download_url)
        .set("User-Agent", "FeroxBrowser-Updater")
        .timeout(Duration::from_secs(120))
        .call()
        .map_err(|e| format!("Failed to download installer: {}", e))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_INSTALLER_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read installer stream: {}", e))?;

    if bytes.is_empty() {
        return Err("Downloaded installer is empty".to_string());
    }

    let dest_path = std::env::temp_dir().join("FeroxBrowser-Update.exe");
    std::fs::write(&dest_path, &bytes)
        .map_err(|e| format!("Failed to write installer to {:?}: {}", dest_path, e))?;

    if let Some(checksums_url) = info.checksums_url.as_deref().filter(|u| !u.trim().is_empty()) {
        let sums_resp = match ureq::get(checksums_url)
            .set("User-Agent", "FeroxBrowser-Updater")
            .timeout(Duration::from_secs(15))
            .call()
        {
            Ok(r) => r,
            Err(e) => {
                let _ = std::fs::remove_file(&dest_path);
                return Err(format!("Failed to download SHA256SUMS.txt: {}", e));
            }
        };

        let sums_text = match sums_resp.into_string() {
            Ok(t) => t,
            Err(e) => {
                let _ = std::fs::remove_file(&dest_path);
                return Err(format!("Failed to read SHA256SUMS.txt: {}", e));
            }
        };

        let asset_name = info
            .asset_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| download_url.rsplit('/').next())
            .unwrap_or("FeroxBrowser-Setup.exe");

        let Some(expected_hash) = parse_sha256sums(&sums_text, asset_name) else {
            let _ = std::fs::remove_file(&dest_path);
            return Err(format!(
                "Checksum entry missing for '{}' in SHA256SUMS.txt",
                asset_name
            ));
        };

        let actual_hash = sha256_hex(&bytes);
        if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
            let _ = std::fs::remove_file(&dest_path);
            return Err(format!(
                "Installer SHA-256 mismatch: expected {}, got {}",
                expected_hash, actual_hash
            ));
        }
    }

    Ok(dest_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parse_sha256sums_handles_standard_and_binary_formats() {
        let sums = "\
# Release checksums
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  FeroxBrowser-Setup-1.1.0.exe
ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789 *dist/FeroxBrowser-Portable.zip
";
        assert_eq!(
            parse_sha256sums(sums, "feroxbrowser-setup-1.1.0.exe").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            parse_sha256sums(sums, "FeroxBrowser-Portable.zip").as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
        assert_eq!(parse_sha256sums(sums, "missing.exe"), None);
    }

    #[test]
    fn is_newer_version_compares_semver_cleanly() {
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("v1.0.0", "1.0.1"));
        assert!(is_newer_version("1.1.0-rc.1", "v1.1.0"));
        assert!(is_newer_version("1.0.0+build1", "1.0.1-beta.1"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.2.0", "1.1.9"));
        assert!(!is_newer_version("1.1.0", "1.1.0-rc.1"));
        assert!(!is_newer_version("invalid", "1.0.0"));
    }
}
