use std::fs;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::config::GpuMode;
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareReport {
    pub has_intel_gpu: bool,
    pub has_amd_gpu: bool,
    pub has_nvidia_gpu: bool,
    pub gpu_descriptions: Vec<String>,
    pub recommended_gpu_mode: GpuMode,
    pub is_laptop: bool,
    pub is_vm: bool,
    pub has_battery: bool,
    pub product_name: Option<String>,
    pub chassis_type: Option<String>,
    pub connected_outputs: Vec<String>,
    pub has_touchpad: bool,
    pub has_wifi: bool,
    pub has_bluetooth: bool,
    pub has_pipewire: bool,
    pub power_manager: Option<String>,
}

impl HardwareReport {
    pub fn detect() -> Result<Self> {
        let (mut has_intel, mut has_amd, mut has_nvidia) = (false, false, false);
        let mut gpu_descriptions = Vec::new();

        // 1. Sysfs DRM vendor check (works in minimal environments without pciutils)
        if let Ok(entries) = fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with("card") || name.contains('-') {
                    continue;
                }
                let vendor_path = entry.path().join("device/vendor");
                if let Ok(vendor) = fs::read_to_string(&vendor_path) {
                    match vendor.trim() {
                        "0x8086" => has_intel = true,
                        "0x1002" => has_amd = true,
                        "0x10de" => has_nvidia = true,
                        _ => {}
                    }
                }
            }
        }

        // 2. lspci for human-readable descriptions and fallback vendor detection
        if let Ok(out) = Command::new("lspci").output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let lower = line.to_ascii_lowercase();
                if lower.contains("vga") || lower.contains("3d") || lower.contains("display") {
                    if let Some((_, desc)) = line.split_once(": ") {
                        gpu_descriptions.push(desc.trim().to_string());
                    } else {
                        gpu_descriptions.push(line.trim().to_string());
                    }
                    if lower.contains("intel") {
                        has_intel = true;
                    }
                    if lower.contains("amd") || lower.contains("ati") || lower.contains("radeon") {
                        has_amd = true;
                    }
                    if lower.contains("nvidia") {
                        has_nvidia = true;
                    }
                }
            }
        }

        let has_battery = fs::read_dir("/sys/class/power_supply")
            .ok()
            .map(|it| {
                it.flatten().any(|e| {
                    fs::read_to_string(e.path().join("type"))
                        .map(|t| t.trim().eq_ignore_ascii_case("battery"))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);

        let is_vm = !has_battery && detect_vm(&gpu_descriptions);
        let recommended_gpu_mode = if is_vm && !has_intel && !has_amd && !has_nvidia {
            GpuMode::None
        } else if has_intel && has_nvidia {
            GpuMode::HybridIntelNvidia
        } else if has_intel {
            GpuMode::Intel
        } else if has_amd {
            GpuMode::Amd
        } else if has_nvidia {
            GpuMode::Nvidia
        } else {
            GpuMode::None
        };

        let chassis_type = fs::read_to_string("/sys/devices/virtual/dmi/id/chassis_type")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let is_laptop = has_battery
            || matches!(
                chassis_type.as_deref(),
                Some("8" | "9" | "10" | "11" | "14" | "30" | "31" | "32")
            );
        let product_name = fs::read_to_string("/sys/devices/virtual/dmi/id/product_name")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let connected_outputs = detect_outputs();
        let has_touchpad = fs::read_to_string("/proc/bus/input/devices")
            .map(|s| s.to_ascii_lowercase().contains("touchpad"))
            .unwrap_or(false);
        let has_wifi = Path::new("/sys/class/net")
            .read_dir()
            .ok()
            .map(|it| {
                it.flatten()
                    .any(|e| e.path().join("wireless").is_dir())
            })
            .unwrap_or(false);
        let has_bluetooth = Path::new("/sys/class/bluetooth")
            .read_dir()
            .ok()
            .map(|mut it| it.next().is_some())
            .unwrap_or(false);
        let has_pipewire = command_exists("pipewire");
        let power_manager = if command_exists("powerprofilesctl") {
            Some("power-profiles-daemon".to_string())
        } else if command_exists("tlp") {
            Some("tlp".to_string())
        } else {
            None
        };

        Ok(Self {
            has_intel_gpu: has_intel,
            has_amd_gpu: has_amd,
            has_nvidia_gpu: has_nvidia,
            gpu_descriptions,
            recommended_gpu_mode,
            is_laptop,
            is_vm,
            has_battery,
            product_name,
            chassis_type,
            connected_outputs,
            has_touchpad,
            has_wifi,
            has_bluetooth,
            has_pipewire,
            power_manager,
        })
    }
}

fn detect_vm(gpu_descs: &[String]) -> bool {
    if let Ok(out) = Command::new("systemd-detect-virt").output() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !s.is_empty() && s != "none" {
            return true;
        }
    }
    gpu_descs.iter().any(|g| {
        let l = g.to_ascii_lowercase();
        l.contains("virtio") || l.contains("qxl") || l.contains("vmware") || l.contains("vbox")
    })
}

fn detect_outputs() -> Vec<String> {
    let mut outputs = Vec::new();
    if let Ok(out) = Command::new("hyprctl").args(["monitors", "-j"]).output()
        && out.status.success()
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        && let Some(arr) = val.as_array()
    {
        for item in arr {
            if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                outputs.push(name.to_string());
            }
        }
        if !outputs.is_empty() {
            return outputs;
        }
    }

    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if !fname.starts_with("card") || !fname.contains('-') {
                continue;
            }
            if let Ok(status) = fs::read_to_string(entry.path().join("status"))
                && status.trim() == "connected"
                && let Some((_, conn)) = fname.split_once('-')
            {
                outputs.push(conn.to_string());
            }
        }
    }
    outputs.sort();
    outputs.dedup();
    outputs
}

pub fn command_exists(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(bin);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}
