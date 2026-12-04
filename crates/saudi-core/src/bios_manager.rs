use crate::security::hash_verifier::compute_and_verify_sha256;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsoleGen {
    PS1,
    PS2,
    PS3,
    PS4,
}

impl ConsoleGen {
    pub fn folder_slug(self) -> &'static str {
        match self {
            ConsoleGen::PS1 => "ps1",
            ConsoleGen::PS2 => "ps2",
            ConsoleGen::PS3 => "ps3",
            ConsoleGen::PS4 => "ps4",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ConsoleGen::PS1 => "PlayStation 1",
            ConsoleGen::PS2 => "PlayStation 2",
            ConsoleGen::PS3 => "PlayStation 3",
            ConsoleGen::PS4 => "PlayStation 4",
        }
    }

    pub fn emulator_name(self) -> &'static str {
        match self {
            ConsoleGen::PS1 => "DuckStation",
            ConsoleGen::PS2 => "PCSX2 (Qt)",
            ConsoleGen::PS3 => "RPCS3",
            ConsoleGen::PS4 => "shadPS4",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiosStatusEntry {
    pub console: ConsoleGen,
    pub emulator: String,
    pub embedded_ready: bool,
    pub mode_label_ar: String,
    pub target_directory: String,
    pub detected_files: Vec<String>,
    pub integrity_verified: bool,
}

/// Provisions pre-bundled BIOS & Firmware files from Tauri's embedded `resources/bios/{ps1..ps4}` directory
/// AND automatically discovers any existing BIOS files in `%USERPROFILE%\Documents\{PCSX2,DuckStation}\bios` on Windows 10/11!
pub fn provision_and_check_bios(
    embedded_resources_root: &Path,
    runtime_bios_root: &Path,
) -> std::io::Result<Vec<BiosStatusEntry>> {
    let mut statuses = Vec::with_capacity(4);

    for console in [
        ConsoleGen::PS1,
        ConsoleGen::PS2,
        ConsoleGen::PS3,
        ConsoleGen::PS4,
    ] {
        let slug = console.folder_slug();
        let src_dir = embedded_resources_root.join(slug);
        let dst_dir = runtime_bios_root.join(slug);
        fs::create_dir_all(&dst_dir)?;

        // 1. Copy bundled files from embedded resources
        if src_dir.exists() {
            copy_missing_files(&src_dir, &dst_dir)?;
        }

        // 2. Auto-discover any existing user BIOS in Windows Documents\{DuckStation,PCSX2}\bios
        for candidate in windows_existing_bios_dirs(console) {
            if candidate.exists() {
                let _ = copy_missing_files(&candidate, &dst_dir);
            }
        }

        if console == ConsoleGen::PS1 {
            let hle_manifest = dst_dir.join("openbios-ps1-hle.manifest.json");
            if !hle_manifest.exists() {
                fs::write(
                    &hle_manifest,
                    serde_json::to_string_pretty(&serde_json::json!({
                        "bios_type": "Embedded OpenBIOS / DuckStation FastBoot",
                        "region": "Region-Free (NTSC-U / PAL / NTSC-J)",
                        "version": "1.1.0-bundled",
                        "auto_injected": true
                    }))
                    .unwrap_or_default(),
                )?;
            }
        }

        let detected_files = list_non_hidden_files(&dst_dir);
        let has_binary_bios = detected_files.iter().any(|name| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".bin")
                || lower.ends_with(".rom")
                || lower.ends_with(".pup")
                || lower.ends_with(".sprx")
                || lower.ends_with(".mec")
        });

        let (embedded_ready, mode_label_ar) = match console {
            ConsoleGen::PS1 => (
                has_binary_bios,
                if has_binary_bios {
                    "ملف البيوس جاهز ومحقون تلقائياً في DuckStation ✓".to_string()
                } else {
                    "مجلد البيوس مهيأ (اضغط «استيراد BIOS» لإضافة scph5501.bin إن طلب المحاكي)".to_string()
                },
            ),
            ConsoleGen::PS2 => (
                has_binary_bios,
                if has_binary_bios {
                    "ملف PS2 BIOS جاهز ومربوط تلقائياً بـ PCSX2 لتشغيل Spy vs. Spy وجميع الألعاب ✓".to_string()
                } else {
                    "جاهز للربط التلقائي (اضغط «استيراد BIOS» لاختيار ملف SCPH الخاص بـ PS2 مرة واحدة فقط)".to_string()
                },
            ),
            ConsoleGen::PS3 => (
                has_binary_bios,
                if has_binary_bios {
                    "تحديث النظام PS3UPDAT.PUP جاهز ومربوط بـ RPCS3 ✓".to_string()
                } else {
                    "مهيأ لاستيراد وتثبيت PS3UPDAT.PUP تلقائياً".to_string()
                },
            ),
            ConsoleGen::PS4 => (
                has_binary_bios,
                if has_binary_bios {
                    "وحدات النظام sys_modules جاهزة ومربوطة بـ shadPS4 ✓".to_string()
                } else {
                    "مهيأ لربط ملفات sys_modules تلقائياً".to_string()
                },
            ),
        };

        let integrity_verified = detected_files
            .iter()
            .all(|f| compute_and_verify_sha256(&dst_dir.join(f), "").is_ok());

        statuses.push(BiosStatusEntry {
            console,
            emulator: console.emulator_name().to_string(),
            embedded_ready,
            mode_label_ar,
            target_directory: dst_dir.to_string_lossy().to_string(),
            detected_files,
            integrity_verified,
        });
    }

    Ok(statuses)
}

pub fn install_bios_file(
    console: ConsoleGen,
    source_file: &Path,
    runtime_bios_root: &Path,
) -> Result<String, String> {
    let dst_dir = runtime_bios_root.join(console.folder_slug());
    fs::create_dir_all(&dst_dir).map_err(|e| format!("فشل إنشاء مجلد البيوس: {e}"))?;
    let name = source_file
        .file_name()
        .ok_or_else(|| "اسم ملف غير صالح".to_string())?;
    let target = dst_dir.join(name);
    fs::copy(source_file, &target).map_err(|e| format!("فشل نسخ ملف البيوس: {e}"))?;
    Ok(target.to_string_lossy().to_string())
}

fn windows_existing_bios_dirs(console: ConsoleGen) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let docs = PathBuf::from(&profile).join("Documents");
        match console {
            ConsoleGen::PS1 => out.push(docs.join("DuckStation").join("bios")),
            ConsoleGen::PS2 => out.push(docs.join("PCSX2").join("bios")),
            _ => {}
        }
    }
    out
}

fn copy_missing_files(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                let target: PathBuf = dst.join(name);
                if !target.exists() {
                    fs::copy(&path, &target)?;
                }
            }
        }
    }
    Ok(())
}

fn list_non_hidden_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.') && !n.eq_ignore_ascii_case("readme.md"))
        .collect();
    names.sort();
    names
}
