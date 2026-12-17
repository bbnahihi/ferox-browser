use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::util::{sha256_hex, write_atomic, USER_AGENT_BROWSER};

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/bbnahihi/ferox-browser/releases/latest";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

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
            a.name.eq_ignore_ascii_case("sha256sums.txt") && !a.browser_download_url.is_empty()
        })
        .map(|a| a.browser_download_url.clone());

    let asset_name = setup_asset.map(|a| a.name.clone());
    let download_url = setup_asset.map(|a| a.browser_download_url.clone());
    let update_available = is_newer_version(_current_version, &tag_name);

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

fn select_setup_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    assets.iter().find(|asset| {
        let lower = asset.name.to_ascii_lowercase();
        lower.ends_with(".exe")
            && lower.contains("setup")
            && !asset.browser_download_url.is_empty()
    })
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

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Failed to read installer for verification: {}", e))?;
    let actual_hash = sha256_hex(&bytes);
    if !actual_hash.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(format!(
            "Installer SHA-256 verification failed on disk: expected {}, got {}",
            expected_hex, actual_hash
        ));
    }
    Ok(())
}

/// Downloads the verified Inno Setup installer into the private `updates_dir` and checks its
/// SHA-256 digest against `SHA256SUMS.txt`.
pub fn download_and_verify_installer(
    info: &UpdateReleaseInfo,
    updates_dir: &Path,
) -> Result<VerifiedInstaller, String> {
    let download_url = info
        .download_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| "No setup installer download URL found in release".to_string())?;
    let checksums_url = info
        .checksums_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| "Release is missing SHA256SUMS.txt checksums asset".to_string())?;

    let resp = ureq::get(download_url)
        .set("User-Agent", USER_AGENT_BROWSER)
        .timeout(Duration::from_secs(120))
        .call()
        .map_err(|e| format!("Failed to download installer: {}", e))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_INSTALLER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read installer stream: {}", e))?;

    if bytes.is_empty() {
        return Err("Downloaded installer is empty".to_string());
    }
    if bytes.len() as u64 > MAX_INSTALLER_BYTES {
        return Err("Downloaded installer exceeds 256 MB limit".to_string());
    }

    let sums_resp = ureq::get(checksums_url)
        .set("User-Agent", USER_AGENT_BROWSER)
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| format!("Failed to download SHA256SUMS.txt: {}", e))?;

    let sums_text = sums_resp
        .into_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {}", e))?;

    let asset_name = info
        .asset_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| download_url.rsplit('/').next())
        .unwrap_or("FeroxBrowser-Setup.exe");

    let expected_hash = parse_sha256sums(&sums_text, asset_name)
        .ok_or_else(|| format!("Checksum entry missing for '{}' in SHA256SUMS.txt", asset_name))?;

    let actual_hash = sha256_hex(&bytes);
    if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        return Err(format!(
            "Installer SHA-256 mismatch: expected {}, got {}",
            expected_hash, actual_hash
        ));
    }

    std::fs::create_dir_all(updates_dir)
        .map_err(|e| format!("Failed to create updates directory {:?}: {}", updates_dir, e))?;
    if let Ok(entries) = std::fs::read_dir(updates_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }

    let safe_ver = sanitize_version_component(&info.latest_version);
    let dest_path = updates_dir.join(format!("FeroxBrowser-Setup-{}.exe", safe_ver));
    write_atomic(&dest_path, &bytes)
        .map_err(|e| format!("Failed to write installer to {:?}: {}", dest_path, e))?;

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
