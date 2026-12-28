use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ComponentDef, ComponentManifest, GpuMode, HardwareGate, Privilege, UserPreferences,
};
use crate::detect::SystemReport;
use crate::error::{Result, SetupError};
use crate::packages::{PackagePlan, classify_packages};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepAction {
    InstallNativePackages { packages: Vec<String> },
    UpgradeNativePackages { packages: Vec<String> },
    InstallAurPackages { packages: Vec<String> },
    UpgradeAurPackages { packages: Vec<String> },
    DeployConfigs { component_id: String, paths: Vec<String> },
    ApplyGpuHelpers,
    ApplyPersonalFiles,
    DownloadStarterVideos,
    BuildVaWall,
    InstallOpenWhisprHelper,
    DownloadOpenWhisprApp,
    InstallIsle,
    InstallOpenCode,
    SetupWallpapers,
    ApplyCaelestiaState,
    LoadGnomeDconf,
    EnableLocationTimer,
    EnableSystemServices,
    InstallUinputRule,
    AddInputGroup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    pub id: String,
    pub label: String,
    pub component_id: String,
    pub privilege: Privilege,
    pub action: StepAction,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPlan {
    pub profile_id: String,
    pub gpu_mode: GpuMode,
    pub resolved_components: Vec<String>,
    pub package_plan: PackagePlan,
    pub steps: Vec<PlanStep>,
    pub warnings: Vec<String>,
}

impl InstallPlan {
    pub fn user_step_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.skip_reason.is_none() && s.privilege == Privilege::User)
            .count()
    }

    pub fn elevated_step_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.skip_reason.is_none() && s.privilege == Privilege::Elevated)
            .count()
    }

    #[allow(dead_code)]
    pub fn active_steps(&self) -> usize {
        self.steps.iter().filter(|s| s.skip_reason.is_none()).count()
    }
}

pub fn gate_matches(gate: HardwareGate, gpu_mode: GpuMode, is_laptop: bool) -> bool {
    match gate {
        HardwareGate::Any => true,
        HardwareGate::DetectedGpu => gpu_mode != GpuMode::None,
        HardwareGate::IntelOrHybrid => gpu_mode.has_intel(),
        HardwareGate::HybridNvidia => gpu_mode == GpuMode::HybridIntelNvidia,
        HardwareGate::Laptop => is_laptop,
    }
}

/// Resolve dependencies topologically and validate conflicts.
pub fn resolve_components(
    manifest: &ComponentManifest,
    selected: &BTreeSet<String>,
    gpu_mode: GpuMode,
    is_laptop: bool,
) -> Result<(Vec<String>, Vec<String>)> {
    let mut warnings = Vec::new();
    let mut enabled: BTreeSet<String> = selected.clone();

    // Ensure required components are always included
    for c in &manifest.components {
        if c.required {
            enabled.insert(c.id.clone());
        }
    }

    // Check conflicts
    for id in &enabled {
        if let Some(def) = manifest.by_id(id) {
            for conf in &def.conflicts_with {
                if enabled.contains(conf) {
                    return Err(SetupError::ComponentConflict(id.clone(), conf.clone()));
                }
            }
        }
    }

    // Topological sort with automatic dependency pulling
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut ordered = Vec::new();

    fn visit(
        id: &str,
        manifest: &ComponentManifest,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
        ordered: &mut Vec<String>,
    ) -> Result<()> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_string()) {
            return Err(SetupError::DependencyCycle(id.to_string()));
        }
        let def = manifest
            .by_id(id)
            .ok_or_else(|| SetupError::UnknownComponent(id.to_string(), "selection".into()))?;
        for dep in &def.depends_on {
            visit(dep, manifest, visiting, visited, ordered)?;
        }
        visiting.remove(id);
        visited.insert(id.to_string());
        ordered.push(id.to_string());
        Ok(())
    }

    for id in enabled {
        visit(&id, manifest, &mut visiting, &mut visited, &mut ordered)?;
    }

    // Warn & drop components whose hardware gate doesn't match
    let mut filtered = Vec::new();
    for id in ordered {
        if let Some(def) = manifest.by_id(&id) {
            if !gate_matches(def.hardware_gate, gpu_mode, is_laptop) {
                warnings.push(format!(
                    "Skipped '{}' (not applicable for GPU mode '{}')",
                    def.name,
                    gpu_mode.as_str()
                ));
                continue;
            }
            filtered.push(id);
        }
    }
    Ok((filtered, warnings))
}

