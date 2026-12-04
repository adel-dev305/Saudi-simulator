use crate::bios_manager::ConsoleGen;
use crate::emulators::find_emulator_executable;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorInstallStatus {
    pub console: ConsoleGen,
    pub emulator_name: String,
    pub installed: bool,
    pub executable_path: Option<String>,
    pub version_hint: String,
}

pub fn check_all_emulators_installed(emulators_root: &Path) -> Vec<EmulatorInstallStatus> {
    [
        ConsoleGen::PS1,
        ConsoleGen::PS2,
        ConsoleGen::PS3,
        ConsoleGen::PS4,
    ]
    .into_iter()
    .map(|console| {
        let exe = find_emulator_executable(console, emulators_root);
        EmulatorInstallStatus {
            console,
            emulator_name: console.emulator_name().to_string(),
            installed: exe.is_some(),
            executable_path: exe.map(|p| p.to_string_lossy().to_string()),
            version_hint: "Official Windows x64 Portable".to_string(),
        }
    })
    .collect()
}

/// Ensures the emulator for `console` is downloaded and extracted inside `emulators_root` on Windows 10/11.
/// If already installed, returns its executable path immediately; otherwise fetches the latest official
/// Windows x64 Portable release from GitHub Releases and extracts `.zip` or `.7z` in pure Rust!
pub async fn ensure_emulator_installed(
    console: ConsoleGen,
    emulators_root: &Path,
) -> Result<PathBuf, String> {
    if let Some(existing) = find_emulator_executable(console, emulators_root) {
        ensure_portable_marker(console, &existing);
        return Ok(existing);
    }

    let (api_url, target_folder) = match console {
        ConsoleGen::PS1 => (
            "https://api.github.com/repos/stenzek/duckstation/releases/tags/latest",
            "duckstation",
        ),
        ConsoleGen::PS2 => (
            "https://api.github.com/repos/PCSX2/pcsx2/releases/latest",
            "pcsx2",
        ),
        ConsoleGen::PS3 => (
            "https://api.github.com/repos/RPCS3/rpcs3-binaries-win/releases/latest",
            "rpcs3",
        ),
        ConsoleGen::PS4 => (
            "https://api.github.com/repos/shadps4-emu/shadPS4/releases/latest",
            "shadps4",
        ),
    };

    let client = reqwest::Client::builder()
        .user_agent("SaudiPlayLauncher/1.1.0 (Windows 10/11)")
        .build()
        .map_err(|e| format!("Failed building HTTP client: {e}"))?;

    let release: GithubRelease = client
        .get(api_url)
        .send()
        .await
        .map_err(|e| format!("فشل الاتصال بمستودع المحاكي الرسمي على GitHub: {e}"))?
        .json()
        .await
        .map_err(|e| format!("فشل قراءة بيانات إصدار المحاكي {}: {e}", console.emulator_name()))?;

    let asset = select_windows_asset(console, &release.assets).ok_or_else(|| {
        format!(
            "لم يتم العثور على حزمة ويندوز x64 في الإصدار {} للمحاكي {}",
            release.tag_name,
            console.emulator_name()
        )
    })?;

    let install_dir = emulators_root.join(target_folder);
    tokio::fs::create_dir_all(&install_dir)
        .await
        .map_err(|e| format!("فشل إنشاء مجلد المحاكي: {e}"))?;

    let archive_path = emulators_root.join(&asset.name);
    let resp = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .map_err(|e| format!("فشل تحميل المحاكي {}: {e}", console.emulator_name()))?;

    if !resp.status().is_success() {
        return Err(format!(
            "فشل تحميل حزمة المحاكي برمز حالة: {}",
            resp.status()
        ));
    }

    let mut tmp_file = tokio::fs::File::create(&archive_path)
        .await
        .map_err(|e| format!("فشل حفظ أرشيف المحاكي المؤقت: {e}"))?;

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|e| format!("انقطع تحميل المحاكي: {e}"))?;
        tmp_file
            .write_all(&data)
            .await
            .map_err(|e| format!("فشل كتابة بيانات المحاكي: {e}"))?;
    }
    tmp_file.flush().await.ok();
    drop(tmp_file);

    let archive_clone = archive_path.clone();
    let install_clone = install_dir.clone();
    let asset_name_lower = asset.name.to_ascii_lowercase();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if asset_name_lower.ends_with(".7z") {
            sevenz_rust::decompress_file(&archive_clone, &install_clone)
                .map_err(|e| format!("فشل فك ضغط حزمة 7z للمحاكي: {e}"))?;
        } else if asset_name_lower.ends_with(".zip") {
            let file = fs::File::open(&archive_clone)
                .map_err(|e| format!("فشل فتح أرشيف ZIP: {e}"))?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| format!("أرشيف ZIP غير صالح: {e}"))?;
            zip.extract(&install_clone)
                .map_err(|e| format!("فشل استخراج ملفات المحاكي: {e}"))?;
        } else {
            return Err(format!("صيغة أرشيف غير مدعومة: {}", archive_clone.display()));
        }
        let _ = fs::remove_file(&archive_clone);
        Ok(())
    })
    .await
    .map_err(|e| format!("خطأ أثناء استخراج المحاكي: {e}"))??;

    let exe = find_emulator_executable(console, emulators_root).ok_or_else(|| {
        format!(
            "تم استخراج {} ولكن لم يتم العثور على ملف التشغيل .exe بداخله",
            console.emulator_name()
        )
    })?;

    ensure_portable_marker(console, &exe);
    Ok(exe)
}

fn select_windows_asset(console: ConsoleGen, assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets.iter().find(|a| {
        let n = a.name.to_ascii_lowercase();
        if n.contains("symbols") || n.contains("installer") {
            return false;
        }
        match console {
            ConsoleGen::PS1 => {
                n.contains("windows-x64-release") && n.ends_with(".zip") && !n.contains("sse2")
            }
            ConsoleGen::PS2 => n.contains("windows-x64-qt") && n.ends_with(".7z"),
            ConsoleGen::PS3 => n.contains("win64") && n.ends_with(".7z"),
            ConsoleGen::PS4 => n.contains("win64") && n.ends_with(".zip"),
        }
    })
}

fn ensure_portable_marker(console: ConsoleGen, exe_path: &Path) {
    let Some(dir) = exe_path.parent() else {
        return;
    };
    match console {
        ConsoleGen::PS1 => {
            let marker = dir.join("portable.txt");
            if !marker.exists() {
                let _ = fs::write(marker, "");
            }
        }
        ConsoleGen::PS2 => {
            // PCSX2 Qt v2.x checks `portable.txt`; older builds check `portable.ini`
            let txt = dir.join("portable.txt");
            if !txt.exists() {
                let _ = fs::write(txt, "");
            }
            let ini = dir.join("portable.ini");
            if !ini.exists() {
                let _ = fs::write(ini, "RunWizard=0\n");
            }
        }
        _ => {}
    }
}
