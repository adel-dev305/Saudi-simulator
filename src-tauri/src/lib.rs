use saudi_core::bios_manager::{
    has_usable_bios, install_bios_file, provision_and_check_bios, BiosStatusEntry, ConsoleGen,
};
use saudi_core::downloader::{download_and_audit_game, CatalogGameEntry, VerifiedDownloadOutcome};
use saudi_core::emulator_installer::{
    check_all_emulators_installed, ensure_emulator_installed, EmulatorInstallStatus,
};
use saudi_core::emulators::{
    build_emulator_launch_spec, ensure_ps1_cue_sheet, GraphicsPreset, LaunchCommandSpec,
};
use saudi_core::hardware::{inspect_host_hardware, HardwareCapabilities};
use saudi_core::security::archive_guard::extract_verified_game_archive;
use saudi_core::security::quarantine::{run_five_layer_security_audit, SecurityAuditReport};
use saudi_core::updater::{
    check_for_launcher_update, download_launcher_update_installer, UpdateCheckInfo,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalGameImportOutcome {
    pub chosen_path: String,
    pub audit_report: SecurityAuditReport,
}

fn app_runtime_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            if exe_dir.join("portable.flag").exists() {
                return Ok(exe_dir.join("SaudiPlayData"));
            }
        }
    }
    app.path()
        .app_local_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))
}

fn persisted_paths_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let root = app_runtime_root(app)?;
    std::fs::create_dir_all(&root).map_err(|e| format!("Failed creating runtime dir: {e}"))?;
    Ok(root.join("installed_games_map.json"))
}

fn load_persisted_game_paths(app: &tauri::AppHandle) -> HashMap<String, String> {
    let Ok(file) = persisted_paths_file(app) else {
        return HashMap::new();
    };
    let Ok(raw) = std::fs::read_to_string(file) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_persisted_game_path(app: &tauri::AppHandle, game_id: &str, real_path: &str) {
    let mut map = load_persisted_game_paths(app);
    map.insert(game_id.to_string(), real_path.to_string());
    if let Ok(file) = persisted_paths_file(app) {
        if let Ok(json) = serde_json::to_string_pretty(&map) {
            let _ = std::fs::write(file, json);
        }
    }
}

#[tauri::command]
fn get_installed_game_paths(app: tauri::AppHandle) -> HashMap<String, String> {
    let mut map = load_persisted_game_paths(&app);
    map.retain(|_, p| std::path::Path::new(p).exists());
    map
}

#[tauri::command]
fn get_hardware_capabilities() -> HardwareCapabilities {
    inspect_host_hardware()
}

#[tauri::command]
fn get_emulators_status(app: tauri::AppHandle) -> Result<Vec<EmulatorInstallStatus>, String> {
    let emu_root = app_runtime_root(&app)?.join("emulators");
    Ok(check_all_emulators_installed(&emu_root))
}

#[tauri::command]
async fn install_emulator_core(
    app: tauri::AppHandle,
    console: ConsoleGen,
) -> Result<String, String> {
    let emu_root = app_runtime_root(&app)?.join("emulators");
    let exe = ensure_emulator_installed(console, &emu_root).await?;
    Ok(exe.to_string_lossy().to_string())
}

#[tauri::command]
fn get_embedded_bios_status(app: tauri::AppHandle) -> Result<Vec<BiosStatusEntry>, String> {
    let resource_bios = app
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("resources"))
        .join("resources")
        .join("bios");
    let runtime_bios = app_runtime_root(&app)?.join("bios");

    provision_and_check_bios(&resource_bios, &runtime_bios)
        .map_err(|e| format!("BIOS provisioning error: {e}"))
}

#[tauri::command]
async fn pick_and_install_bios(
    app: tauri::AppHandle,
    console: ConsoleGen,
) -> Result<Vec<BiosStatusEntry>, String> {
    #[cfg(windows)]
    let picked = {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(format!(
                "اختر ملف أو حزمة بايوس لـ {} (.bin / .rom / .zip / .7z / .pup)",
                console.display_name()
            ))
            .add_filter(
                "PlayStation BIOS / Archive",
                &["bin", "rom", "zip", "7z", "pup", "sprx", "mec"],
            );
        dialog.pick_file().await.map(|f| f.path().to_path_buf())
    };
    #[cfg(not(windows))]
    let picked: Option<PathBuf> = None;

    let Some(source_path) = picked else {
        return Err("لم يتم اختيار أي ملف بايوس".to_string());
    };

    let runtime_bios = app_runtime_root(&app)?.join("bios");
    tokio::task::spawn_blocking(move || install_bios_file(console, &source_path, &runtime_bios))
        .await
        .map_err(|e| format!("فشل معالجة ملف البيوس: {e}"))??;
    get_embedded_bios_status(app)
}