pub fn build_plan(
    repo_root: &Path,
    manifest: &ComponentManifest,
    profile_id: &str,
    selected: &BTreeSet<String>,
    report: &SystemReport,
    prefs: &UserPreferences,
) -> Result<InstallPlan> {
    let gpu_mode = report.effective_gpu_mode(prefs.gpu_mode);
    let (resolved, mut warnings) = resolve_components(
        manifest,
        selected,
        gpu_mode,
        report.hardware.is_laptop,
    )?;

    let has = |id: &str| resolved.iter().any(|c| c == id);

    let package_plan = classify_packages(
        repo_root,
        manifest,
        &report.environment,
        gpu_mode,
        has("core_packages") && !prefs.skip_packages,
        has("aur_packages") && !prefs.skip_packages,
        has("gpu_drivers") && !prefs.skip_packages,
        prefs.skip_bootloader_pkgs,
        prefs.upgrade_outdated_packages,
    )?;

    if !package_plan.skipped_bootloader.is_empty() {
        warnings.push(format!(
            "Skipping kernel/bootloader packages: {}",
            package_plan.skipped_bootloader.join(", ")
        ));
    }

    let mut steps = Vec::new();

    // 1. Packages (elevated)
    if has("core_packages") || has("gpu_drivers") {
        let skip_reason = if prefs.skip_packages {
            Some("skipped by --skip-packages / preference".into())
        } else {
            None
        };
        if !package_plan.to_install_native.is_empty() || prefs.skip_packages {
            steps.push(PlanStep {
                id: "pkg_native_install".into(),
                label: format!(
                    "Install {} missing native package(s) ({} already installed)",
                    package_plan.to_install_native.len(),
                    package_plan.already_installed.len()
                ),
                component_id: "core_packages".into(),
                privilege: Privilege::Elevated,
                action: StepAction::InstallNativePackages {
                    packages: package_plan.to_install_native.clone(),
                },
                skip_reason: skip_reason.clone().or_else(|| {
                    if package_plan.to_install_native.is_empty() {
                        Some("all native packages already installed".into())
                    } else {
                        None
                    }
                }),
            });
        }
        if !package_plan.to_upgrade_native.is_empty() && !prefs.skip_packages {
            steps.push(PlanStep {
                id: "pkg_native_upgrade".into(),
                label: format!(
                    "Upgrade {} outdated native package(s)",
                    package_plan.to_upgrade_native.len()
                ),
                component_id: "core_packages".into(),
                privilege: Privilege::Elevated,
                action: StepAction::UpgradeNativePackages {
                    packages: package_plan.to_upgrade_native.clone(),
                },
                skip_reason: None,
            });
        }
    }

    if has("aur_packages") && !prefs.skip_packages {
        if !package_plan.to_install_aur.is_empty() {
            steps.push(PlanStep {
                id: "pkg_aur_install".into(),
                label: format!(
                    "Install {} missing AUR package(s)",
                    package_plan.to_install_aur.len()
                ),
                component_id: "aur_packages".into(),
                privilege: Privilege::Elevated,
                action: StepAction::InstallAurPackages {
                    packages: package_plan.to_install_aur.clone(),
                },
                skip_reason: None,
            });
        }
        if !package_plan.to_upgrade_aur.is_empty() {
            steps.push(PlanStep {
                id: "pkg_aur_upgrade".into(),
                label: format!(
                    "Upgrade {} outdated AUR package(s)",
                    package_plan.to_upgrade_aur.len()
                ),
                component_id: "aur_packages".into(),
                privilege: Privilege::Elevated,
                action: StepAction::UpgradeAurPackages {
                    packages: package_plan.to_upgrade_aur.clone(),
                },
                skip_reason: None,
            });
        }
    }

    // 2. Optional app installs
    if has("opencode_app") {
        let already = report.environment.has_opencode;
        steps.push(PlanStep {
            id: "opt_opencode".into(),
            label: "Install opencode from Arch extra repository".into(),
            component_id: "opencode_app".into(),
            privilege: Privilege::Elevated,
            action: StepAction::InstallOpenCode,
            skip_reason: if already {
                Some("opencode already installed".into())
            } else {
                None
            },
        });
    }

    if has("openwhispr_app") {
        let already = report.environment.existing_openwhispr_appimage.is_some()
            || prefs.openwhispr_appimage.is_some();
        steps.push(PlanStep {
            id: "opt_openwhispr_dl".into(),
            label: "Download latest OpenWhispr x86_64 AppImage (~550 MiB)".into(),
            component_id: "openwhispr_app".into(),
            privilege: Privilege::User,
            action: StepAction::DownloadOpenWhisprApp,
            skip_reason: if already {
                Some("OpenWhispr AppImage already present".into())
            } else {
                None
            },
        });
    }

    if has("isle_extension") {
        steps.push(PlanStep {
            id: "opt_isle".into(),
            label: "Download & install Isle GNOME extension (official get.sh)".into(),
            component_id: "isle_extension".into(),
            privilege: Privilege::User,
            action: StepAction::InstallIsle,
            skip_reason: if report.environment.has_isle_extension {
                Some("Isle extension already installed".into())
            } else {
                None
            },
        });
    }

    // 3. Config deployment steps (user-level)
    for id in &resolved {
        let Some(def) = manifest.by_id(id) else {
            continue;
        };
        if !def.config_paths.is_empty() {
            steps.push(PlanStep {
                id: format!("cfg_{id}"),
                label: format!("Deploy {} configs ({} path(s))", def.name, def.config_paths.len()),
                component_id: def.id.clone(),
                privilege: Privilege::User,
                action: StepAction::DeployConfigs {
                    component_id: def.id.clone(),
                    paths: def.config_paths.clone(),
                },
                skip_reason: None,
            });
        }
    }

    if has("hyprland_caelestia") {
        steps.push(PlanStep {
            id: "caelestia_state".into(),
            label: "Install Caelestia theme state & fallback background".into(),
            component_id: "hyprland_caelestia".into(),
            privilege: Privilege::User,
            action: StepAction::ApplyCaelestiaState,
            skip_reason: None,
        });
    }

    if has("gpu_helpers") {
        steps.push(PlanStep {
            id: "gpu_helpers".into(),
            label: format!("Configure GPU helpers for '{}'", gpu_mode.as_str()),
            component_id: "gpu_helpers".into(),
            privilege: Privilege::User,
            action: StepAction::ApplyGpuHelpers,
            skip_reason: None,
        });
    }

    if has("va_wall") {
        let existing_vids =
            crate::detect::environment::count_media_files(&prefs.live_wallpaper_dir, false);
        let skip_dl = if existing_vids > 0 {
            Some(format!(
                "{existing_vids} video(s) already present in {}",
                prefs.live_wallpaper_dir.display()
            ))
        } else if !prefs.download_starter_videos {
            Some("opt-in not selected (--download-starter-videos)".into())
        } else if manifest.meta.starter_videos_url.is_none() {
            Some("no starter_videos_url configured".into())
        } else {
            None
        };
        steps.push(PlanStep {
            id: "va_wall_starter_videos".into(),
            label: format!(
                "Download starter live videos (~179 MB -> {})",
                prefs.live_wallpaper_dir.display()
            ),
            component_id: "va_wall".into(),
            privilege: Privilege::User,
            action: StepAction::DownloadStarterVideos,
            skip_reason: skip_dl,
        });
        steps.push(PlanStep {
            id: "va_wall_build".into(),
            label: "Build & enable va-wall v0.9.0 (Intel VA-API live wallpapers)".into(),
            component_id: "va_wall".into(),
            privilege: Privilege::User,
            action: StepAction::BuildVaWall,
            skip_reason: None,
        });
    }

    if has("openwhispr_helper") {
        steps.push(PlanStep {
            id: "openwhispr_helper".into(),
            label: "Install OpenWhispr toggle helper, Hyprland binds & icon".into(),
            component_id: "openwhispr_helper".into(),
            privilege: Privilege::User,
            action: StepAction::InstallOpenWhisprHelper,
            skip_reason: None,
        });
    }

    if has("wallpapers") {
        steps.push(PlanStep {
            id: "wallpapers".into(),
            label: format!(
                "Configure static wallpapers ({} -> {})",
                prefs.wallpaper_action.as_str(),
                prefs.wallpaper_dir.display()
            ),
            component_id: "wallpapers".into(),
            privilege: Privilege::User,
            action: StepAction::SetupWallpapers,
            skip_reason: if prefs.wallpaper_action == crate::config::WallpaperAction::Skip {
                Some("static wallpapers set to skip".into())
            } else {
                None
            },
        });
    }

    if has("personal_git") || has("personal_avatar") {
        steps.push(PlanStep {
            id: "personal_files".into(),
            label: format!(
                "Personal files (git={}, avatar={})",
                prefs.git_mode.as_str(),
                prefs.face_mode.as_str()
            ),
            component_id: "personal_git".into(),
            privilege: Privilege::User,
            action: StepAction::ApplyPersonalFiles,
            skip_reason: if prefs.git_mode == crate::config::PersonalFileMode::Skip
                && prefs.face_mode == crate::config::PersonalFileMode::Skip
            {
                Some("preserving existing ~/.gitconfig and ~/.face".into())
            } else {
                None
            },
        });
    }

    if has("location_timer") {
        steps.push(PlanStep {
            id: "location_timer".into(),
            label: "Configure GeoClue weather location timer".into(),
            component_id: "location_timer".into(),
            privilege: Privilege::User,
            action: StepAction::EnableLocationTimer,
            skip_reason: if !prefs.enable_location_timer {
                Some("installed disabled (enable via: caelestia-location on)".into())
            } else {
                None
            },
        });
    }

    if has("gnome_desktop") {
        steps.push(PlanStep {
            id: "gnome_dconf".into(),
            label: "Load curated GNOME dconf settings".into(),
            component_id: "gnome_desktop".into(),
            privilege: Privilege::User,
            action: StepAction::LoadGnomeDconf,
            skip_reason: if prefs.skip_dconf {
                Some("skipped by --skip-dconf".into())
            } else if !report.environment.has_dconf {
                Some("dconf not installed".into())
            } else {
                None
            },
        });
    }

    // 4. System-level services (elevated)
    if has("system_services") {
        let svc_label = if gpu_mode.has_nvidia() {
            "Enable system services (NetworkManager, Bluetooth, GDM, timesyncd, NVIDIA)"
        } else {
            "Enable system services (NetworkManager, Bluetooth, GDM, timesyncd)"
        };
        steps.push(PlanStep {
            id: "sys_services".into(),
            label: svc_label.into(),
            component_id: "system_services".into(),
            privilege: Privilege::Elevated,
            action: StepAction::EnableSystemServices,
            skip_reason: if prefs.skip_system {
                Some("skipped by --skip-system".into())
            } else {
                None
            },
        });
        if has("openwhispr_helper") {
            steps.push(PlanStep {
                id: "sys_uinput".into(),
                label: "Install /etc/udev/rules.d/99-uinput.rules".into(),
                component_id: "system_services".into(),
                privilege: Privilege::Elevated,
                action: StepAction::InstallUinputRule,
                skip_reason: if prefs.skip_system {
                    Some("skipped by --skip-system".into())
                } else {
                    None
                },
            });
        }
        if prefs.add_input_group {
            steps.push(PlanStep {
                id: "sys_input_group".into(),
                label: format!("Add {} to 'input' group", report.environment.username),
                component_id: "system_services".into(),
                privilege: Privilege::Elevated,
                action: StepAction::AddInputGroup,
                skip_reason: if prefs.skip_system {
                    Some("skipped by --skip-system".into())
                } else if report.environment.in_input_group {
                    Some("user already in 'input' group".into())
                } else {
                    None
                },
            });
        }
    }

    Ok(InstallPlan {
        profile_id: profile_id.to_string(),
        gpu_mode,
        resolved_components: resolved,
        package_plan,
        steps,
        warnings,
    })
}

#[allow(dead_code)]
fn _unused_component_def(_: &ComponentDef) {}
