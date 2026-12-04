use crate::emulators::GraphicsPreset;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareCapabilities {
    pub os_name: String,
    pub arch: String,
    pub logical_cores: usize,
    pub avx2_supported: bool,
    pub recommended_preset: GraphicsPreset,
    pub ps1_ready: bool,
    pub ps2_ready: bool,
    pub ps3_ready: bool,
    pub ps4_ready: bool,
    pub summary_ar: String,
}

/// Inspects the host CPU and OS capabilities to determine AVX2 support (required by RPCS3 & shadPS4)
/// and recommend the optimal automatic graphics preset on Windows 10 & Windows 11.
pub fn inspect_host_hardware() -> HardwareCapabilities {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx2_supported = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx2_supported = false;

    let recommended_preset = if logical_cores >= 12 && avx2_supported {
        GraphicsPreset::Ultra4k
    } else if logical_cores >= 6 && avx2_supported {
        GraphicsPreset::Balanced1440p
    } else {
        GraphicsPreset::Performance1080p
    };

    let ps1_ready = true;
    let ps2_ready = logical_cores >= 4;
    let ps3_ready = logical_cores >= 6 && avx2_supported;
    let ps4_ready = logical_cores >= 8 && avx2_supported;

    let summary_ar = if ps4_ready {
        format!(
            "جهازك قوي ({logical_cores} مسار معالجة + دعم AVX2) ومؤهل لتشغيل جميع الأجيال من PS1 حتى PS4 بسلاسة!"
        )
    } else if ps3_ready {
        format!(
            "جهازك متوسط-قوي ({logical_cores} مسارات + AVX2) ويشغل PS1 و PS2 و PS3 بكفاءة ممتازة."
        )
    } else {
        format!(
            "جهازك مناسب لتشغيل PS1 و PS2 بسلاسة (يُنصح بمعالج يدعم AVX2 و8 مسارات لتشغيل PS3/PS4)."
        )
    };

    HardwareCapabilities {
        os_name: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logical_cores,
        avx2_supported,
        recommended_preset,
        ps1_ready,
        ps2_ready,
        ps3_ready,
        ps4_ready,
        summary_ar,
    }
}
