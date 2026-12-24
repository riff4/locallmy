//! Self-update check and safe binary replacement for `locallmy`.

use std::env;
use std::fs;
use std::path::PathBuf;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::downloader::download_file_resumable;
use crate::error::{LocallmyError, Result};
use crate::runtime::{GitHubAsset, extract_archive};
use crate::storage::StorageManager;

pub const DEFAULT_UPDATE_RELEASE_API: &str =
    "https://api.github.com/repos/riff4/locallmy/releases/latest";

/// Result of checking GitHub Releases for a newer version of `locallmy`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_sha256: Option<String>,
    pub asset_size: Option<u64>,
}

/// Result of applying a binary update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateApplyResult {
    pub updated: bool,
    pub new_version: String,
    pub restart_required: bool,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct LatestReleaseResponse {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

/// Resolves the release check API endpoint (honors `LOCALLMY_UPDATE_URL`).
pub fn resolve_update_api_url() -> String {
    env::var("LOCALLMY_UPDATE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_UPDATE_RELEASE_API.to_string())
}

/// Parses a `vX.Y.Z` or `X.Y.Z` semantic version tag into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .strip_prefix('v')
        .or_else(|| raw.trim().strip_prefix('V'))
        .unwrap_or(raw.trim());
    let base = clean.split(['-', '+']).next()?;
    let mut parts = base.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns true when `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Selects the matching release asset for the host OS and architecture.
pub fn select_release_asset(assets: &[GitHubAsset], os: &str, arch: &str) -> Option<GitHubAsset> {
    let candidates: &[&str] = match (os, arch) {
        ("windows", "x86_64") => &["locallmy-windows-x64.exe", "locallmy-windows-x64.zip"],
        ("windows", "aarch64") => &["locallmy-windows-arm64.exe", "locallmy-windows-arm64.zip"],
        ("macos", "aarch64") => &["locallmy-macos-arm64.tar.gz"],
        ("macos", "x86_64") => &["locallmy-macos-x64.tar.gz"],
        ("linux", "x86_64") => &["locallmy-linux-x64.tar.gz"],
        ("linux", "aarch64") => &["locallmy-linux-arm64.tar.gz"],
        _ => &[],
    };

    for expected in candidates {
        if let Some(asset) = assets.iter().find(|a| a.name == *expected) {
            return Some(asset.clone());
        }
    }
    None
}

/// Removes any leftover `<current_exe>.old` binary left after a previous Windows self-update.
pub fn cleanup_old_binary_on_startup() {
    if let Ok(exe) = env::current_exe() {
        let old = old_backup_path(&exe);
        if old.is_file() {
            let _ = fs::remove_file(old);
        }
    }
}

fn old_backup_path(exe: &std::path::Path) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(".old");
    PathBuf::from(name)
}

/// Queries the GitHub Releases API to check whether a newer release is available.
pub async fn check_for_update(
    client: &Client,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateCheckResult> {
    let url = resolve_update_api_url();
    let resp = client
        .get(&url)
        .header(
            "User-Agent",
            format!("locallmy/{}", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await?
        .error_for_status()?;

    let release: LatestReleaseResponse = resp.json().await?;
    let latest_clean = release
        .tag_name
        .trim()
        .strip_prefix('v')
        .unwrap_or(release.tag_name.trim())
        .to_string();
    let update_available = is_newer_version(current_version, &release.tag_name);
    let asset = select_release_asset(&release.assets, os, arch);

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        update_available,
        release_url: release.html_url,
        release_notes: release.body.chars().take(1200).collect(),
        asset_name: asset.as_ref().map(|a| a.name.clone()),
        asset_url: asset.as_ref().map(|a| a.browser_download_url.clone()),
        asset_sha256: asset
            .as_ref()
            .and_then(|a| a.sha256_hex().map(ToString::to_string)),
        asset_size: asset.as_ref().map(|a| a.size),
    })
}

/// Downloads, verifies, and safely installs a newer `locallmy` binary.
pub async fn apply_update(
    client: &Client,
    storage: &StorageManager,
    info: &UpdateCheckResult,
) -> Result<UpdateApplyResult> {
    if !info.update_available {
        return Ok(UpdateApplyResult {
            updated: false,
            new_version: info.current_version.clone(),
            restart_required: false,
            message: "locallmy est déjà à jour.".to_string(),
        });
    }

    let (Some(asset_name), Some(asset_url)) = (&info.asset_name, &info.asset_url) else {
        return Err(LocallmyError::Other(
            "Aucun binaire précompilé compatible trouvé pour cette mise à jour.".to_string(),
        ));
    };

    let tmp_dest = storage.tmp_dir().join(format!("update-{asset_name}"));
    let tmp_part = storage.tmp_dir().join(format!("update-{asset_name}.part"));
    download_file_resumable(
        client,
        asset_url,
        &tmp_dest,
        &tmp_part,
        info.asset_sha256.as_deref(),
        info.asset_size,
        None,
        0,
        None,
        |_| {},
    )
    .await?;

    let new_binary = if asset_name.ends_with(".zip")
        || asset_name.ends_with(".tar.gz")
        || asset_name.ends_with(".tgz")
    {
        let extract_dir = storage.tmp_dir().join("update-extract");
        if extract_dir.exists() {
            let _ = fs::remove_dir_all(&extract_dir);
        }
        fs::create_dir_all(&extract_dir)?;
        let archive_clone = tmp_dest.clone();
        let extract_clone = extract_dir.clone();
        tokio::task::spawn_blocking(move || extract_archive(&archive_clone, &extract_clone))
            .await
            .map_err(|e| LocallmyError::Archive(format!("Extraction interrompue : {e}")))??;
        let _ = fs::remove_file(&tmp_dest);
        find_locallmy_binary(&extract_dir).ok_or_else(|| {
            LocallmyError::Other(
                "Binaire locallmy introuvable dans l'archive de mise à jour.".to_string(),
            )
        })?
    } else {
        tmp_dest
    };

    let current_exe = env::current_exe()?;
    let backup = old_backup_path(&current_exe);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }

    fs::rename(&current_exe, &backup)?;
    if let Err(err) = fs::rename(&new_binary, &current_exe) {
        if let Err(copy_err) = fs::copy(&new_binary, &current_exe) {
            let _ = fs::rename(&backup, &current_exe);
            return Err(LocallmyError::Other(format!(
                "Échec du remplacement du binaire ({err}; copie: {copy_err})."
            )));
        }
        let _ = fs::remove_file(&new_binary);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&current_exe) {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o755);
            let _ = fs::set_permissions(&current_exe, perms);
        }
    }

    Ok(UpdateApplyResult {
        updated: true,
        new_version: info.latest_version.clone(),
        restart_required: true,
        message: format!(
            "Mise à jour v{} installée. Redémarrez locallmy pour en profiter.",
            info.latest_version
        ),
    })
}

fn find_locallmy_binary(root: &std::path::Path) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "locallmy" || name == "locallmy.exe" {
                return Some(path);
            }
        } else if path.is_dir() {
            subdirs.push(path);
        }
    }
    for dir in subdirs {
        if let Some(found) = find_locallmy_binary(&dir) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert_eq!(parse_semver("v1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_semver("0.3.2"), Some((0, 3, 2)));
        assert!(is_newer_version("0.3.0", "v1.0.0"));
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(!is_newer_version("1.2.0", "1.1.9"));
    }

    #[test]
    fn selects_platform_release_assets() {
        let mk = |name: &str| GitHubAsset {
            name: name.to_string(),
            browser_download_url: format!("https://example.com/{name}"),
            size: 1024,
            digest: Some(
                "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
            ),
        };
        let assets = vec![
            mk("locallmy-windows-x64.exe"),
            mk("locallmy-macos-arm64.tar.gz"),
            mk("locallmy-linux-x64.tar.gz"),
        ];
        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "locallmy-windows-x64.exe"
        );
        assert_eq!(
            select_release_asset(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "locallmy-macos-arm64.tar.gz"
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "locallmy-linux-x64.tar.gz"
        );
    }
}
