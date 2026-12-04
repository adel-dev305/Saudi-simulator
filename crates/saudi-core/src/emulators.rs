use crate::bios_manager::ConsoleGen;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsPreset {
    Performance1080p,
    Balanced1440p,
    Ultra4k,
}

impl GraphicsPreset {
    pub fn upscale_multiplier(self, console: ConsoleGen) -> u32 {
        match (console, self) {
            (ConsoleGen::PS1, GraphicsPreset::Performance1080p) => 3,
            (ConsoleGen::PS1, GraphicsPreset::Balanced1440p) => 5,
            (ConsoleGen::PS1, GraphicsPreset::Ultra4k) => 9,
            (ConsoleGen::PS2, GraphicsPreset::Performance1080p) => 2,
            (ConsoleGen::PS2, GraphicsPreset::Balanced1440p) => 4,
            (ConsoleGen::PS2, GraphicsPreset::Ultra4k) => 6,
            (ConsoleGen::PS3, GraphicsPreset::Performance1080p) => 100,
            (ConsoleGen::PS3, GraphicsPreset::Balanced1440p) => 150,
            (ConsoleGen::PS3, GraphicsPreset::Ultra4k) => 300,
            (ConsoleGen::PS4, GraphicsPreset::Performance1080p) => 1080,
            (ConsoleGen::PS4, GraphicsPreset::Balanced1440p) => 1440,
            (ConsoleGen::PS4, GraphicsPreset::Ultra4k) => 2160,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchCommandSpec {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub config_file_path: PathBuf,
    pub generated_config_content: String,
    pub launched_process_pid: Option<u32>,
}

/// Locates an installed emulator `.exe` inside `emulators_root/{duckstation,pcsx2,rpcs3,shadps4}`
/// (handling both flat archives and single-subfolder extracted archives).
pub fn find_emulator_executable(console: ConsoleGen, emulators_root: &Path) -> Option<PathBuf> {
    let folder = match console {
        ConsoleGen::PS1 => "duckstation",
        ConsoleGen::PS2 => "pcsx2",
        ConsoleGen::PS3 => "rpcs3",
        ConsoleGen::PS4 => "shadps4",
    };
    let base = emulators_root.join(folder);
    if !base.exists() {
        return None;
    }

    search_exe_recursive(&base, console, 0)
}

fn search_exe_recursive(dir: &Path, console: ConsoleGen, depth: u8) -> Option<PathBuf> {
    if depth > 3 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();

    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            let matched = match console {
                ConsoleGen::PS1 => lower.starts_with("duckstation") && lower.ends_with(".exe") && !lower.contains("nogui"),
                ConsoleGen::PS2 => lower.starts_with("pcsx2") && lower.ends_with(".exe"),
                ConsoleGen::PS3 => lower == "rpcs3.exe",
                ConsoleGen::PS4 => lower == "shadps4.exe",
            };
            if matched {
                return Some(p);
            }
        }
    }

    for sub in subdirs {
        if let Some(found) = search_exe_recursive(&sub, console, depth + 1) {
            return Some(found);
        }
    }
    None
}

/// Ensures single-track raw `.bin` PlayStation 1 games have a companion `.cue` sheet so DuckStation boots immediately.
pub fn ensure_ps1_cue_sheet(game_path: &Path) -> PathBuf {
    let is_bin = game_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("bin"))
        .unwrap_or(false);
    if !is_bin {
        return game_path.to_path_buf();
    }

