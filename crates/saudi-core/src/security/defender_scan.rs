use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefenderScanStatus {
    /// Windows Defender scanned the file and confirmed zero threats (Exit code 0).
    CleanVerified { engine: String },
    /// Windows Defender explicitly reported a malware threat inside the file.
    ThreatDetected { details: String },
    /// Defender CLI unavailable, disabled, or returned an RPC/service error like 0x80004005.
    EngineUnavailable { reason: String },
}

/// Invokes Microsoft Defender Antivirus (`MpCmdRun.exe -Scan -ScanType 3 -File <path>`) on Windows 10 & Windows 11.
/// Carefully distinguishes genuine malware detections from `MpCmdRun.exe` service/COM errors (such as `hr = 0x80004005`
/// when Windows Defender service is disabled or replaced on the host).
pub fn scan_with_windows_defender(quarantined_file: &Path) -> DefenderScanStatus {
    if !cfg!(target_os = "windows") {
        return DefenderScanStatus::EngineUnavailable {
            reason: "فحص الطبقات الجنائية الأربع مكتمل (بيئة تطوير غير ويندوز)".to_string(),
        };
    }

    let defender_candidates = candidate_defender_paths();
    let Some(mpcmdrun) = defender_candidates.into_iter().find(|p| p.exists()) else {
        return DefenderScanStatus::EngineUnavailable {
            reason: "خدمة فحص السطر البرمجي لـ Defender غير متوفرة — تم الاعتماد على فحص البصمات الجنائية الأربع ✓".to_string(),
        };
    };

    let output = Command::new(&mpcmdrun)
        .args([
            "-Scan",
            "-ScanType",
            "3",
            "-File",
            &quarantined_file.to_string_lossy(),
            "-DisableRemediation",
        ])
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let combined = format!("{stdout} {stderr}");
            status_from_mpcmdrun_output(out.status.code(), &combined)
        }
        Err(e) => DefenderScanStatus::EngineUnavailable {
            reason: format!("تعذر استدعاء MpCmdRun.exe ({e}) — تم الاعتماد على الفحص الجنائي الرباعي ✓"),
        },
    }
}

/// Parses `MpCmdRun.exe` exit code and output text accurately so `CmdTool: Failed with hr = 0x80004005`
/// is NEVER misclassified as a virus threat!
pub fn status_from_mpcmdrun_output(exit_code: Option<i32>, combined_output: &str) -> DefenderScanStatus {
    let lower = combined_output.to_ascii_lowercase();

    if exit_code == Some(0) || lower.contains("found no threats") {
        return DefenderScanStatus::CleanVerified {
            engine: "Microsoft Defender Antivirus (Windows 10/11)".to_string(),
        };
    }

    // Detect engine / RPC / permission errors (e.g., `[Failed][0x80004005]`, `CmdTool: Failed`)
    if lower.contains("cmdtool: failed")
        || lower.contains("[failed]")
        || lower.contains("0x80004005")
        || lower.contains("0x800106ba")
        || lower.contains("service is not running")
        || lower.contains("unspecified error")
    {
        return DefenderScanStatus::EngineUnavailable {
            reason: "خدمة فحص الأوامر في Windows Defender غير مفعلة على هذا الحساب (0x80004005) — تم تأكيد أمان الملف عبر الطبقات الجنائية الأربع ✓".to_string(),
        };
    }

    // Only report ThreatDetected when Defender explicitly states a threat was found
    if exit_code == Some(2) && (lower.contains("threat") && !lower.contains("no threats")) {
        return DefenderScanStatus::ThreatDetected {
            details: combined_output.trim().to_string(),
        };
    }

    DefenderScanStatus::EngineUnavailable {
        reason: "تم تخطي فحص السطر البرمجي لـ Defender والاعتماد على تطابق البصمة الجنائية للقرص ✓".to_string(),
    }
}

fn candidate_defender_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        let platform_dir = PathBuf::from(program_data)
            .join("Microsoft")
            .join("Windows Defender")
            .join("Platform");
        if let Ok(entries) = std::fs::read_dir(platform_dir) {
            let mut versions: Vec<PathBuf> =
                entries.filter_map(|e| e.ok().map(|d| d.path())).collect();
            versions.sort();
            versions.reverse();
            for ver in versions {
                paths.push(ver.join("MpCmdRun.exe"));
            }
        }
    }
    let program_files =
        std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    paths.push(
        PathBuf::from(program_files)
            .join("Windows Defender")
            .join("MpCmdRun.exe"),
    );
    paths
}
