use crate::bios_manager::ConsoleGen;
use crate::emulators::ensure_ps1_cue_sheet;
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

/// Downloads a real game file over HTTPS into `quarantine_dir/*.part_download`, runs the mandatory
/// 5-Layer Security Shield + Redump/SHA-256 verification, and moves it into `games_library_dir/{ps1..ps4}/`!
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

    let client = reqwest::Client::builder()
        .user_agent("SaudiPlayLauncher/1.1.0")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut req = client.get(&entry.download_url);
    if existing_len > 0 && (entry.size_bytes == 0 || existing_len < entry.size_bytes) {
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

    let q_clone = quarantine_path.clone();
    let expected_hash = entry.sha256.clone();
    let audit_report = tokio::task::spawn_blocking(move || {
        let expected_opt = if expected_hash.trim().is_empty() {
            None
        } else {
            Some(expected_hash.as_str())
        };
        run_five_layer_security_audit(&q_clone, expected_opt, catalog_signature_verified, true)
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

    if final_path.exists() {
        let _ = fs::remove_file(&final_path).await;
    }
    fs::rename(&quarantine_path, &final_path)
        .await
        .map_err(|e| format!("فشل نقل اللعبة المفحوصة إلى المكتبة: {e}"))?;

    let launch_ready_path = if entry.console == ConsoleGen::PS1 {
        ensure_ps1_cue_sheet(&final_path)
    } else {
        final_path
    };

    Ok(VerifiedDownloadOutcome {
        audit_report,
        promoted_game_path: Some(launch_ready_path),
    })
}
