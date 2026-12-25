use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ring::signature::{UnparsedPublicKey, ED25519};
use sha2::{Digest, Sha256};
use url::Url;

use crate::util::USER_AGENT_BROWSER;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/bbnahihi/ferox-browser/releases/latest";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;
const ALLOWED_UPDATE_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];
/// Public half of the release key. Updates without a matching `SHA256SUMS.txt.sig` are refused;
/// `scripts/sign_release.mjs` creates that file and holds the key rotation steps.
const RELEASE_ED25519_PUBKEY_HEX: &str =
    "bd47c8b90e0440e5d3790b780f6c1fee30ae55ae845a8f79cd137c2152c9416a";

#[derive(Debug, Clone)]
pub struct VerifiedInstaller {
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpdateReleaseInfo {
    pub latest_version: String,
    pub tag_name: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub checksums_url: Option<String>,
    #[serde(default)]
    pub signature_url: Option<String>,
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

/// Parses standard `sha256sum` output (`<64-hex>  <filename>` or `<64-hex> *<filename>`)
/// and returns the matching lowercase 64-character hex digest for `filename`.
fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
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
fn is_newer_version(current: &str, latest: &str) -> bool {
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

fn is_allowed_update_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    ALLOWED_UPDATE_HOSTS
        .iter()
        .any(|&h| lower == h || lower.ends_with(&format!(".{}", h)))
}

fn fetch_allowed_https(raw_url: &str, timeout: Duration) -> Result<ureq::Response, String> {
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(timeout).build();
    let mut current = raw_url.trim().to_string();
    for _ in 0..8 {
        if !is_allowed_update_url(&current) {
            return Err(format!("Blocked untrusted update URL: {}", current));
        }
        let resp = agent
            .get(&current)
            .set("User-Agent", USER_AGENT_BROWSER)
            .call()
            .map_err(|e| format!("Update HTTP request failed: {}", e))?;
        if matches!(resp.status(), 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .header("location")
                .ok_or_else(|| "Redirect missing Location header".to_string())?;
            let next = Url::parse(&current)
                .and_then(|base| base.join(loc))
                .map_err(|e| format!("Invalid redirect URL: {}", e))?;
            current = next.to_string();
            continue;
        }
        return Ok(resp);
    }
    Err("Too many redirects while fetching update asset".to_string())
}

fn decode_hex_bytes(hex_str: &str) -> Option<Vec<u8>> {
    let clean: String = hex_str.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.as_bytes().as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

pub fn verify_ed25519_signature(
    message: &[u8],
    sig_bytes: &[u8],
    pubkey_hex: &str,
) -> Result<(), String> {
    let pubkey = decode_hex_bytes(pubkey_hex)
        .filter(|b| b.len() == 32)
        .ok_or_else(|| "Invalid pinned Ed25519 public key".to_string())?;
    let sig_raw: Vec<u8> = if sig_bytes.len() == 64 {
        sig_bytes.to_vec()
    } else if let Ok(txt) = std::str::from_utf8(sig_bytes) {
        let trimmed = txt.trim();
        if let Some(hex) = decode_hex_bytes(trimmed).filter(|b| b.len() == 64) {
            hex
        } else {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(trimmed)
                .ok()
                .filter(|b| b.len() == 64)
                .ok_or_else(|| "Invalid Ed25519 signature encoding".to_string())?
        }
    } else {
        return Err("Invalid Ed25519 signature length".to_string());
    };
    UnparsedPublicKey::new(&ED25519, &pubkey)
        .verify(message, &sig_raw)
        .map_err(|_| "Ed25519 signature verification failed for SHA256SUMS.txt".to_string())
}

/// Queries the latest GitHub release for Ferox Browser and evaluates whether an update is available.
pub fn check_latest_release(_current_version: &str) -> Result<UpdateReleaseInfo, String> {
    let resp = ureq::get(GITHUB_LATEST_RELEASE_URL)
        .set("User-Agent", USER_AGENT_BROWSER)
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

    let setup_asset = select_setup_asset(&release.assets);
    let checksums_url = release
        .assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case("sha256sums.txt")
                && is_allowed_update_url(&a.browser_download_url)
        })
        .map(|a| a.browser_download_url.clone());
    let signature_url = release
        .assets
        .iter()
        .find(|a| {
            a.name.eq_ignore_ascii_case("sha256sums.txt.sig")
                && is_allowed_update_url(&a.browser_download_url)
        })
        .map(|a| a.browser_download_url.clone());

    let asset_name = setup_asset.map(|a| a.name.clone());
    let download_url = setup_asset
        .map(|a| a.browser_download_url.clone())
        .filter(|u| is_allowed_update_url(u));
    let update_available = is_newer_version(_current_version, &tag_name);

    Ok(UpdateReleaseInfo {
        latest_version,
        tag_name,
        asset_name,
        download_url,
        checksums_url,
        signature_url,
        release_notes: release.body.unwrap_or_default(),
        published_at: release.published_at.unwrap_or_default(),
        update_available,
    })
}

fn select_setup_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    assets.iter().find(|asset| {
        let lower = asset.name.to_ascii_lowercase();
        lower.ends_with(".exe")
            && lower.contains("setup")
            && !asset.browser_download_url.is_empty()
    })
}

