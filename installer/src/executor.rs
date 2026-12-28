use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::Utc;
use walkdir::WalkDir;

use crate::backup::BackupSession;
use crate::config::{ComponentManifest, UserPreferences, WallpaperAction};
use crate::deploy::{
    FileSyncOutcome, apply_autostart, apply_browser_mime, apply_caelestia_state,
    apply_gpu_helpers, apply_optional_desktop_entries, apply_personal_files, deploy_home_rel,
};
use crate::detect::SystemReport;
use crate::detect::hardware::command_exists;
use crate::error::Result;
use crate::optional_apps::{
    download_openwhispr_appimage, download_starter_videos, install_isle_extension,
    install_opencode_package, install_openwhispr_helper, install_va_wall,
};
use crate::planner::{InstallPlan, StepAction};
use crate::services::{
    add_user_to_input_group, disable_user_unit, enable_system_services, enable_user_unit,
    install_uinput_rule, load_gnome_dconf,
};
use crate::state::InstallState;

#[derive(Debug, Clone)]
pub enum StepEventKind {
    Started,
    Completed(String),
    Skipped(String),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct StepEvent {
    pub index: usize,
    pub total: usize,
    #[allow(dead_code)]
    pub step_id: String,
    pub label: String,
    pub kind: StepEventKind,
}

#[derive(Debug, Clone)]
pub struct ExecutionSummary {
    pub completed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub backup_path: Option<PathBuf>,
    pub backup_id: String,
    pub errors: Vec<String>,
}

pub fn execute_plan<F>(
    repo_root: &Path,
    target_home: &Path,
    manifest: &ComponentManifest,
    plan: &InstallPlan,
    report: &SystemReport,
    prefs: &UserPreferences,
    mut on_event: F,
) -> Result<ExecutionSummary>
where
    F: FnMut(StepEvent),
{
    let username = report.environment.username.clone();
    let mut state = InstallState::load(target_home)?;
    let mut backup = BackupSession::new(
        target_home,
        &format!("install profile '{}'", plan.profile_id),
        prefs.dry_run,
    );
    if !prefs.dry_run {
        state.in_progress = true;
        state.save(target_home)?;
    }

    let mut completed = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut errors = Vec::new();
    let mut resolved_appimage = prefs
        .openwhispr_appimage
        .clone()
        .or_else(|| report.environment.existing_openwhispr_appimage.clone());
    let va_wall_enabled = plan.resolved_components.iter().any(|c| c == "va_wall");
    let total = plan.steps.len();

    for (idx, step) in plan.steps.iter().enumerate() {
        if let Some(reason) = &step.skip_reason {
            skipped += 1;
            state.record_journal(&step.id, &step.label, "skipped");
            on_event(StepEvent {
                index: idx + 1,
                total,
                step_id: step.id.clone(),
                label: step.label.clone(),
                kind: StepEventKind::Skipped(reason.clone()),
            });
            continue;
        }

        on_event(StepEvent {
            index: idx + 1,
            total,
            step_id: step.id.clone(),
            label: step.label.clone(),
            kind: StepEventKind::Started,
        });

        let result: Result<String> = match &step.action {
            StepAction::InstallNativePackages { packages } => {
                run_pacman_install(packages, prefs.dry_run, "install")
            }
            StepAction::UpgradeNativePackages { packages } => {
                run_pacman_install(packages, prefs.dry_run, "upgrade")
            }
            StepAction::InstallAurPackages { packages } => {
                run_aur_install(packages, prefs.dry_run, "install")
            }
            StepAction::UpgradeAurPackages { packages } => {
                run_aur_install(packages, prefs.dry_run, "upgrade")
            }
            StepAction::InstallOpenCode => install_opencode_package(prefs.dry_run),
            StepAction::DownloadOpenWhisprApp => {
                match download_openwhispr_appimage(target_home, prefs.dry_run)? {
                    Some(p) => {
                        let msg = format!("Downloaded {}", p.display());
                        resolved_appimage = Some(p);
                        Ok(msg)
                    }
                    None => Ok(if prefs.dry_run {
                        "[dry-run] would download latest OpenWhispr x86_64 AppImage".into()
                    } else {
                        "OpenWhispr AppImage download skipped/unavailable".into()
                    }),
                }
            }
            StepAction::InstallIsle => install_isle_extension(prefs.dry_run),
            StepAction::DeployConfigs {
                component_id,
                paths,
            } => {
                let mut counts = (0usize, 0usize, 0usize, 0usize); // ok, new, upd, preserved
                for rel in paths {
                    let res = deploy_home_rel(
                        repo_root,
                        target_home,
                        rel,
                        &username,
                        prefs.preserve_local_changes,
                        va_wall_enabled,
                        &prefs.wallpaper_dir,
                        &mut backup,
                        &mut state,
                        prefs.dry_run,
                    )?;
                    for (_, outcome) in res {
                        match outcome {
                            FileSyncOutcome::UpToDate => counts.0 += 1,
                            FileSyncOutcome::Created => counts.1 += 1,
                            FileSyncOutcome::Updated => counts.2 += 1,
                            FileSyncOutcome::PreservedLocal => counts.3 += 1,
                        }
                    }
                }
                if component_id == "themes_appearance" {
                    apply_browser_mime(
                        repo_root,
                        target_home,
                        prefs.browser,
                        &mut backup,
                        prefs.dry_run,
                    )?;
                }
                if component_id == "desktop_apps_configs" {
                    apply_autostart(repo_root, target_home, prefs.dry_run)?;
                    apply_optional_desktop_entries(repo_root, target_home, prefs.dry_run)?;
                }
                Ok(format!(
                    "{} new, {} updated, {} up-to-date, {} preserved",
                    counts.1, counts.2, counts.0, counts.3
                ))
            }
            StepAction::ApplyCaelestiaState => apply_caelestia_state(
                repo_root,
                target_home,
                prefs.force_theme,
                &mut backup,
                prefs.dry_run,
            ),
            StepAction::ApplyGpuHelpers => apply_gpu_helpers(
                repo_root,
                target_home,
                &username,
                plan.gpu_mode,
                prefs.preserve_local_changes,
                &mut backup,
                &mut state,
                prefs.dry_run,
            ),
            StepAction::DownloadStarterVideos => {
                if let Some(url) = manifest.meta.starter_videos_url.as_deref() {
                    download_starter_videos(url, &prefs.live_wallpaper_dir, prefs.dry_run)
                } else {
                    Ok("No starter video URL configured".into())
                }
            }
            StepAction::BuildVaWall => {
                let output_name = if prefs.va_wall_output.is_empty() {
                    report
                        .hardware
                        .connected_outputs
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "eDP-1".into())
                } else {
                    prefs.va_wall_output.clone()
                };
                install_va_wall(
                    repo_root,
                    target_home,
                    &username,
                    &prefs.live_wallpaper_dir,
                    &output_name,
                    prefs.rebuild_va_wall,
                    &mut backup,
                    &mut state,
                    prefs.dry_run,
                )
            }
            StepAction::InstallOpenWhisprHelper => install_openwhispr_helper(
                repo_root,
                target_home,
                &username,
                resolved_appimage.as_deref(),
                &mut backup,
                &mut state,
                prefs.dry_run,
            ),
            StepAction::SetupWallpapers => {
                setup_wallpapers(repo_root, target_home, prefs, &mut backup)
            }
            StepAction::ApplyPersonalFiles => {
                apply_personal_files(repo_root, target_home, prefs, &mut backup, prefs.dry_run)?;
                Ok("Updated personal files per preferences".into())
            }
            StepAction::EnableLocationTimer => {
                if prefs.enable_location_timer {
                    if !prefs.dry_run {
                        let sdir = target_home.join(".local/state/caelestia-location");
                        fs::create_dir_all(&sdir).ok();
                        let _ = fs::write(sdir.join("enabled"), "");
                    }
                    enable_user_unit(
                        target_home,
                        "caelestia-location.timer",
                        "timers.target",
                        prefs.dry_run,
                    )?;
                    Ok("Enabled caelestia-location.timer".into())
                } else {
                    disable_user_unit(
                        target_home,
                        "caelestia-location.timer",
                        "timers.target",
                        prefs.dry_run,
                    )?;
                    Ok("Left caelestia-location.timer disabled".into())
                }
            }
            StepAction::LoadGnomeDconf => {
                let fallback = target_home
                    .join(".local/share/backgrounds")
                    .join(
                        Path::new(&manifest.meta.fallback_background)
                            .file_name()
                            .unwrap_or_default(),
                    );
                let gwall = resolve_wallpaper(
                    &prefs.wallpaper_dir,
                    &manifest.meta.default_gnome_wallpaper,
                    prefs.wallpaper_action != WallpaperAction::Skip,
                    &fallback,
                );
                let glock = resolve_wallpaper(
                    &prefs.wallpaper_dir,
                    "cyberpunk.png",
                    prefs.wallpaper_action != WallpaperAction::Skip,
                    &gwall,
                );
                let enable_isle = target_home
                    .join(".local/share/gnome-shell/extensions/isle@zickrian.github.io")
                    .is_dir();
                load_gnome_dconf(
                    repo_root,
                    target_home,
                    &gwall,
                    &glock,
                    enable_isle,
                    prefs.dry_run,
                )
            }
            StepAction::EnableSystemServices => enable_system_services(plan.gpu_mode, prefs.dry_run),
            StepAction::InstallUinputRule => install_uinput_rule(repo_root, prefs.dry_run),
            StepAction::AddInputGroup => add_user_to_input_group(&username, prefs.dry_run),
        };

        match result {
            Ok(msg) => {
                completed += 1;
                state.record_journal(&step.id, &step.label, "completed");
                on_event(StepEvent {
                    index: idx + 1,
                    total,
                    step_id: step.id.clone(),
                    label: step.label.clone(),
                    kind: StepEventKind::Completed(msg),
                });
            }
            Err(err) => {
                failed += 1;
                let msg = err.to_string();
                errors.push(format!("{}: {}", step.label, msg));
                state.record_journal(&step.id, &step.label, "failed");
                on_event(StepEvent {
                    index: idx + 1,
                    total,
                    step_id: step.id.clone(),
                    label: step.label.clone(),
                    kind: StepEventKind::Failed(msg),
                });
            }
        }
    }

