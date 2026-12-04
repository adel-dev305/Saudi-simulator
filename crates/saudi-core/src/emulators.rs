use crate::bios_manager::ConsoleGen;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsPreset {
    /// 720p / 1080p native-fast for entry-level laptops & integrated GPUs
    Performance1080p,
    /// 1440p (2K) 60FPS balanced preset for mid-range gaming PCs
    Balanced1440p,
    /// 2160p (4K) + 16x Anisotropic Filtering + PGXP for high-end GPUs
    Ultra4k,
}

impl GraphicsPreset {
    pub fn upscale_multiplier(self, console: ConsoleGen) -> u32 {
        match (console, self) {
            (ConsoleGen::PS1, GraphicsPreset::Performance1080p) => 3, // ~720p
            (ConsoleGen::PS1, GraphicsPreset::Balanced1440p) => 5,    // ~1080p+
            (ConsoleGen::PS1, GraphicsPreset::Ultra4k) => 9,          // 4K UHD
            (ConsoleGen::PS2, GraphicsPreset::Performance1080p) => 2, // ~720p/1080p
            (ConsoleGen::PS2, GraphicsPreset::Balanced1440p) => 4,    // 1440p 2K
            (ConsoleGen::PS2, GraphicsPreset::Ultra4k) => 6,          // 4K UHD
            (ConsoleGen::PS3, GraphicsPreset::Performance1080p) => 100, // 100% (720p native)
            (ConsoleGen::PS3, GraphicsPreset::Balanced1440p) => 150,    // 1080p
            (ConsoleGen::PS3, GraphicsPreset::Ultra4k) => 300,          // 4K UHD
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
}

/// Generates zero-config emulator configuration content (Vulkan renderer, embedded BIOS path,
/// DualSense/XInput controller auto-binding, fullscreen no-GUI mode) and builds the exact Windows CLI launch command.
pub fn build_emulator_launch_spec(
    console: ConsoleGen,
    emulators_root: &Path,
    bios_root: &Path,
    game_path: &Path,
    preset: GraphicsPreset,
) -> LaunchCommandSpec {
    let scale = preset.upscale_multiplier(console);
    let bios_dir = bios_root.join(console.folder_slug());

    match console {
        ConsoleGen::PS1 => {
            let dir = emulators_root.join("duckstation");
            let exe = dir.join("duckstation-qt-x64-ReleaseLTCG.exe");
            let cfg_path = dir.join("settings.ini");
            let cfg = format!(
                "[Main]\n\
                 SetupWizardIncomplete = false\n\
                 StartFullscreen = true\n\
                 ConfirmPowerOff = false\n\n\
                 [BIOS]\n\
                 SearchDirectory = {}\n\
                 PatchFastBoot = true\n\n\
                 [GPU]\n\
                 Renderer = Vulkan\n\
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
                 Triangle = SDL-0/+Y\n",
                bios_dir.display(),
                scale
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
            }
        }
        ConsoleGen::PS2 => {
            let dir = emulators_root.join("pcsx2");
            let exe = dir.join("pcsx2-qt.exe");
            let cfg_path = dir.join("inis").join("PCSX2.ini");
            let cfg = format!(
                "[UI]\n\
                 SetupWizardIncomplete = false\n\
                 StartFullscreen = true\n\
                 ConfirmShutdown = false\n\n\
                 [Folders]\n\
                 Bios = {}\n\n\
                 [EmuCore]\n\
                 EnableFastBoot = true\n\n\
                 [EmuCore/GS]\n\
                 Renderer = 14\n\
                 upscale_multiplier = {}\n\
                 MaxAnisotropy = 16\n\n\
                 [Pad1]\n\
                 Type = DualShock2\n\
                 Up = SDL-0/DPadUp\n\
                 Down = SDL-0/DPadDown\n\
                 Left = SDL-0/DPadLeft\n\
                 Right = SDL-0/DPadRight\n\
                 Cross = SDL-0/FaceSouth\n\
                 Circle = SDL-0/FaceEast\n\
                 Square = SDL-0/FaceWest\n\
                 Triangle = SDL-0/FaceNorth\n",
                bios_dir.display(),
                scale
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
            }
        }
        ConsoleGen::PS3 => {
            let dir = emulators_root.join("rpcs3");
            let exe = dir.join("rpcs3.exe");
            let cfg_path = dir.join("config.yml");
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
            }
        }
        ConsoleGen::PS4 => {
            let dir = emulators_root.join("shadps4");
            let exe = dir.join("shadPS4.exe");
            let cfg_path = dir.join("user").join("config.toml");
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
            }
        }
    }
}