/// The signature covers file names but not the release tag, so an old signed installer re-published
/// under a newer tag (a downgrade) is caught here.
fn installer_matches_version(asset_name: &str, version: &str) -> bool {
    !version.is_empty()
        && asset_name
            .to_ascii_lowercase()
            .contains(&format!("-{}-", version.to_ascii_lowercase()))
}

fn sanitize_version_component(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "latest".to_string()
    } else {
        cleaned
    }
}

fn hash_file_streaming_sha256(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("Failed to open installer for verification: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read installer for verification: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{:02x}", b);
    }
    Ok(out)
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), String> {
    let actual_hash = hash_file_streaming_sha256(path)?;
    if !actual_hash.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(format!(
            "Installer SHA-256 verification failed on disk: expected {}, got {}",
            expected_hex, actual_hash
        ));
    }
    Ok(())
}

/// Downloads the verified Inno Setup installer into the private `updates_dir` using streaming
/// SHA-256 verification against `SHA256SUMS.txt` (plus Ed25519 signature check when pinned).
pub fn download_and_verify_installer(
    info: &UpdateReleaseInfo,
    updates_dir: &Path,
) -> Result<VerifiedInstaller, String> {
    let download_url = info
        .download_url
        .as_deref()
        .filter(|u| is_allowed_update_url(u))
        .ok_or_else(|| "No trusted HTTPS setup installer download URL found in release".to_string())?;
    let checksums_url = info
        .checksums_url
        .as_deref()
        .filter(|u| is_allowed_update_url(u))
        .ok_or_else(|| "Release is missing trusted SHA256SUMS.txt checksums asset".to_string())?;

    let sums_resp = fetch_allowed_https(checksums_url, Duration::from_secs(15))?;
    let sums_text = sums_resp
        .into_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {}", e))?;

    let sig_url = info
        .signature_url
        .as_deref()
        .filter(|u| is_allowed_update_url(u))
        .ok_or_else(|| "Release is missing required SHA256SUMS.txt.sig signature".to_string())?;
    let mut sig_bytes = Vec::new();
    fetch_allowed_https(sig_url, Duration::from_secs(15))?
        .into_reader()
        .take(512)
        .read_to_end(&mut sig_bytes)
        .map_err(|e| format!("Failed to read SHA256SUMS.txt.sig: {}", e))?;
    verify_ed25519_signature(sums_text.as_bytes(), &sig_bytes, RELEASE_ED25519_PUBKEY_HEX)?;

    let asset_name = info
        .asset_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| download_url.rsplit('/').next())
        .unwrap_or("FeroxBrowser-Setup.exe");

    if !installer_matches_version(asset_name, &info.latest_version) {
        return Err(format!(
            "Installer '{}' does not belong to version {}",
            asset_name, info.latest_version
        ));
    }

    let expected_hash = parse_sha256sums(&sums_text, asset_name)
        .ok_or_else(|| format!("Checksum entry missing for '{}' in SHA256SUMS.txt", asset_name))?;

    std::fs::create_dir_all(updates_dir)
        .map_err(|e| format!("Failed to create updates directory {:?}: {}", updates_dir, e))?;

    let safe_ver = sanitize_version_component(&info.latest_version);
    let tmp_path = updates_dir.join(format!("FeroxBrowser-Setup-{}.tmp", safe_ver));
    let dest_path = updates_dir.join(format!("FeroxBrowser-Setup-{}.exe", safe_ver));

    let resp = fetch_allowed_https(download_url, Duration::from_secs(120))?;
    let mut reader = resp.into_reader().take(MAX_INSTALLER_BYTES + 1);
    let mut tmp_file = std::fs::File::create(&tmp_path)
        .map_err(|e| format!("Failed to create temp installer {:?}: {}", tmp_path, e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_bytes: u64 = 0;

    let stream_res: Result<(), String> = (|| {
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Failed to read installer stream: {}", e))?;
            if n == 0 {
                break;
            }
            total_bytes += n as u64;
            if total_bytes > MAX_INSTALLER_BYTES {
                return Err("Downloaded installer exceeds 256 MB limit".to_string());
            }
            hasher.update(&buf[..n]);
            tmp_file
                .write_all(&buf[..n])
                .map_err(|e| format!("Failed to write installer chunk: {}", e))?;
        }
        tmp_file
            .sync_all()
            .map_err(|e| format!("Failed to flush installer to disk: {}", e))?;
        Ok(())
    })();
    drop(tmp_file);
    if let Err(err) = stream_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    if total_bytes == 0 {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("Downloaded installer is empty".to_string());
    }

    let digest = hasher.finalize();
    let mut actual_hash = String::with_capacity(64);
    for b in digest {
        let _ = write!(actual_hash, "{:02x}", b);
    }
    if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "Installer SHA-256 mismatch: expected {}, got {}",
            expected_hash, actual_hash
        ));
    }

    if let Ok(entries) = std::fs::read_dir(updates_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != tmp_path
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    let _ = std::fs::remove_file(&dest_path);
    std::fs::rename(&tmp_path, &dest_path)
        .map_err(|e| format!("Failed to move verified installer to {:?}: {}", dest_path, e))?;

    Ok(VerifiedInstaller {
        version: info.latest_version.clone(),
        path: dest_path,
        sha256: expected_hash,
    })
}

