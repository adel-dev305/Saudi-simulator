use crate::bios_manager::ConsoleGen;
use crate::security::quarantine::{run_five_layer_security_audit, SecurityAuditReport};
use futures_util::StreamExt;
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogGameEntry {
    pub id: String,
    pub serial_id: String,
    pub title_ar: String,
    pub title_en: String,
    pub console: ConsoleGen,
    pub size_bytes: u64,
    pub container_ext: String,
    pub sha256: String,
    pub download_url: String,
    pub cover_image: String,
    pub release_year: u16,
    pub genre_ar: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedDownloadOutcome {
    pub audit_report: SecurityAuditReport,
    pub promoted_game_path: Option<PathBuf>,
}

/// Downloads a game file over HTTPS into an isolated `.part_download` file inside `quarantine_dir`
/// (with automatic HTTP Range resume if partially downloaded), then runs the mandatory 5-Layer Security
/// Shield before moving the verified file into `games_library_dir/{ps1..ps4}/`.
pub async fn download_and_audit_game(
    entry: &CatalogGameEntry,
    quarantine_dir: &Path,
    games_library_dir: &Path,
    catalog_signature_verified: bool,
) -> Result<VerifiedDownloadOutcome, String> {
    if !entry.download_url.starts_with("https://") {
        return Err("يُسمح فقط بروابط HTTPS المشفرة لتحميل الألعاب بأمان".to_string());
    }

    fs::create_dir_all(quarantine_dir)
        .await
        .map_err(|e| format!("Failed creating quarantine dir: {e}"))?;

    let safe_stem: String = entry
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let quarantine_path = quarantine_dir.join(format!("{safe_stem}.part_download"));

    let existing_len = fs::metadata(&quarantine_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    let client = reqwest::Client::new();
    let mut req = client.get(&entry.download_url);
    if existing_len > 0 && existing_len < entry.size_bytes {
        req = req.header(RANGE, format!("bytes={existing_len}-"));
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("فشل الاتصال بخادم التحميل الآمن: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("استجاب الخادم برمز غير متوقع: {}", resp.status()));
    }

    let is_partial = resp.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut out_file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(is_partial)
        .truncate(!is_partial)
        .open(&quarantine_path)
        .await
        .map_err(|e| format!("فشل فتح ملف الحجر الصحي: {e}"))?;

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("انقطع دفق البيانات أثناء التحميل: {e}"))?;
        out_file
            .write_all(&bytes)
            .await
            .map_err(|e| format!("فشل الكتابة في الحجر الصحي: {e}"))?;
    }
    out_file
        .flush()
        .await
        .map_err(|e| format!("فشل إغلاق الملف المؤقت: {e}"))?;
    drop(out_file);

    // Run mandatory 5-Layer Security Pipeline BEFORE moving out of quarantine
    let q_clone = quarantine_path.clone();
    let expected_hash = entry.sha256.clone();
    let audit_report = tokio::task::spawn_blocking(move || {
        run_five_layer_security_audit(&q_clone, Some(&expected_hash), catalog_signature_verified, true)
    })
    .await
    .map_err(|e| format!("فشل تشغيل فاحص الأمان: {e}"))?;

    if !audit_report.safe_to_install {
        return Ok(VerifiedDownloadOutcome {
            audit_report,
            promoted_game_path: None,
        });
    }

    let target_console_dir = games_library_dir.join(entry.console.folder_slug());
    fs::create_dir_all(&target_console_dir)
        .await
        .map_err(|e| format!("فشل إنشاء مجلد مكتبة الألعاب: {e}"))?;

    let clean_ext: String = entry
        .container_ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let final_path = target_console_dir.join(format!("{}.{clean_ext}", safe_stem));

    fs::rename(&quarantine_path, &final_path)
        .await
        .map_err(|e| format!("فشل نقل اللعبة المفحوصة إلى المكتبة: {e}"))?;

    Ok(VerifiedDownloadOutcome {
        audit_report,
        promoted_game_path: Some(final_path),
    })
}
