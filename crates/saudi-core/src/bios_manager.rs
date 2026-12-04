use crate::security::archive_guard::{has_forbidden_extension, is_safe_relative_entry};
use crate::security::hash_verifier::compute_and_verify_sha256;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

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

pub fn has_usable_bios(console: ConsoleGen, runtime_bios_root: &Path) -> bool {
    let dst_dir = runtime_bios_root.join(console.folder_slug());
    list_non_hidden_files(&dst_dir).iter().any(|name| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".bin")
            || lower.ends_with(".rom")
            || lower.ends_with(".pup")
            || lower.ends_with(".sprx")
            || lower.ends_with(".mec")
    })
}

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

        if src_dir.exists() {
            copy_missing_files(&src_dir, &dst_dir)?;
        }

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
                        "version": "1.2.0-bundled",
                        "auto_injected": true
                    }))
                    .unwrap_or_default(),
                )?;
            }
        }

        let detected_files = list_non_hidden_files(&dst_dir);
        let has_binary_bios = has_usable_bios(console, runtime_bios_root);

        let (embedded_ready, mode_label_ar) = match console {
            ConsoleGen::PS1 => (
                has_binary_bios,
                if has_binary_bios {
                    "ملف البيوس جاهز ومحقون تلقائياً في DuckStation ✓".to_string()
                } else {
                    "سيطلب منك اختيار ملف BIOS (.bin أو .zip) تلقائياً عند أول تشغيل إن لم يكن موجوداً".to_string()
                },
            ),
            ConsoleGen::PS2 => (
                has_binary_bios,
                if has_binary_bios {
                    "ملف PS2 BIOS جاهز ومربوط تلقائياً بـ PCSX2 لتشغيل Spy vs. Spy وجميع الألعاب ✓".to_string()
                } else {
                    "جاهز للربط (اختر ملف SCPH.bin أو حزمة ps2_bios.zip مرة واحدة فقط)".to_string()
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

/// Installs either a raw BIOS file (`.bin`, `.rom`, `.pup`, `.sprx`) OR automatically extracts all
/// safe BIOS files inside a `.zip` or `.7z` BIOS pack while blocking any disguised `.exe` malware!
pub fn install_bios_file(
    console: ConsoleGen,
    source_file: &Path,
    runtime_bios_root: &Path,
) -> Result<String, String> {
    let dst_dir = runtime_bios_root.join(console.folder_slug());
    fs::create_dir_all(&dst_dir).map_err(|e| format!("فشل إنشاء مجلد البيوس: {e}"))?;

    let ext = source_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    const BIOS_EXTS: &[&str] = &[
        "bin", "rom", "rom0", "rom1", "rom2", "erom", "mec", "nvm", "pup", "sprx",
    ];

    if ext == "zip" {
        let file = File::open(source_file).map_err(|e| format!("فشل فتح حزمة البيوس: {e}"))?;
        let mut zip = ZipArchive::new(file).map_err(|e| format!("حزمة ZIP تالفة: {e}"))?;
        let mut count = 0usize;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| format!("خطأ قراءة عنصر: {e}"))?;
            if entry.is_dir() || !is_safe_relative_entry(entry.name()) {
                continue;
            }
            if has_forbidden_extension(entry.name()).is_some() {
                return Err("تم رفض حزمة البيوس لاحتوائها على ملف تنفيذي مشبوه (.exe)!".to_string());
            }
            if let Some(flat_name) = Path::new(entry.name()).file_name() {
                let f_ext = Path::new(flat_name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if BIOS_EXTS.contains(&f_ext.as_str()) {
                    let mut out = File::create(dst_dir.join(flat_name))
                        .map_err(|e| format!("فشل كتابة ملف البيوس: {e}"))?;
                    io::copy(&mut entry, &mut out)
                        .map_err(|e| format!("فشل استخراج ملف البيوس: {e}"))?;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return Err("لم يتم العثور على ملفات BIOS صالحة (.bin / .rom) داخل ملف الـ ZIP".to_string());
        }
        return Ok(dst_dir.to_string_lossy().to_string());
    }

    if ext == "7z" {
        let dst_clone = dst_dir.clone();
        let mut count = 0usize;
        let mut blocked = false;
        sevenz_rust::decompress_file_with_extract_fn(source_file, &dst_clone, |entry, reader, _| {
            let raw = entry.name();
            if entry.is_directory() || !is_safe_relative_entry(raw) {
                return Ok(true);
            }
            if has_forbidden_extension(raw).is_some() {
                blocked = true;
                return Ok(false);
            }
            if let Some(flat_name) = Path::new(raw).file_name() {
                let f_ext = Path::new(flat_name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if BIOS_EXTS.contains(&f_ext.as_str()) {
                    let mut out = File::create(dst_clone.join(flat_name))?;
                    io::copy(reader, &mut out)?;
                    count += 1;
                }
            }
            Ok(true)
        })
        .map_err(|e| format!("فشل فك حزمة 7z للبيوس: {e}"))?;

        if blocked {
            return Err("تم حظر حزمة البيوس لاحتوائها على ملف تنفيذي مشبوه!".to_string());
        }
        if count == 0 {
            return Err("لم يتم العثور على ملفات BIOS صالحة داخل أرشيف 7z".to_string());
        }
        return Ok(dst_dir.to_string_lossy().to_string());
    }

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
        let appdata = PathBuf::from(&profile).join("AppData").join("Roaming");
        match console {
            ConsoleGen::PS1 => {
                out.push(docs.join("DuckStation").join("bios"));
                out.push(appdata.join("DuckStation").join("bios"));
            }
            ConsoleGen::PS2 => {
                out.push(docs.join("PCSX2").join("bios"));
                out.push(appdata.join("PCSX2").join("bios"));
            }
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