#[tauri::command]
async fn pick_and_audit_local_game(
    app: tauri::AppHandle,
    game_id: Option<String>,
    console: Option<ConsoleGen>,
) -> Result<LocalGameImportOutcome, String> {
    #[cfg(windows)]
    let picked = {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("اختر ملف اللعبة أو الأرشيف المضغوط (.iso / .chd / .zip / .7z / .bin / .pkg)")
            .add_filter(
                "PlayStation Games & Archives",
                &["iso", "chd", "zip", "7z", "cso", "bin", "cue", "pkg", "pbp"],
            );
        dialog.pick_file().await.map(|f| f.path().to_path_buf())
    };
    #[cfg(not(windows))]
    let picked: Option<PathBuf> = None;

    let Some(chosen) = picked else {
        return Err("تم إلغاء اختيار الملف".to_string());
    };

    let root = app_runtime_root(&app)?;
    let target_console = console.unwrap_or(ConsoleGen::PS2);
    let extract_dest = root.join("games").join(target_console.folder_slug());

    let (bootable_disc, report) = tokio::task::spawn_blocking(move || -> Result<(PathBuf, SecurityAuditReport), String> {
        let ext = chosen
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Automatically extract .zip or .7z game archives (like Spy vs. Spy.zip / .7z) safely before auditing the inner ISO!
        let disc_path = if ext == "zip" || ext == "7z" {
            extract_verified_game_archive(&chosen, &extract_dest)?
        } else {
            chosen
        };

        let audit = run_five_layer_security_audit(&disc_path, None, false, false);
        Ok((disc_path, audit))
    })
    .await
    .map_err(|e| format!("فشل الفحص الجنائي للملف: {e}"))??;

    let mut final_launch_path = bootable_disc;
    if report.safe_to_install {
        if target_console == ConsoleGen::PS1 {
            final_launch_path = ensure_ps1_cue_sheet(&final_launch_path);
        }
        if let Some(id) = game_id {
            save_persisted_game_path(&app, &id, &final_launch_path.to_string_lossy());
        }
    }

    Ok(LocalGameImportOutcome {
        chosen_path: final_launch_path.to_string_lossy().to_string(),
        audit_report: report,
    })
}

#[tauri::command]
fn audit_local_game_file(
    file_path: String,
    expected_sha256: Option<String>,
) -> SecurityAuditReport {
    run_five_layer_security_audit(
        std::path::Path::new(&file_path),
        expected_sha256.as_deref(),
        false,
        false,
    )
}

#[tauri::command]
async fn download_verified_catalog_game(
    app: tauri::AppHandle,
    entry: CatalogGameEntry,
) -> Result<VerifiedDownloadOutcome, String> {
    let root = app_runtime_root(&app)?;
    let quarantine_dir = root.join("quarantine");
    let games_dir = root.join("games");
    let outcome = download_and_audit_game(&entry, &quarantine_dir, &games_dir, true).await?;
    if let Some(ref p) = outcome.promoted_game_path {
        save_persisted_game_path(&app, &entry.id, &p.to_string_lossy());
    }
    Ok(outcome)
}

