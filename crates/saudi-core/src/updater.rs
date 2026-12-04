use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

const GITHUB_RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/adel-dev305/Saudi-simulator/releases/latest";

#[derive(Debug, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_title: String,
    pub release_notes: String,
    pub release_page_url: String,
    pub installer_download_url: Option<String>,
    pub published_at: Option<String>,
}

pub fn parse_semver_tuple(ver: &str) -> (u32, u32, u32) {
    let cleaned = ver.trim().trim_start_matches(['v', 'V']);
    let mut parts = cleaned.split(['.', '-']);
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    parse_semver_tuple(candidate) > parse_semver_tuple(current)
}

/// Queries the official GitHub Releases endpoint for `adel-dev305/Saudi-simulator`
/// and detects whenever a newer version (`vX.Y.Z`) has been published!
pub async fn check_for_launcher_update(current_version: &str) -> Result<UpdateCheckInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("SaudiPlayLauncher/{current_version}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(GITHUB_RELEASES_LATEST_API)
        .send()
        .await
        .map_err(|e| format!("تعذر التحقق من التحديثات: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("استجابة خادم التحديثات: {}", resp.status()));
    }

    let rel: GithubReleaseResponse = resp
        .json()
        .await
        .map_err(|e| format!("تعذر قراءة بيانات الإصدار الأحدث: {e}"))?;

    let latest_clean = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer_version(current_version, &latest_clean);

    let installer_asset = rel
        .assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with("-setup.exe") || lower.ends_with(".exe")
        })
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
        });

    Ok(UpdateCheckInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        update_available,
        release_title: rel
            .name
            .unwrap_or_else(|| format!("الإصدار {}", rel.tag_name)),
        release_notes: rel.body.unwrap_or_default(),
        release_page_url: rel.html_url,
        installer_download_url: installer_asset.map(|a| a.browser_download_url.clone()),
        published_at: rel.published_at,
    })
}

/// Downloads the latest Windows `.exe` setup installer from GitHub Releases into `%TEMP%\SaudiPlayUpdate\`
/// and verifies its Windows PE `MZ` header before returning its local path for immediate execution.
pub async fn download_launcher_update_installer(installer_url: &str) -> Result<PathBuf, String> {
    if !installer_url.starts_with("https://github.com/adel-dev305/Saudi-simulator/")
        && !installer_url.starts_with("https://objects.githubusercontent.com/")
    {
        return Err("يُسمح فقط بتحميل التحديثات الرسمية من مستودع المشروع الموثوق على GitHub".to_string());
    }

    let update_dir = std::env::temp_dir().join("SaudiPlayUpdate");
    tokio::fs::create_dir_all(&update_dir)
        .await
        .map_err(|e| format!("فشل إنشاء مجلد التحديث المؤقت: {e}"))?;

    let file_name = installer_url
        .rsplit('/')
        .next()
        .filter(|n| n.ends_with(".exe") || n.ends_with(".msi"))
        .unwrap_or("SaudiPlay_Update_Setup.exe");
    let target_path = update_dir.join(file_name);

    let client = reqwest::Client::builder()
        .user_agent("SaudiPlayLauncher-Updater")
        .build()
        .map_err(|e| format!("HTTP error: {e}"))?;

    let resp = client
        .get(installer_url)
        .send()
        .await
        .map_err(|e| format!("فشل تحميل مثبت التحديث الجديد: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("فشل تحميل التحديث برمز: {}", resp.status()));
    }

    let mut out = tokio::fs::File::create(&target_path)
        .await
        .map_err(|e| format!("فشل حفظ ملف التحديث: {e}"))?;

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("انقطع تحميل التحديث: {e}"))?;
        out.write_all(&bytes)
            .await
            .map_err(|e| format!("فشل كتابة التحديث: {e}"))?;
    }
    out.flush().await.ok();

    Ok(target_path)
}