    let backup_path = backup.finalize()?;
    if !prefs.dry_run {
        state.in_progress = false;
        state.last_profile = Some(plan.profile_id.clone());
        state.last_gpu_mode = Some(plan.gpu_mode.as_str().to_string());
        if backup_path.is_some() {
            state.last_backup_id = Some(backup.id.clone());
        }
        state.last_repo_commit = git_head_commit(repo_root);
        state.last_run_at = Some(Utc::now());
        state.installed_components = plan.resolved_components.clone();
        state.save(target_home)?;
    }

    Ok(ExecutionSummary {
        completed,
        skipped,
        failed,
        backup_path,
        backup_id: backup.id,
        errors,
    })
}

fn run_pacman_install(pkgs: &[String], dry_run: bool, verb: &str) -> Result<String> {
    if pkgs.is_empty() {
        return Ok(format!("Nothing to {verb}"));
    }
    if dry_run {
        return Ok(format!(
            "[dry-run] would {verb} {} native package(s): {}",
            pkgs.len(),
            pkgs.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    let mut cmd = Command::new("sudo");
    cmd.args(["pacman", "-S", "--noconfirm"]);
    if verb == "install" {
        cmd.arg("--needed");
    }
    cmd.args(pkgs);
    let status = cmd.status()?;
    if !status.success() {
        return Err(crate::error::SetupError::CommandFailed {
            cmd: format!("sudo pacman -S ({verb} {} pkgs)", pkgs.len()),
            status: status.to_string(),
            stderr: String::new(),
        });
    }
    Ok(format!("{verb}ed {} native package(s)", pkgs.len()))
}

fn run_aur_install(pkgs: &[String], dry_run: bool, verb: &str) -> Result<String> {
    if pkgs.is_empty() {
        return Ok(format!("Nothing to {verb}"));
    }
    if dry_run {
        return Ok(format!(
            "[dry-run] would {verb} {} AUR package(s): {}",
            pkgs.len(),
            pkgs.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    if !command_exists("yay") {
        // Bootstrap yay
        let _ = Command::new("sudo")
            .args(["pacman", "-S", "--needed", "--noconfirm", "base-devel", "git"])
            .status()?;
        let tmp = std::env::temp_dir().join(format!("yay-bootstrap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cloned = Command::new("git")
            .args(["clone", "https://aur.archlinux.org/yay.git"])
            .arg(&tmp)
            .status()?;
        if !cloned.success() {
            return Err(crate::error::SetupError::CommandFailed {
                cmd: "git clone yay".into(),
                status: cloned.to_string(),
                stderr: String::new(),
            });
        }
        let built = Command::new("makepkg")
            .args(["-si", "--noconfirm"])
            .current_dir(&tmp)
            .status()?;
        let _ = fs::remove_dir_all(&tmp);
        if !built.success() {
            return Err(crate::error::SetupError::CommandFailed {
                cmd: "makepkg yay".into(),
                status: built.to_string(),
                stderr: String::new(),
            });
        }
    }
    let mut cmd = Command::new("yay");
    cmd.args(["-S", "--noconfirm"]);
    if verb == "install" {
        cmd.arg("--needed");
    }
    cmd.args(pkgs);
    let status = cmd.status()?;
    if !status.success() {
        return Err(crate::error::SetupError::CommandFailed {
            cmd: format!("yay -S ({verb} {} pkgs)", pkgs.len()),
            status: status.to_string(),
            stderr: String::new(),
        });
    }
    Ok(format!("{verb}ed {} AUR package(s)", pkgs.len()))
}

fn setup_wallpapers(
    _repo_root: &Path,
    target_home: &Path,
    prefs: &UserPreferences,
    backup: &mut BackupSession,
) -> Result<String> {
    match prefs.wallpaper_action {
        WallpaperAction::Skip => Ok("Skipped static wallpaper pack".into()),
        WallpaperAction::Existing => {
            if prefs.wallpaper_dir.is_dir() && !prefs.dry_run {
                link_pictures_wallpapers(target_home, &prefs.wallpaper_dir, backup)?;
            }
            Ok(format!(
                "Linked existing wallpaper folder: {}",
                prefs.wallpaper_dir.display()
            ))
        }
        WallpaperAction::Clone => {
            if prefs.dry_run {
                return Ok(format!(
                    "[dry-run] would clone wallpaper repo to {}",
                    prefs.wallpaper_dir.display()
                ));
            }
            if !prefs.wallpaper_dir.join(".git").is_dir() {
                if let Some(parent) = prefs.wallpaper_dir.parent() {
                    fs::create_dir_all(parent)?;
                }
                let status = Command::new("git")
                    .args([
                        "clone",
                        "--depth",
                        "1",
                        "https://github.com/mylinuxforwork/wallpaper.git",
                    ])
                    .arg(&prefs.wallpaper_dir)
                    .status()?;
                if !status.success() {
                    return Ok("Wallpaper clone failed; continuing with fallback asset".into());
                }
            }
            link_pictures_wallpapers(target_home, &prefs.wallpaper_dir, backup)?;
            Ok(format!("Wallpapers ready at {}", prefs.wallpaper_dir.display()))
        }
    }
}

fn link_pictures_wallpapers(
    target_home: &Path,
    wall_dir: &Path,
    backup: &mut BackupSession,
) -> Result<()> {
    let pics = target_home.join("Pictures");
    fs::create_dir_all(&pics)?;
    let link = pics.join("Wallpapers");
    if let Ok(canon_link) = fs::canonicalize(&link)
        && let Ok(canon_wall) = fs::canonicalize(wall_dir)
        && canon_link == canon_wall
    {
        return Ok(());
    }
    backup.backup_rel("Pictures/Wallpapers")?;
    crate::backup::remove_any(&link)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(wall_dir, &link)?;
    Ok(())
}

pub fn resolve_wallpaper(dir: &Path, preferred_name: &str, use_dir: bool, fallback: &Path) -> PathBuf {
    if use_dir {
        let preferred = dir.join(preferred_name);
        if preferred.is_file() {
            return preferred;
        }
        if dir.is_dir() {
            let mut found: Vec<PathBuf> = WalkDir::new(dir)
                .max_depth(3)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
                .map(|e| e.path().to_path_buf())
                .filter(|p| {
                    p.extension()
                        .and_then(|s| s.to_str())
                        .map(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "jpg" | "jpeg" | "png" | "webp"
                            )
                        })
                        .unwrap_or(false)
                })
                .collect();
            found.sort();
            if let Some(first) = found.into_iter().next() {
                return first;
            }
        }
    }
    fallback.to_path_buf()
}

pub fn git_head_commit(repo_root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["-C", &repo_root.to_string_lossy(), "rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}
