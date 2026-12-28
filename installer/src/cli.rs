use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::config::{BrowserChoice, GpuMode};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliGpuMode {
    Auto,
    None,
    Intel,
    Amd,
    Nvidia,
    HybridIntelNvidia,
}

impl From<CliGpuMode> for GpuMode {
    fn from(v: CliGpuMode) -> Self {
        match v {
            CliGpuMode::Auto => GpuMode::Auto,
            CliGpuMode::None => GpuMode::None,
            CliGpuMode::Intel => GpuMode::Intel,
            CliGpuMode::Amd => GpuMode::Amd,
            CliGpuMode::Nvidia => GpuMode::Nvidia,
            CliGpuMode::HybridIntelNvidia => GpuMode::HybridIntelNvidia,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliBrowser {
    Keep,
    Zen,
    Brave,
    Firefox,
}

impl From<CliBrowser> for BrowserChoice {
    fn from(v: CliBrowser) -> Self {
        match v {
            CliBrowser::Keep => BrowserChoice::Keep,
            CliBrowser::Zen => BrowserChoice::Zen,
            CliBrowser::Brave => BrowserChoice::Brave,
            CliBrowser::Firefox => BrowserChoice::Firefox,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "caelestia-setup",
    version,
    about = "Interactive Rust installer & configuration manager for Caelestia/Hyprland + GNOME on Arch Linux"
)]
pub struct Cli {
    /// Path to the caelestia-dotfiles repository root
    #[arg(long, global = true)]
    pub repo: Option<PathBuf>,

    /// Override target home directory (useful for safe testing/dry-runs)
    #[arg(long, global = true)]
    pub target_home: Option<PathBuf>,

    /// Enable verbose debug logging
    #[arg(short, long, global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Launch the interactive keyboard-driven TUI installer (default)
    Tui {
        /// Pre-select a profile (minimal, low-end, workstation, full)
        #[arg(long)]
        profile: Option<String>,
    },

    /// Detect hardware, OS, installed packages, and existing setup
    Detect {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// Build and display the resolved installation plan without making changes
    Plan {
        /// Profile ID to plan
        #[arg(long, default_value = "workstation")]
        profile: String,

        /// Override GPU mode
        #[arg(long, value_enum, default_value = "auto")]
        gpu_mode: CliGpuMode,

        /// Skip native/AUR package steps
        #[arg(long)]
        skip_packages: bool,

        /// Skip bootloader/kernel packages (linux, grub, efibootmgr, os-prober)
        #[arg(long)]
        skip_bootloader_pkgs: bool,

        /// Do not propose upgrading outdated already-installed packages
        #[arg(long)]
        no_upgrade_existing: bool,

        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// Execute an installation profile (interactive or unattended with --yes)
    Install {
        /// Profile ID (minimal, low-end, workstation, full)
        #[arg(long, default_value = "workstation")]
        profile: String,

        /// Skip confirmation prompt
        #[arg(short, long)]
        yes: bool,

        /// Simulate all actions without modifying the system
        #[arg(long)]
        dry_run: bool,

        /// Override GPU profile
        #[arg(long, value_enum, default_value = "auto")]
        gpu_mode: CliGpuMode,

        /// Use an existing static wallpaper folder (skips 1.5 GB clone)
        #[arg(long)]
        wallpaper_dir: Option<PathBuf>,

        /// Skip static wallpaper pack
        #[arg(long)]
        skip_wallpapers: bool,

        /// Video wallpaper directory for va-wall
        #[arg(long)]
        live_wallpaper_dir: Option<PathBuf>,

        /// Target monitor output for va-wall
        #[arg(long)]
        va_wall_output: Option<String>,

        /// Path to OpenWhispr AppImage
        #[arg(long)]
        openwhispr_appimage: Option<PathBuf>,

        /// Add user to 'input' group for Wayland paste
        #[arg(long)]
        add_input_group: bool,

        /// Default browser preference
        #[arg(long, value_enum, default_value = "keep")]
        browser: CliBrowser,

        /// Enable GeoClue weather location timer
        #[arg(long)]
        enable_location: bool,

        /// Skip native/AUR package steps
        #[arg(long)]
        skip_packages: bool,

        /// Skip bootloader/kernel packages (linux, grub, efibootmgr, os-prober)
        #[arg(long)]
        skip_bootloader_pkgs: bool,

        /// Do not upgrade outdated already-installed packages
        #[arg(long)]
        no_upgrade_existing: bool,

        /// Skip enabling system services and udev rules
        #[arg(long)]
        skip_system: bool,

        /// Skip GNOME dconf import
        #[arg(long)]
        skip_dconf: bool,

        /// Overwrite locally modified config files instead of preserving them
        #[arg(long)]
        overwrite_local: bool,

        /// Force rebuilding va-wall even if source hash matches installed binary
        #[arg(long)]
        rebuild_va_wall: bool,

        /// Overwrite existing Caelestia theme state (scheme.json, sequences.txt, state.json)
        #[arg(long)]
        force_theme: bool,

        /// Download starter live video wallpapers (~179 MB) if live wallpaper folder is empty
        #[arg(long)]
        download_starter_videos: bool,
    },

    /// Show installed components, local config drift, and backup history
    Status {
        #[arg(long)]
        json: bool,
    },

    /// Check for upstream updates, inspect drift, and safely update configs
    Update {
        /// Fetch upstream repository before comparing
        #[arg(long)]
        fetch: bool,

        /// Only check and report available updates without applying them
        #[arg(long)]
        check: bool,

        /// Apply safe updates without prompting (still preserves local edits)
        #[arg(short, long)]
        yes: bool,

        /// Overwrite locally modified config files (always backed up first)
        #[arg(long)]
        overwrite_local: bool,

        /// Simulate update without modifying files
        #[arg(long)]
        dry_run: bool,
    },

    /// List or restore configuration backups
    Rollback {
        /// List available backup snapshots
        #[arg(long)]
        list: bool,

        /// Backup ID to restore (defaults to most recent if omitted with --yes)
        #[arg(long)]
        id: Option<String>,

        /// Skip confirmation prompt
        #[arg(short, long)]
        yes: bool,

        /// Preview files that would be restored without touching disk
        #[arg(long)]
        dry_run: bool,
    },

    /// Verify deployed configs, permissions, symlinks, binaries, and services
    Verify {
        #[arg(long)]
        json: bool,
    },
}
