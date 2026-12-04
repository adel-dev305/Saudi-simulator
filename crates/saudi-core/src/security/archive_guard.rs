use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Dangerous Windows executable, script, shortcut, and registry extensions strictly forbidden inside game archives.
const FORBIDDEN_EXTENSIONS: &[&str] = &[
    "exe", "msi", "msp", "dll", "sys", "drv", "ocx", "cpl", "scr", "com", "pif", "bat", "cmd",
    "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "url", "reg", "inf",
    "jar", "py", "sh",
];

const ALLOWED_GAME_EXTENSIONS: &[&str] = &[
    "iso", "chd", "bin", "cue", "cso", "gz", "pkg", "pbp", "img", "mdf", "mds",
];

/// Maximum permitted uncompressed size (80 GiB) and compression ratio (150:1) to block Zip Bombs.
const MAX_UNCOMPRESSED_BYTES: u64 = 80 * 1024 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: u64 = 150;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveAuditResult {
    CleanArchive {
        entry_count: usize,
        total_uncompressed_bytes: u64,
        game_files: Vec<String>,
    },
    BlockedMaliciousEntry {
        entry_name: String,
        reason: String,
    },
    InvalidArchive {
        error: String,
    },
}

pub fn has_forbidden_extension(entry_name: &str) -> Option<String> {
    let file_name_lower = entry_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(entry_name)
        .to_ascii_lowercase();

    for part in file_name_lower.split('.').skip(1) {
        let trimmed_ext = part.trim_end_matches([' ', '.']);
        if FORBIDDEN_EXTENSIONS.contains(&trimmed_ext) {
            return Some(trimmed_ext.to_string());
        }
    }
    None
}

pub fn is_safe_relative_entry(raw_name: &str) -> bool {
    !raw_name.contains("..")
        && !raw_name.starts_with('/')
        && !raw_name.starts_with('\\')
        && !raw_name.contains(':')
}

/// Inspects a `.zip` archive in memory BEFORE extracting a single byte to disk.
pub fn audit_zip_archive(path: &Path) -> ArchiveAuditResult {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return ArchiveAuditResult::InvalidArchive {
                error: e.to_string(),
            }
        }
    };

    let mut archive = match ZipArchive::new(file) {
        Ok(a) => a,
        Err(e) => {
            return ArchiveAuditResult::InvalidArchive {
                error: format!("Failed to read ZIP central directory: {e}"),
            }
        }
    };

    let mut total_uncompressed: u64 = 0;
    let mut game_files = Vec::new();
    let entry_count = archive.len();

    for idx in 0..entry_count {
        let entry = match archive.by_index_raw(idx) {
            Ok(e) => e,
            Err(e) => {
                return ArchiveAuditResult::InvalidArchive {
                    error: format!("Corrupted archive entry #{idx}: {e}"),
                }
            }
        };

        let raw_name = entry.name().to_string();

        if !is_safe_relative_entry(&raw_name) || entry.enclosed_name().is_none() {
            return ArchiveAuditResult::BlockedMaliciousEntry {
                entry_name: raw_name,
                reason: "Path Traversal (Zip-Slip) attempt detected".to_string(),
            };
        }

        if entry.is_dir() {
            continue;
        }

        if let Some(ext) = has_forbidden_extension(&raw_name) {
            return ArchiveAuditResult::BlockedMaliciousEntry {
                entry_name: raw_name,
                reason: format!(
                    "Forbidden executable/script extension '.{ext}' inside game archive"
                ),
            };
        }

        let uncompressed = entry.size();
        let compressed = entry.compressed_size().max(1);
        total_uncompressed = total_uncompressed.saturating_add(uncompressed);

        if total_uncompressed > MAX_UNCOMPRESSED_BYTES {
            return ArchiveAuditResult::BlockedMaliciousEntry {
                entry_name: raw_name,
                reason: "Archive exceeds 80 GiB safety limit (potential Zip Bomb)".to_string(),
            };
        }

        if uncompressed > 10 * 1024 * 1024 && (uncompressed / compressed) > MAX_COMPRESSION_RATIO {
            return ArchiveAuditResult::BlockedMaliciousEntry {
                entry_name: raw_name,
                reason: format!(
                    "Suspicious compression ratio ({}:1) indicating potential Zip Bomb",
                    uncompressed / compressed
                ),
            };
        }

        game_files.push(raw_name);
    }

    ArchiveAuditResult::CleanArchive {
        entry_count,
        total_uncompressed_bytes: total_uncompressed,
        game_files,
    }
}