/// Immediately launches any PlayStation game (including Spy vs. Spy SLES-53078):
/// - Auto-extracts if user passed a .zip/.7z;
/// - Auto-downloads official PCSX2 / DuckStation / RPCS3 / shadPS4 if missing;
/// - Prompts ONCE for a BIOS .bin/.zip/.7z if PS2/PS1 BIOS isn't in `bios/` yet;
/// - Writes portable config & boots fullscreen!
#[tauri::command]
async fn prepare_and_launch_game(
    app: tauri::AppHandle,
    console: ConsoleGen,
    game_path: String,
    preset: GraphicsPreset,
    serial_id: Option<String>,
) -> Result<LaunchCommandSpec, String> {
    let mut game_file = PathBuf::from(&game_path);
    if !game_file.exists() {
        return Err(format!(
            "ملف اللعبة غير موجود على المسار ({}). اختر ملف الـ ISO/CHD/ZIP أولاً.",
            game_file.display()
        ));
    }

    let root = app_runtime_root(&app)?;
    let emulators_root = root.join("emulators");
    let bios_root = root.join("bios");

    let ext = game_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "zip" || ext == "7z" {
        let dest = root.join("games").join(console.folder_slug());
        let src = game_file.clone();
        game_file = tokio::task::spawn_blocking(move || extract_verified_game_archive(&src, &dest))
            .await
            .map_err(|e| format!("فشل استخراج أرشيف اللعبة: {e}"))??;
    }

    let resource_bios = app
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("resources"))
        .join("resources")
        .join("bios");
    let _ = provision_and_check_bios(&resource_bios, &bios_root);

    // For PS1 & PS2: if no BIOS binary is present yet, prompt ONCE so PCSX2/DuckStation never fails to boot!
    if matches!(console, ConsoleGen::PS1 | ConsoleGen::PS2) && !has_usable_bios(console, &bios_root)
    {
        #[cfg(windows)]
        {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(format!(
                    "خطوة لمرة واحدة فقط: اختر ملف أو حزمة بايوس {} (.bin أو .zip أو .7z) لإقلاع اللعبة فوراً",
                    console.display_name()
                ))
                .add_filter("PlayStation BIOS (.bin / .rom / .zip / .7z)", &["bin", "rom", "zip", "7z", "mec"]);
            if let Some(picked_bios) = dialog.pick_file().await {
                let b_path = picked_bios.path().to_path_buf();
                let b_root = bios_root.clone();
                tokio::task::spawn_blocking(move || install_bios_file(console, &b_path, &b_root))
                    .await
                    .map_err(|e| format!("فشل تثبيت البيوس: {e}"))??;
            } else {
                return Err(format!(
                    "يحتاج محاكي {} إلى ملف BIOS (مثل scph39001.bin أو حزمة ps2_bios.zip) لمرة واحدة فقط لتشغيل اللعبة.",
                    console.emulator_name()
                ));
            }
        }
    }

    let _installed_exe = ensure_emulator_installed(console, &emulators_root).await?;

    let mut spec = build_emulator_launch_spec(
        console,
        &emulators_root,
        &bios_root,
        &game_file,
        preset,
        serial_id.as_deref(),
    );

    if let Some(parent) = spec.config_file_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("فشل إنشاء مجلد إعدادات المحاكي: {e}"))?;
    }
    std::fs::write(&spec.config_file_path, &spec.generated_config_content)
        .map_err(|e| format!("فشل كتابة ملف الإعدادات التلقائي: {e}"))?;

    let mut cmd = Command::new(&spec.executable);
    if let Some(emu_dir) = spec.executable.parent() {
        cmd.current_dir(emu_dir);
    }
    let child = cmd
        .args(&spec.args)
        .spawn()
        .map_err(|e| format!("فشل إقلاع المحاكي {}: {e}", console.emulator_name()))?;

    spec.launched_process_pid = Some(child.id());
    Ok(spec)
}

#[tauri::command]
async fn check_launcher_updates() -> Result<UpdateCheckInfo, String> {
    check_for_launcher_update(env!("CARGO_PKG_VERSION")).await
}

#[tauri::command]
async fn install_launcher_update(
    app: tauri::AppHandle,
    installer_url: String,
) -> Result<String, String> {
    let installer_path = download_launcher_update_installer(&installer_url).await?;
    Command::new(&installer_path)
        .spawn()
        .map_err(|e| format!("فشل تشغيل مثبت التحديث الجديد: {e}"))?;
    app.exit(0);
    Ok(installer_path.to_string_lossy().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_installed_game_paths,
            get_hardware_capabilities,
            get_emulators_status,
            install_emulator_core,
            get_embedded_bios_status,
            pick_and_install_bios,
            pick_and_audit_local_game,
            audit_local_game_file,
            download_verified_catalog_game,
            prepare_and_launch_game,
            check_launcher_updates,
            install_launcher_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Saudi Play Tauri application");
}
