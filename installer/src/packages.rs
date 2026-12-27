use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{ComponentManifest, GpuMode};
use crate::detect::EnvironmentReport;
use crate::error::{Result, SetupError};

pub const BOOTLOADER_PACKAGES: &[&str] = &["linux", "grub", "efibootmgr", "os-prober"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageSource {
    Native,
    Aur,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageStatus {
    Missing,
    InstalledUpToDate { version: String },
    InstalledOutdated { current: String, available: String },
    SatisfiedByAlias { alias: String, version: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageEntry {
    pub name: String,
    pub source: PackageSource,
    pub status: PackageStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PackagePlan {
    pub to_install_native: Vec<String>,
    pub to_upgrade_native: Vec<String>,
    pub to_install_aur: Vec<String>,
    pub to_upgrade_aur: Vec<String>,
    pub already_installed: Vec<String>,
    pub skipped_bootloader: Vec<String>,
    pub entries: Vec<PackageEntry>,
}

impl PackagePlan {
    #[allow(dead_code)]
    pub fn total_changes(&self) -> usize {
        self.to_install_native.len()
            + self.to_upgrade_native.len()
            + self.to_install_aur.len()
            + self.to_upgrade_aur.len()
    }
}

pub fn read_package_list(path: &Path) -> Result<Vec<String>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path).map_err(|source| SetupError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect())
}

pub fn classify_packages(
    repo_root: &Path,
    manifest: &ComponentManifest,
    env: &EnvironmentReport,
    gpu_mode: GpuMode,
    include_core: bool,
    include_aur: bool,
    include_gpu: bool,
    skip_bootloader: bool,
    upgrade_existing: bool,
) -> Result<PackagePlan> {
    let mut native_set = BTreeSet::new();
    let mut aur_set = BTreeSet::new();
    let mut plan = PackagePlan::default();

    if include_core {
        for pkg in read_package_list(&repo_root.join("packages/pacman.txt"))? {
            if skip_bootloader && BOOTLOADER_PACKAGES.contains(&pkg.as_str()) {
                plan.skipped_bootloader.push(pkg);
                continue;
            }
            native_set.insert(pkg);
        }
    }

    if include_gpu {
        match gpu_mode {
            GpuMode::Intel => {
                for p in read_package_list(&repo_root.join("packages/gpu-intel.txt"))? {
                    native_set.insert(p);
                }
            }
            GpuMode::Amd => {
                for p in read_package_list(&repo_root.join("packages/gpu-amd.txt"))? {
                    native_set.insert(p);
                }
            }
            GpuMode::Nvidia => {
                native_set.insert("nvidia-open".to_string());
            }
            GpuMode::HybridIntelNvidia => {
                for p in read_package_list(&repo_root.join("packages/gpu-intel.txt"))? {
                    native_set.insert(p);
                }
                for p in read_package_list(&repo_root.join("packages/gpu-nvidia.txt"))? {
                    native_set.insert(p);
                }
            }
            GpuMode::None | GpuMode::Auto => {}
        }
    }

    if include_aur {
        for p in read_package_list(&repo_root.join("packages/aur.txt"))? {
            aur_set.insert(p);
        }
    }

    classify_set(
        native_set,
        PackageSource::Native,
        &manifest.package_aliases,
        &env.installed_packages,
        &env.outdated_packages,
        upgrade_existing,
        &mut plan,
    );
    classify_set(
        aur_set,
        PackageSource::Aur,
        &manifest.package_aliases,
        &env.installed_packages,
        &env.aur_outdated_packages,
        upgrade_existing,
        &mut plan,
    );

    Ok(plan)
}

fn classify_set(
    pkgs: BTreeSet<String>,
    source: PackageSource,
    aliases: &BTreeMap<String, Vec<String>>,
    installed: &BTreeMap<String, String>,
    outdated: &BTreeMap<String, String>,
    upgrade_existing: bool,
    plan: &mut PackagePlan,
) {
    for pkg in pkgs {
        let status = if let Some(ver) = installed.get(&pkg) {
            if let Some(new_ver) = outdated.get(&pkg) {
                PackageStatus::InstalledOutdated {
                    current: ver.clone(),
                    available: new_ver.clone(),
                }
            } else {
                PackageStatus::InstalledUpToDate {
                    version: ver.clone(),
                }
            }
        } else if let Some(alt_list) = aliases.get(&pkg) {
            if let Some((alias, ver)) = alt_list
                .iter()
                .find_map(|a| installed.get(a).map(|v| (a.clone(), v.clone())))
            {
                PackageStatus::SatisfiedByAlias {
                    alias,
                    version: ver,
                }
            } else {
                PackageStatus::Missing
            }
        } else {
            PackageStatus::Missing
        };

        match &status {
            PackageStatus::Missing => match source {
                PackageSource::Native => plan.to_install_native.push(pkg.clone()),
                PackageSource::Aur => plan.to_install_aur.push(pkg.clone()),
            },
            PackageStatus::InstalledOutdated { .. } if upgrade_existing => match source {
                PackageSource::Native => plan.to_upgrade_native.push(pkg.clone()),
                PackageSource::Aur => plan.to_upgrade_aur.push(pkg.clone()),
            },
            PackageStatus::InstalledUpToDate { .. }
            | PackageStatus::InstalledOutdated { .. }
            | PackageStatus::SatisfiedByAlias { .. } => {
                plan.already_installed.push(pkg.clone());
            }
        }

        plan.entries.push(PackageEntry {
            name: pkg,
            source: source.clone(),
            status,
        });
    }
}