    let cue_path = game_path.with_extension("cue");
    if !cue_path.exists() {
        if let Some(bin_name) = game_path.file_name().and_then(|n| n.to_str()) {
            let cue_content =
                format!("FILE \"{bin_name}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
            let _ = fs::write(&cue_path, cue_content);
        }
    }
    if cue_path.exists() {
        cue_path
    } else {
        game_path.to_path_buf()
    }
}

/// Generates zero-config emulator configuration content (including Spy vs. Spy SLES-53078 4-player Multitap & Widescreen support)
/// right next to the discovered emulator binary.
pub fn build_emulator_launch_spec(
    console: ConsoleGen,
    emulators_root: &Path,
    bios_root: &Path,
    game_path: &Path,
    preset: GraphicsPreset,
    serial_hint: Option<&str>,
) -> LaunchCommandSpec {
    let scale = preset.upscale_multiplier(console);
    let bios_dir = bios_root.join(console.folder_slug());
    let discovered_exe = find_emulator_executable(console, emulators_root);

    let is_spy_vs_spy = serial_hint
        .map(|s| s.eq_ignore_ascii_case("SLES-53078"))
        .unwrap_or(false);

    match console {
        ConsoleGen::PS1 => {
            let boot_target = ensure_ps1_cue_sheet(game_path);
            let exe = discovered_exe.unwrap_or_else(|| {
                emulators_root
                    .join("duckstation")
                    .join("duckstation-qt-x64-ReleaseLTCG.exe")
            });
            let emu_dir = exe.parent().unwrap_or(emulators_root).to_path_buf();
            let cfg_path = emu_dir.join("settings.ini");
            let cfg = format!(
                "[Main]\n\
                 SettingsVersion = 3\n\
                 SetupWizardIncomplete = false\n\
                 StartFullscreen = true\n\
                 ConfirmPowerOff = false\n\n\
                 [UI]\n\
                 SetupWizardIncomplete = false\n\n\
                 [BIOS]\n\
                 SearchDirectory = {}\n\
                 PatchFastBoot = true\n\n\
                 [GPU]\n\
                 Renderer = Automatic\n\
                 ResolutionScale = {}\n\
                 TextureFilter = Bilinear\n\
                 PGXPEnable = true\n\n\
                 [Pad1]\n\
                 Type = AnalogController\n\
                 Up = SDL-0/DPadUp\n\
                 Down = SDL-0/DPadDown\n\
                 Left = SDL-0/DPadLeft\n\
                 Right = SDL-0/DPadRight\n\
                 Cross = SDL-0/+A\n\
                 Circle = SDL-0/+B\n\
                 Square = SDL-0/+X\n\
                 Triangle = SDL-0/+Y\n\
                 Start = SDL-0/Start\n\
                 Select = SDL-0/Back\n",
                bios_dir.display(),
                scale
            );
            LaunchCommandSpec {
                executable: exe,
                args: vec![
                    "-batch".to_string(),
                    "-fullscreen".to_string(),
                    "--".to_string(),
                    boot_target.to_string_lossy().to_string(),
                ],
                config_file_path: cfg_path,
                generated_config_content: cfg,
                launched_process_pid: None,
            }
        }
        ConsoleGen::PS2 => {
            let exe = discovered_exe
                .unwrap_or_else(|| emulators_root.join("pcsx2").join("pcsx2-qt.exe"));
            let emu_dir = exe.parent().unwrap_or(emulators_root).to_path_buf();
            let cfg_path = emu_dir.join("inis").join("PCSX2.ini");
            let selected_bios_file = detect_primary_ps2_bios_filename(&bios_dir).unwrap_or_default();
            let cfg = format!(
                "[UI]\n\
                 SettingsVersion = 1\n\
                 SetupWizardIncomplete = false\n\
                 StartFullscreen = true\n\
                 ConfirmShutdown = false\n\n\
                 [Folders]\n\
                 Bios = {}\n\n\
                 [Filenames]\n\
                 BIOS = {}\n\n\
                 [EmuCore]\n\
                 EnableFastBoot = true\n\
                 EnableWideScreenPatches = true\n\n\
                 [EmuCore/GS]\n\
                 Renderer = -1\n\
                 upscale_multiplier = {}\n\
                 MaxAnisotropy = 16\n\n\
                 [Pad]\n\
                 MultitapPort1 = {}\n\n\
                 [Pad1]\n\
                 Type = DualShock2\n\
                 Up = SDL-0/DPadUp\n\
                 Down = SDL-0/DPadDown\n\
                 Left = SDL-0/DPadLeft\n\
                 Right = SDL-0/DPadRight\n\
                 Cross = SDL-0/FaceSouth\n\
                 Circle = SDL-0/FaceEast\n\
                 Square = SDL-0/FaceWest\n\
                 Triangle = SDL-0/FaceNorth\n\
                 Start = SDL-0/Start\n\
                 Select = SDL-0/Back\n",
                bios_dir.display(),
                selected_bios_file,
                scale,
                is_spy_vs_spy
            );
            LaunchCommandSpec {
                executable: exe,
                args: vec![
                    "-batch".to_string(),
                    "-fullscreen".to_string(),
                    "--".to_string(),
                    game_path.to_string_lossy().to_string(),
                ],
                config_file_path: cfg_path,
                generated_config_content: cfg,
                launched_process_pid: None,
            }
        }
        ConsoleGen::PS3 => {
            let exe =
                discovered_exe.unwrap_or_else(|| emulators_root.join("rpcs3").join("rpcs3.exe"));
            let emu_dir = exe.parent().unwrap_or(emulators_root).to_path_buf();
            let cfg_path = emu_dir.join("config.yml");
            let cfg = format!(
                "Core:\n\
                 \x20 PPU Decoder: Recompiler (LLVM)\n\
                 \x20 SPU Decoder: Recompiler (LLVM)\n\
                 Video:\n\
                 \x20 Renderer: Vulkan\n\
                 \x20 Resolution: 1280x720\n\
                 \x20 Resolution Scale: {}\n\
                 \x20 Shader Mode: Async with Shader Interpreter\n\
                 \x20 Write Color Buffers: false\n\
                 Miscellaneous:\n\
                 \x20 Start games in fullscreen mode: true\n\
                 \x20 Exit RPCS3 when process finishes: true\n",
                scale
            );
            LaunchCommandSpec {
                executable: exe,
                args: vec![
                    "--no-gui".to_string(),
                    game_path.to_string_lossy().to_string(),
                ],
                config_file_path: cfg_path,
                generated_config_content: cfg,
                launched_process_pid: None,
            }
        }
        ConsoleGen::PS4 => {
            let exe = discovered_exe
                .unwrap_or_else(|| emulators_root.join("shadps4").join("shadPS4.exe"));
            let emu_dir = exe.parent().unwrap_or(emulators_root).to_path_buf();
            let cfg_path = emu_dir.join("user").join("config.toml");
            let (width, height) = match scale {
                1080 => (1920, 1080),
                1440 => (2560, 1440),
                _ => (3840, 2160),
            };
            let cfg = format!(
                "[General]\n\
                 isPS4Pro = {}\n\
                 fullscreen = true\n\
                 sysModulesDir = \"{}\"\n\n\
                 [GPU]\n\
                 screenWidth = {}\n\
                 screenHeight = {}\n\
                 nullGpu = false\n",
                preset == GraphicsPreset::Ultra4k,
                bios_dir.to_string_lossy().replace('\\', "\\\\"),
                width,
                height
            );
            LaunchCommandSpec {
                executable: exe,
                args: vec![game_path.to_string_lossy().to_string()],
                config_file_path: cfg_path,
                generated_config_content: cfg,
                launched_process_pid: None,
            }
        }
    }
}

fn detect_primary_ps2_bios_filename(bios_dir: &Path) -> Option<String> {
    let entries = fs::read_dir(bios_dir).ok()?;
    let mut candidates: Vec<(u64, String)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() {
                return None;
            }
            let name = e.file_name().into_string().ok()?;
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".bin") || lower.ends_with(".rom") || lower.ends_with(".rom0") {
                let len = p.metadata().ok()?.len();
                Some((len, name))
            } else {
                None
            }
        })
        .collect();
    // Main PS2 BIOS image is 4 MiB (~4,194,304 bytes); pick the largest .bin/.rom file
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, name)| name)
}
