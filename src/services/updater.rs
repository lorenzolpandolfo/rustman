use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::Global;
use serde_json::Value;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/lorenzolpandolfo/rustman/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub asset: ReleaseAsset,
}

pub trait UpdateBackend: Send + Sync {
    fn fetch_latest_release(&self) -> Result<Option<ReleaseInfo>, String>;
    fn download_asset(&self, asset: &ReleaseAsset, dest_dir: &Path) -> Result<PathBuf, String>;
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    let (Some(cur), Some(lat)) = (parse_semver(current), parse_semver(latest_tag)) else {
        return false;
    };
    lat > cur
}

pub fn select_asset_for_os<'a>(
    assets: &'a [ReleaseAsset],
    target_os: &str,
) -> Option<&'a ReleaseAsset> {
    match target_os {
        "linux" => assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.contains("linux") && lower.ends_with(".tar.gz")
        }),
        "windows" => assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.contains("windows") && lower.ends_with(".zip")
        }),
        _ => None,
    }
}

pub fn parse_github_release(
    body: &str,
    current_version: &str,
    target_os: &str,
) -> Result<Option<ReleaseInfo>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|err| format!("Invalid release JSON: {err}"))?;
    let tag_name = value
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if tag_name.is_empty() || !is_newer_version(current_version, &tag_name) {
        return Ok(None);
    }
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/lorenzolpandolfo/rustman/releases/latest")
        .to_string();
    let assets: Vec<ReleaseAsset> = value
        .get("assets")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item.get("name")?.as_str()?.to_string();
                    let download_url = item.get("browser_download_url")?.as_str()?.to_string();
                    Some(ReleaseAsset { name, download_url })
                })
                .collect()
        })
        .unwrap_or_default();
    let Some(asset) = select_asset_for_os(&assets, target_os).cloned() else {
        return Ok(None);
    };
    let version = tag_name.trim_start_matches(['v', 'V']).to_string();
    Ok(Some(ReleaseInfo {
        version,
        tag_name,
        html_url,
        asset,
    }))
}

pub struct GithubUpdateBackend {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl GithubUpdateBackend {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|err| err.to_string())?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|err| err.to_string())?;
        Ok(Self { client, runtime })
    }
}

impl UpdateBackend for GithubUpdateBackend {
    fn fetch_latest_release(&self) -> Result<Option<ReleaseInfo>, String> {
        let client = self.client.clone();
        let current = env!("CARGO_PKG_VERSION");
        let user_agent = format!("rustman/{current}");
        self.runtime.block_on(async move {
            let response = client
                .get(LATEST_RELEASE_URL)
                .header("User-Agent", user_agent)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|err| err.to_string())?;
            if !response.status().is_success() {
                return Err(format!("GitHub returned HTTP {}", response.status()));
            }
            let body = response.text().await.map_err(|err| err.to_string())?;
            parse_github_release(&body, current, std::env::consts::OS)
        })
    }

    fn download_asset(&self, asset: &ReleaseAsset, dest_dir: &Path) -> Result<PathBuf, String> {
        let client = self.client.clone();
        let url = asset.download_url.clone();
        let file_name = asset.name.clone();
        let user_agent = format!("rustman/{}", env!("CARGO_PKG_VERSION"));
        let bytes = self.runtime.block_on(async move {
            let response = client
                .get(&url)
                .header("User-Agent", user_agent)
                .send()
                .await
                .map_err(|err| err.to_string())?;
            if !response.status().is_success() {
                return Err(format!("Download failed with HTTP {}", response.status()));
            }
            response
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|err| err.to_string())
        })?;
        std::fs::create_dir_all(dest_dir).map_err(|err| err.to_string())?;
        let target_path = dest_dir.join(file_name);
        std::fs::write(&target_path, bytes).map_err(|err| err.to_string())?;
        Ok(target_path)
    }
}

#[derive(Clone)]
pub struct UpdaterService {
    backend: Arc<dyn UpdateBackend>,
}

impl Global for UpdaterService {}

impl UpdaterService {
    pub fn new(backend: Arc<dyn UpdateBackend>) -> Self {
        Self { backend }
    }

    pub fn default_github() -> Result<Self, String> {
        Ok(Self::new(Arc::new(GithubUpdateBackend::new()?)))
    }

    pub fn fetch_latest_release(&self) -> Result<Option<ReleaseInfo>, String> {
        self.backend.fetch_latest_release()
    }

    pub fn download_asset(
        &self,
        asset: &ReleaseAsset,
        dest_dir: &Path,
    ) -> Result<PathBuf, String> {
        self.backend.download_asset(asset, dest_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_accurately() {
        assert_eq!(parse_semver("v1.0.3"), Some((1, 0, 3)));
        assert_eq!(parse_semver("1.2.10-beta.1"), Some((1, 2, 10)));
        assert!(is_newer_version("1.0.3", "v1.0.4"));
        assert!(is_newer_version("1.0.3", "v1.1.0"));
        assert!(is_newer_version("1.0.3", "2.0.0"));
        assert!(!is_newer_version("1.0.3", "v1.0.3"));
        assert!(!is_newer_version("1.0.3", "v1.0.2"));
    }

    #[test]
    fn selects_matching_os_asset_from_github_release() {
        let json = r#"{
            "tag_name": "v1.1.0",
            "html_url": "https://github.com/lorenzolpandolfo/rustman/releases/tag/v1.1.0",
            "assets": [
                {
                    "name": "rustman-linux-x86_64-v1.1.0.tar.gz",
                    "browser_download_url": "https://example.com/linux.tar.gz"
                },
                {
                    "name": "rustman-windows-x86_64-v1.1.0.zip",
                    "browser_download_url": "https://example.com/windows.zip"
                }
            ]
        }"#;

        let linux = parse_github_release(json, "1.0.3", "linux").unwrap().unwrap();
        assert_eq!(linux.version, "1.1.0");
        assert_eq!(linux.asset.name, "rustman-linux-x86_64-v1.1.0.tar.gz");

        let windows = parse_github_release(json, "1.0.3", "windows").unwrap().unwrap();
        assert_eq!(windows.asset.name, "rustman-windows-x86_64-v1.1.0.zip");

        assert!(parse_github_release(json, "1.1.0", "linux").unwrap().is_none());
        assert!(parse_github_release(json, "1.0.3", "macos").unwrap().is_none());
    }
}
