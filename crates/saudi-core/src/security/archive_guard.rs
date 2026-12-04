use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::Path;
use zip::ZipArchive;

/// Dangerous Windows executable, script, shortcut, and registry extensions strictly forbidden inside game archives.
const FORBIDDEN_EXTENSIONS: &[&str] = &[
    "exe", "msi", "msp", "dll", "sys", "drv", "ocx", "cpl", "scr", "com", "pif", "bat", "cmd",
    "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "url", "reg", "inf",
    "jar", "py", "sh",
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

/// Inspects a `.zip` archive in memory BEFORE extracting a single byte to disk.
/// Blocks Zip-Slip path traversal, disguised double extensions (`.iso.exe`), forbidden Windows executables/scripts,
/// and Zip-Bomb decompression attacks.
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

        // 1. Block Zip-Slip path traversal & Windows drive-letter escapes
        if raw_name.contains("..")
            || raw_name.starts_with('/')
            || raw_name.starts_with('\\')
            || raw_name.contains(':')
            || entry.enclosed_name().is_none()
        {
            return ArchiveAuditResult::BlockedMaliciousEntry {
                entry_name: raw_name,
                reason: "Path Traversal (Zip-Slip) attempt detected".to_string(),
            };
        }

        if entry.is_dir() {
            continue;
        }

        // 2. Check all extensions (including double extensions like `Game.iso.exe` or `Patch.pkg.bat`)
        let file_name_lower = raw_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&raw_name)
            .to_ascii_lowercase();

        for part in file_name_lower.split('.').skip(1) {
            let trimmed_ext = part.trim_end_matches([' ', '.']);
            if FORBIDDEN_EXTENSIONS.contains(&trimmed_ext) {
                return ArchiveAuditResult::BlockedMaliciousEntry {
                    entry_name: raw_name,
                    reason: format!(
                        "Forbidden executable/script extension '.{trimmed_ext}' inside game archive"
                    ),
                };
            }
        }

        // 3. Zip-Bomb protection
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
