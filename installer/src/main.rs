mod backup;
mod cli;
mod config;
mod deploy;
mod detect;
mod error;
mod executor;
mod optional_apps;
mod packages;
mod planner;
mod services;
mod state;
mod tui;
mod updater;
mod verify;

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::PathBuf;

use clap::Parser;
use tracing_subscriber::EnvFilter;

use crate::backup::{list_backups, restore_backup};
use crate::cli::{Cli, Commands};
use crate::config::{
    ComponentManifest, ProfileDef, UserPreferences, WallpaperAction, locate_repo_root,
};
use crate::detect::SystemReport;
use crate::error::SetupError;
use crate::executor::{StepEventKind, execute_plan};
use crate::planner::build_plan;
use crate::state::InstallState;
use crate::updater::{apply_updates, check_updates};
use crate::verify::{CheckStatus, verify_installation};

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> error::Result<()> {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    let repo_root = locate_repo_root(cli.repo.as_deref())?;
    let target_home = cli
        .target_home
        .clone()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .ok_or_else(|| SetupError::Io(io::Error::other("HOME is not set")))?;

    let manifest = ComponentManifest::load(&repo_root)?;
    let profiles = ProfileDef::load_all(&repo_root)?;
    for p in &profiles {
        p.validate(&manifest)?;
    }

    match cli.command {
        None => {
            let report = SystemReport::collect(
                &target_home,
                &target_home.join("backgrounds/wallpaper"),
            )?;
            tui::run_tui(repo_root, target_home, manifest, profiles, report, None)?;
        }
        Some(Commands::Tui { profile }) => {
            let report = SystemReport::collect(
                &target_home,
                &target_home.join("backgrounds/wallpaper"),
            )?;
            tui::run_tui(
                repo_root,
                target_home,
                manifest,
                profiles,
                report,
                profile.as_deref(),
            )?;
        }
        Some(Commands::Detect { json }) => {
            let report = SystemReport::collect(
                &target_home,
                &target_home.join("backgrounds/wallpaper"),
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_detect_report(&report);
            }
        }
        Some(Commands::Plan {
            profile,
            gpu_mode,
            skip_packages,
            skip_bootloader_pkgs,
            no_upgrade_existing,
            json,
        }) => {
            let prof = profiles
                .iter()
                .find(|p| p.id == profile)
                .ok_or_else(|| SetupError::ProfileNotFound(profile.clone()))?;
            let report = SystemReport::collect(
                &target_home,
                &target_home.join("backgrounds/wallpaper"),
            )?;
            let mut prefs = UserPreferences::defaults_for(&target_home);
            prefs.gpu_mode = gpu_mode.into();
            prefs.skip_packages = skip_packages;
            prefs.skip_bootloader_pkgs = skip_bootloader_pkgs || !report.environment.has_grub;
            prefs.upgrade_outdated_packages = !no_upgrade_existing && prof.upgrade_outdated_packages;
            prefs.wallpaper_action = if report.environment.existing_wallpaper_count > 0 {
                WallpaperAction::Existing
            } else {
                WallpaperAction::Clone
            };

            let selected: BTreeSet<String> = prof.components.iter().cloned().collect();
            let plan = build_plan(&repo_root, &manifest, &prof.id, &selected, &report, &prefs)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                print_plan(&plan);
            }
        }
        Some(Commands::Install {
            profile,
            yes,
            dry_run,
            gpu_mode,
            wallpaper_dir,
            skip_wallpapers,
            live_wallpaper_dir,
            va_wall_output,
            openwhispr_appimage,
            add_input_group,
            browser,
            enable_location,
            skip_packages,
            skip_bootloader_pkgs,
            no_upgrade_existing,
            skip_system,
            skip_dconf,
            overwrite_local,
            rebuild_va_wall,
            force_theme,
            download_starter_videos,
        }) => {
            let prof = profiles
                .iter()
                .find(|p| p.id == profile)
                .ok_or_else(|| SetupError::ProfileNotFound(profile.clone()))?;

            let wdir = wallpaper_dir
                .clone()
                .unwrap_or_else(|| target_home.join("backgrounds/wallpaper"));
            let report = SystemReport::collect(&target_home, &wdir)?;
            if report.environment.is_root && !dry_run {
                return Err(SetupError::RunningAsRoot);
            }
            if !report.environment.is_arch && !dry_run {
                return Err(SetupError::UnsupportedOs(
                    report.environment.os_pretty_name.clone(),
                ));
            }

            let mut prefs = UserPreferences::defaults_for(&target_home);
            prefs.gpu_mode = gpu_mode.into();
            prefs.dry_run = dry_run;
            prefs.skip_packages = skip_packages;
            prefs.skip_bootloader_pkgs = skip_bootloader_pkgs || !report.environment.has_grub;
            prefs.upgrade_outdated_packages = !no_upgrade_existing && prof.upgrade_outdated_packages;
            prefs.wallpaper_dir = wdir;
            prefs.wallpaper_action = if skip_wallpapers {
                WallpaperAction::Skip
            } else if wallpaper_dir.is_some() || report.environment.existing_wallpaper_count > 0 {
                WallpaperAction::Existing
            } else {
                WallpaperAction::Clone
            };
            if let Some(lw) = live_wallpaper_dir {
                prefs.live_wallpaper_dir = lw;
            }
            if let Some(out) = va_wall_output {
                prefs.va_wall_output = out;
            }
            prefs.openwhispr_appimage = openwhispr_appimage;
            prefs.add_input_group = add_input_group;
            prefs.browser = browser.into();
            prefs.enable_location_timer = enable_location;
            prefs.skip_system = skip_system;
            prefs.skip_dconf = skip_dconf;
            prefs.preserve_local_changes = !overwrite_local;
            prefs.rebuild_va_wall = rebuild_va_wall;
            prefs.force_theme = force_theme;
            prefs.download_starter_videos = download_starter_videos;

            let selected: BTreeSet<String> = prof.components.iter().cloned().collect();
            let plan = build_plan(&repo_root, &manifest, &prof.id, &selected, &report, &prefs)?;
            print_plan(&plan);

            if !yes && !confirm("Proceed with installation?")? {
                println!("Cancelled. No changes were made.");
                return Ok(());
            }

            let summary = execute_plan(
                &repo_root,
                &target_home,
                &manifest,
                &plan,
                &report,
                &prefs,
                |ev| match ev.kind {
                    StepEventKind::Started => {
                        println!("[{}/{}] -> {}", ev.index, ev.total, ev.label);
                    }
                    StepEventKind::Completed(detail) => {
                        println!("      OK: {detail}");
                    }
                    StepEventKind::Skipped(reason) => {
                        println!("[{}/{}] -- {} (skipped: {reason})", ev.index, ev.total, ev.label);
                    }
                    StepEventKind::Failed(err) => {
                        eprintln!("      FAIL: {err}");
                    }
                },
            )?;

            println!(
                "\nDone: {} completed, {} skipped, {} failed",
                summary.completed, summary.skipped, summary.failed
            );
            if let Some(bp) = summary.backup_path {
                println!("Backup: {}", bp.display());
                println!("Rollback: caelestia-setup rollback --id {}", summary.backup_id);
            }
            let ver = verify_installation(&target_home);
            print_verify(&ver);
        }
        Some(Commands::Status { json }) => {
            let state = InstallState::load(&target_home)?;
            let backups = list_backups(&target_home)?;
            let update = check_updates(&repo_root, &target_home, false)?;
            if json {
                let obj = serde_json::json!({
                    "state": state,
                    "backup_count": backups.len(),
                    "pending_updates": update.pending_updates(),
                    "local_modifications": update.local_modifications(),
                });
                println!("{}", serde_json::to_string_pretty(&obj)?);
            } else {
                println!("Last profile:    {}", state.last_profile.as_deref().unwrap_or("(none)"));
                println!("Last GPU mode:   {}", state.last_gpu_mode.as_deref().unwrap_or("(none)"));
                println!("Last commit:     {}", state.last_repo_commit.as_deref().unwrap_or("(none)"));
                println!("Tracked files:   {}", state.deployed_files.len());
                println!("Backups:         {}", backups.len());
                println!("Pending updates: {}", update.pending_updates());
                println!("Local edits:     {}", update.local_modifications());
                if state.in_progress {
                    println!("WARNING: previous installation was interrupted.");
                }
            }
        }
        Some(Commands::Update {
            fetch,
            check,
            yes,
            overwrite_local,
            dry_run,
        }) => {
            let report = check_updates(&repo_root, &target_home, fetch)?;
            println!(
                "Repository commit: {} (behind upstream: {})",
                report.current_commit.as_deref().unwrap_or("unknown"),
                report
                    .commits_behind
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "unknown".into())
            );
            if report.drift.is_empty() {
                println!("All tracked config files are up to date.");
                return Ok(());
            }
            for item in &report.drift {
                println!("  {:?}: {}", item.status, item.rel_path);
            }
            if check {
                return Ok(());
            }
            if !yes && !confirm("Apply config updates (preserving local edits unless --overwrite-local)?")? {
                println!("Cancelled.");
                return Ok(());
            }
            let username = std::env::var("USER").unwrap_or_else(|_| "user".into());
            let (updated, preserved, backup) = apply_updates(
                &repo_root,
                &target_home,
                &username,
                &report,
                overwrite_local,
                dry_run,
            )?;
            println!("Updated: {updated}, Preserved local edits: {preserved}");
            if let Some(bp) = backup {
                println!("Backup: {bp}");
            }
        }
        Some(Commands::Rollback {
            list,
            id,
            yes,
            dry_run,
        }) => {
            let backups = list_backups(&target_home)?;
            if list || (id.is_none() && !yes) {
                if backups.is_empty() {
                    println!("No backups found.");
                    return Ok(());
                }
                for b in &backups {
                    println!(
                        "  {}  |  {}  |  {} item(s)  |  {}",
                        b.id,
                        b.created_at.format("%Y-%m-%d %H:%M:%S UTC"),
                        b.items.len(),
                        b.reason
                    );
                }
                return Ok(());
            }
            let target_id = id
                .or_else(|| backups.first().map(|b| b.id.clone()))
                .ok_or_else(|| SetupError::BackupNotFound("(none)".into()))?;
            if !yes && !confirm(&format!("Restore backup '{target_id}'?"))? {
                println!("Cancelled.");
                return Ok(());
            }
            let actions = restore_backup(&target_home, &target_id, dry_run)?;
            for a in actions {
                println!("  {a}");
            }
            println!("Rollback complete ({target_id}).");
        }
        Some(Commands::Verify { json }) => {
            let ver = verify_installation(&target_home);
            if json {
                println!("{}", serde_json::to_string_pretty(&ver)?);
            } else {
                print_verify(&ver);
            }
        }
    }
    Ok(())
}