/// Re-verifies the on-disk SHA-256 digest and spawns the Inno Setup installer silently (`/VERYSILENT`).
pub fn launch_silent_installer(
    path: &Path,
    expected_sha256: &str,
    relaunch: bool,
) -> Result<(), String> {
    verify_file_sha256(path, expected_sha256)?;
    let mut cmd = Command::new(path);
    cmd.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CLOSEAPPLICATIONS",
    ]);
    if relaunch {
        cmd.arg("/relaunch=1");
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch update installer: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::sha256_hex;

    #[test]
    fn allowed_update_url_and_ed25519_verification() {
        assert!(is_allowed_update_url("https://github.com/bbnahihi/ferox-browser/releases/download/v1.2.0/setup.exe"));
        assert!(is_allowed_update_url("https://objects.githubusercontent.com/github-production-release-asset/foo"));
        assert!(!is_allowed_update_url("http://github.com/bbnahihi/ferox-browser/releases/download/v1.2.0/setup.exe"));
        assert!(!is_allowed_update_url("https://evil.example.com/setup.exe"));
        assert!(!is_allowed_update_url("https://github.com.evil.com/setup.exe"));

        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        use ring::signature::KeyPair;
        let pub_hex: String = kp.public_key().as_ref().iter().map(|b| format!("{:02x}", b)).collect();
        let msg = b"abc  FeroxBrowser-Setup-1.2.0.exe\n";
        let sig = kp.sign(msg);
        assert!(verify_ed25519_signature(msg, sig.as_ref(), &pub_hex).is_ok());
        assert!(verify_ed25519_signature(b"tampered", sig.as_ref(), &pub_hex).is_err());
        assert!(verify_ed25519_signature(msg, sig.as_ref(), RELEASE_ED25519_PUBKEY_HEX).is_err());
        assert_eq!(decode_hex_bytes(RELEASE_ED25519_PUBKEY_HEX).map(|k| k.len()), Some(32));

        assert!(installer_matches_version("FeroxBrowser-Setup-1.4.0-windows-x64.exe", "1.4.0"));
        assert!(!installer_matches_version("FeroxBrowser-Setup-1.3.1-windows-x64.exe", "1.4.0"));
        assert!(!installer_matches_version("FeroxBrowser-Setup-1.3.1-windows-x64.exe", ""));
    }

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

    #[test]
    fn select_setup_asset_rejects_non_setup_exe_and_verify_detects_tamper() {
        let assets = vec![GitHubAsset {
            name: "FeroxBrowser-Portable.exe".to_string(),
            browser_download_url: "https://example.com/portable.exe".to_string(),
        }];
        assert!(select_setup_asset(&assets).is_none());

        let setup_assets = vec![
            GitHubAsset {
                name: "FeroxBrowser-Portable.exe".to_string(),
                browser_download_url: "https://example.com/portable.exe".to_string(),
            },
            GitHubAsset {
                name: "FeroxBrowser-Setup-1.0.1-windows-x64.exe".to_string(),
                browser_download_url: "https://example.com/setup.exe".to_string(),
            },
        ];
        assert_eq!(
            select_setup_asset(&setup_assets).map(|a| a.name.as_str()),
            Some("FeroxBrowser-Setup-1.0.1-windows-x64.exe")
        );

        let dir = std::env::temp_dir().join(format!("ferox_upd_verify_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("setup.exe");
        std::fs::write(&file, b"abc").unwrap();
        let abc_hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_file_sha256(&file, abc_hash).is_ok());

        std::fs::write(&file, b"tampered").unwrap();
        assert!(verify_file_sha256(&file, abc_hash).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