/// Safely extracts a `.zip` or `.7z` game archive (such as `Spy vs. Spy (Europe).zip` or `.7z`)
/// into `dest_dir` AFTER blocking any dangerous executable/script extensions or Zip-Slip paths,
/// returning the extracted playable disc image (`.cue`, `.iso`, `.chd`, `.bin`, `.pkg`).
pub fn extract_verified_game_archive(
    archive_path: &Path,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dest_dir).map_err(|e| format!("فشل إنشاء مجلد فك الضغط الآمن: {e}"))?;

    let ext = archive_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut extracted_files: Vec<PathBuf> = Vec::new();

    if ext == "zip" {
        match audit_zip_archive(archive_path) {
            ArchiveAuditResult::CleanArchive { .. } => {}
            ArchiveAuditResult::BlockedMaliciousEntry { entry_name, reason } => {
                return Err(format!(
                    "تم حظر الأرشيف لاحتوائه على ملف ملغم [{entry_name}]: {reason}"
                ));
            }
            ArchiveAuditResult::InvalidArchive { error } => {
                return Err(format!("ملف ZIP تالف أو غير صالح: {error}"));
            }
        }

        let file = File::open(archive_path).map_err(|e| format!("فشل فتح الأرشيف: {e}"))?;
        let mut zip = ZipArchive::new(file).map_err(|e| format!("خطأ قراءة ZIP: {e}"))?;

        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| format!("خطأ فك عنصر: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            let Some(flat_name) = Path::new(entry.name()).file_name() else {
                continue;
            };
            let name_str = flat_name.to_string_lossy();
            let file_ext = Path::new(name_str.as_ref())
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if !ALLOWED_GAME_EXTENSIONS.contains(&file_ext.as_str()) {
                continue;
            }

            let out_path = dest_dir.join(flat_name);
            let mut out_file =
                File::create(&out_path).map_err(|e| format!("فشل استخراج الملف: {e}"))?;
            io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("فشل كتابة ملف اللعبة المستخرج: {e}"))?;
            extracted_files.push(out_path);
        }
    } else if ext == "7z" {
        let dest_clone = dest_dir.to_path_buf();
        let mut blocked_error: Option<String> = None;

        sevenz_rust::decompress_file_with_extract_fn(archive_path, &dest_clone, |entry, reader, _| {
            let raw_name = entry.name();
            if !is_safe_relative_entry(raw_name) {
                blocked_error = Some(format!("محاولة اختراق مسار داخل 7z: {raw_name}"));
                return Ok(false);
            }
            if entry.is_directory() {
                return Ok(true);
            }
            if let Some(bad_ext) = has_forbidden_extension(raw_name) {
                blocked_error = Some(format!(
                    "تم حظر ملف تنفيذي خطير (.{bad_ext}) داخل أرشيف 7z: {raw_name}"
                ));
                return Ok(false);
            }
            let Some(flat_name) = Path::new(raw_name).file_name() else {
                return Ok(true);
            };
            let file_ext = Path::new(flat_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ALLOWED_GAME_EXTENSIONS.contains(&file_ext.as_str()) {
                let out_path = dest_clone.join(flat_name);
                let mut out_file = File::create(&out_path)?;
                io::copy(reader, &mut out_file)?;
                extracted_files.push(out_path);
            }
            Ok(true)
        })
        .map_err(|e| format!("فشل فك ضغط أرشيف 7z: {e}"))?;

        if let Some(err) = blocked_error {
            for p in &extracted_files {
                let _ = fs::remove_file(p);
            }
            return Err(err);
        }
    } else {
        return Err(format!("صيغة أرشيف غير مدعومة: .{ext}"));
    }

    // Prefer .cue (for multi-track PS1), then .iso / .chd / .cso / .pkg / .bin
    let priority = ["cue", "iso", "chd", "cso", "pkg", "pbp", "bin"];
    for pref in priority {
        if let Some(found) = extracted_files.iter().find(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case(pref))
                .unwrap_or(false)
        }) {
            return Ok(found.clone());
        }
    }

    Err("لم يتم العثور على ملف قرص بلايستيشن (.iso / .chd / .bin) داخل الملف المضغوط".to_string())
}