fn init_logging(verbose: bool) {
    let filter = if verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::new("warn")
    };
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn confirm(prompt: &str) -> error::Result<bool> {
    print!("{prompt} [Y/n] ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim().to_ascii_lowercase();
    Ok(trimmed.is_empty() || trimmed == "y" || trimmed == "yes")
}

fn print_detect_report(report: &SystemReport) {
    let hw = &report.hardware;
    let env = &report.environment;
    println!("OS:           {} ({})", env.os_pretty_name, env.kernel);
    println!("User/Home:    {} ({})", env.username, env.home.display());
    println!("Hardware:     {} | GPU={} | recommended profile={}",
        if hw.is_vm { "VM" } else if hw.is_laptop { "Laptop" } else { "Desktop" },
        hw.recommended_gpu_mode.as_str(),
        report.recommended_profile_id()
    );
    for g in &hw.gpu_descriptions {
        println!("  GPU:        {g}");
    }
    println!("Monitors:     {}", hw.connected_outputs.join(", "));
    println!("Bootloader:   GRUB={} | systemd-boot={}", env.has_grub, env.has_systemd_boot);
    println!("Packages:     {} installed | {} native updates | {} AUR updates",
        env.installed_packages.len(),
        env.outdated_packages.len(),
        env.aur_outdated_packages.len()
    );
    println!("Existing:     {} wallpapers | OpenWhispr={} | Isle={} | OpenCode={} | FDM={}",
        env.existing_wallpaper_count,
        env.existing_openwhispr_appimage.is_some(),
        env.has_isle_extension,
        env.has_opencode,
        env.has_fdm
    );
}

fn print_plan(plan: &planner::InstallPlan) {
    let p = &plan.package_plan;
    println!(
        "Plan for profile '{}' (GPU: {}):",
        plan.profile_id,
        plan.gpu_mode.as_str()
    );
    println!(
        "  Packages: +{} native, ↑{} native upd, +{} AUR, ↑{} AUR upd, {} already installed",
        p.to_install_native.len(),
        p.to_upgrade_native.len(),
        p.to_install_aur.len(),
        p.to_upgrade_aur.len(),
        p.already_installed.len()
    );
    println!(
        "  Steps:    {} user, {} elevated (sudo)",
        plan.user_step_count(),
        plan.elevated_step_count()
    );
    for w in &plan.warnings {
        println!("  WARNING:  {w}");
    }
    for (i, s) in plan.steps.iter().enumerate() {
        let ptag = match s.privilege {
            config::Privilege::User => "USER",
            config::Privilege::Elevated => "SUDO",
        };
        if let Some(reason) = &s.skip_reason {
            println!("  {:>2}. [{ptag}] {}  (skip: {reason})", i + 1, s.label);
        } else {
            println!("  {:>2}. [{ptag}] {}", i + 1, s.label);
        }
    }
}

fn print_verify(ver: &verify::VerifyReport) {
    println!(
        "\nVerification: {} pass, {} warn, {} fail",
        ver.passed(),
        ver.warned(),
        ver.failed()
    );
    for c in &ver.checks {
        let tag = match c.status {
            CheckStatus::Pass => "PASS",
            CheckStatus::Warn => "WARN",
            CheckStatus::Fail => "FAIL",
        };
        println!("  [{tag}] {:<24} {}", c.name, c.detail);
    }
}
