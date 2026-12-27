pub mod environment;
pub mod hardware;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::GpuMode;
use crate::error::Result;
pub use environment::EnvironmentReport;
pub use hardware::HardwareReport;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemReport {
    pub hardware: HardwareReport,
    pub environment: EnvironmentReport,
}

impl SystemReport {
    pub fn collect(target_home: &Path, wallpaper_dir: &Path) -> Result<Self> {
        let hardware = HardwareReport::detect()?;
        let environment = EnvironmentReport::detect(target_home, wallpaper_dir)?;
        Ok(Self {
            hardware,
            environment,
        })
    }

    pub fn effective_gpu_mode(&self, requested: GpuMode) -> GpuMode {
        match requested {
            GpuMode::Auto => self.hardware.recommended_gpu_mode,
            other => other,
        }
    }

    pub fn recommended_profile_id(&self) -> &'static str {
        match self.hardware.recommended_gpu_mode {
            GpuMode::HybridIntelNvidia => "full",
            GpuMode::Intel | GpuMode::Amd => {
                if self.hardware.is_vm {
                    "low-end"
                } else {
                    "workstation"
                }
            }
            GpuMode::Nvidia => "workstation",
            GpuMode::None | GpuMode::Auto => "low-end",
        }
    }
}
