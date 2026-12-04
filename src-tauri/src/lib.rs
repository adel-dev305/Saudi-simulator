use saudi_core::bios_manager::{provision_and_check_bios, BiosStatusEntry, ConsoleGen};
use saudi_core::downloader::{download_and_audit_game, CatalogGameEntry, VerifiedDownloadOutcome};
use saudi_core::emulators::{build_emulator_launch_spec, GraphicsPreset, LaunchCommandSpec};
use saudi_core::hardware::{inspect_host_hardware, HardwareCapabilities};
use saudi_core::security::quarantine::{run_five_layer_security_audit, SecurityAuditReport};
use std::path::PathBuf;
use std::process::Command;
use tauri::Manager;

fn app_runtime_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    // Support Portable Mode automatically if `portable.flag` exists next to the Windows .exe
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

#[tauri::command]
fn get_hardware_capabilities() -> HardwareCapabilities {
    inspect_host_hardware()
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
    download_and_audit_game(&entry, &quarantine_dir, &games_dir, true).await
}

#[tauri::command]
fn prepare_and_launch_game(
    app: tauri::AppHandle,
    console: ConsoleGen,
    game_path: String,
    preset: GraphicsPreset,
) -> Result<LaunchCommandSpec, String> {
    let root = app_runtime_root(&app)?;
    let emulators_root = root.join("emulators");
    let bios_root = root.join("bios");

    let spec = build_emulator_launch_spec(
        console,
        &emulators_root,
        &bios_root,
        std::path::Path::new(&game_path),
        preset,
    );

    if let Some(parent) = spec.config_file_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating emulator config dir: {e}"))?;
    }
    std::fs::write(&spec.config_file_path, &spec.generated_config_content)
        .map_err(|e| format!("Failed writing auto-generated emulator config: {e}"))?;

    if spec.executable.exists() {
        Command::new(&spec.executable)
            .args(&spec.args)
            .spawn()
            .map_err(|e| format!("Failed launching {}: {e}", console.emulator_name()))?;
    }

    Ok(spec)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_hardware_capabilities,
            get_embedded_bios_status,
            audit_local_game_file,
            download_verified_catalog_game,
            prepare_and_launch_game
        ])
        .run(tauri::generate_context!())
        .expect("error while running Saudi Play Tauri application");
}
