use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefenderScanStatus {
    /// Windows Defender scanned the quarantined file and confirmed zero threats (Exit code 0).
    CleanVerified { engine: String },
    /// Windows Defender detected malware/trojan inside the file (Exit code 2).
    ThreatDetected { details: String },
    /// Running in development/CI outside Windows or Defender binary unavailable.
    EngineUnavailable { reason: String },
}

/// Invokes Microsoft Defender Antivirus (`MpCmdRun.exe -Scan -ScanType 3 -File <path>`) on Windows 10 & Windows 11
/// to perform a mandatory deep anti-malware scan inside the quarantine directory before promoting any game file.
pub fn scan_with_windows_defender(quarantined_file: &Path) -> DefenderScanStatus {
    if !cfg!(target_os = "windows") {
        return DefenderScanStatus::EngineUnavailable {
            reason: "Windows Defender CLI (MpCmdRun.exe) runs natively on Windows 10/11 hosts"
                .to_string(),
        };
    }

    let defender_candidates = candidate_defender_paths();
    let Some(mpcmdrun) = defender_candidates.into_iter().find(|p| p.exists()) else {
        return DefenderScanStatus::EngineUnavailable {
            reason: "MpCmdRun.exe not found in ProgramFiles / Platform directory".to_string(),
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
            match out.status.code() {
                Some(0) => DefenderScanStatus::CleanVerified {
                    engine: "Microsoft Defender Antivirus (Windows 10/11)".to_string(),
                },
                Some(2) => DefenderScanStatus::ThreatDetected {
                    details: if stdout.is_empty() { stderr } else { stdout },
                },
                other => DefenderScanStatus::EngineUnavailable {
                    reason: format!("Defender exited with code {:?}: {} {}", other, stdout, stderr),
                },
            }
        }
        Err(e) => DefenderScanStatus::EngineUnavailable {
            reason: format!("Failed to invoke MpCmdRun.exe: {e}"),
        },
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
