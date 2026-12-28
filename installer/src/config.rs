use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, SetupError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Privilege {
    User,
    Elevated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardwareGate {
    Any,
    DetectedGpu,
    IntelOrHybrid,
    HybridNvidia,
    Laptop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestMeta {
    pub schema_version: u32,
    pub repo_url: String,
    pub wallpaper_repo: String,
    pub default_gnome_wallpaper: String,
    pub default_caelestia_wallpaper: String,
    pub fallback_background: String,
    #[serde(default)]
    pub starter_videos_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentDef {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub recommended: bool,
    pub privilege: Privilege,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub conflicts_with: Vec<String>,
    #[serde(default = "default_gate")]
    pub hardware_gate: HardwareGate,
    #[serde(default)]
    pub package_files: Vec<String>,
    #[serde(default)]
    pub aur_package_files: Vec<String>,
    #[serde(default)]
    pub config_paths: Vec<String>,
    #[serde(default)]
    pub skip_bootloader_option: bool,
}

fn default_gate() -> HardwareGate {
    HardwareGate::Any
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentManifest {
    pub meta: ManifestMeta,
    pub components: Vec<ComponentDef>,
    #[serde(default)]
    pub package_aliases: BTreeMap<String, Vec<String>>,
}

impl ComponentManifest {
    pub fn load(repo_root: &Path) -> Result<Self> {
        let path = repo_root.join("manifests/components.toml");
        if !path.is_file() {
            return Err(SetupError::RepoNotFound(repo_root.to_path_buf()));
        }
        let text = fs::read_to_string(&path).map_err(|source| SetupError::IoPath {
            path: path.clone(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| SetupError::TomlParse { path, source })
    }

    pub fn by_id(&self, id: &str) -> Option<&ComponentDef> {
        self.components.iter().find(|c| c.id == id)
    }

    #[allow(dead_code)]
    pub fn categories(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for c in &self.components {
            if seen.insert(c.category.clone()) {
                out.push(c.category.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub components: Vec<String>,
    #[serde(default = "default_true")]
    pub upgrade_outdated_packages: bool,
    #[serde(default)]
    pub skip_bootloader_pkgs: bool,
}

fn default_true() -> bool {
    true
}

impl ProfileDef {
    pub fn load_all(repo_root: &Path) -> Result<Vec<Self>> {
        let dir = repo_root.join("profiles");
        let mut profiles = Vec::new();
        if !dir.is_dir() {
            return Ok(profiles);
        }
        for entry in fs::read_dir(&dir).map_err(|source| SetupError::IoPath {
            path: dir.clone(),
            source,
        })? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("toml") {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|source| SetupError::IoPath {
                path: path.clone(),
                source,
            })?;
            let prof: ProfileDef =
                toml::from_str(&text).map_err(|source| SetupError::TomlParse { path, source })?;
            profiles.push(prof);
        }
        profiles.sort_by_key(|p| match p.id.as_str() {
            "minimal" => 0,
            "low-end" => 1,
            "workstation" => 2,
            "full" => 3,
            _ => 9,
        });
        Ok(profiles)
    }

    pub fn validate(&self, manifest: &ComponentManifest) -> Result<()> {
        for cid in &self.components {
            if manifest.by_id(cid).is_none() {
                return Err(SetupError::UnknownComponent(cid.clone(), self.id.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuMode {
    Auto,
    None,
    Intel,
    Amd,
    Nvidia,
    HybridIntelNvidia,
}

impl GpuMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GpuMode::Auto => "auto",
            GpuMode::None => "none",
            GpuMode::Intel => "intel",
            GpuMode::Amd => "amd",
            GpuMode::Nvidia => "nvidia",
            GpuMode::HybridIntelNvidia => "hybrid-intel-nvidia",
        }
    }

    pub fn has_intel(self) -> bool {
        matches!(self, GpuMode::Intel | GpuMode::HybridIntelNvidia)
    }

    pub fn has_nvidia(self) -> bool {
        matches!(self, GpuMode::Nvidia | GpuMode::HybridIntelNvidia)
    }

    pub fn cycle_order() -> &'static [GpuMode] {
        &[
            GpuMode::HybridIntelNvidia,
            GpuMode::Intel,
            GpuMode::Amd,
            GpuMode::Nvidia,
            GpuMode::None,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperAction {
    Clone,
    Existing,
    Skip,
}

impl WallpaperAction {
    pub fn as_str(self) -> &'static str {
        match self {
            WallpaperAction::Clone => "clone",
            WallpaperAction::Existing => "existing",
            WallpaperAction::Skip => "skip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserChoice {
    Keep,
    Zen,
    Brave,
    Firefox,
}

impl BrowserChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            BrowserChoice::Keep => "keep",
            BrowserChoice::Zen => "zen",
            BrowserChoice::Brave => "brave",
            BrowserChoice::Firefox => "firefox",
        }
    }

    pub fn desktop_id(self) -> Option<&'static str> {
        match self {
            BrowserChoice::Keep => None,
            BrowserChoice::Zen => Some("zen.desktop"),
            BrowserChoice::Brave => Some("brave-browser.desktop"),
            BrowserChoice::Firefox => Some("firefox.desktop"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonalFileMode {
    Skip,
    Custom,
    Repo,
}

impl PersonalFileMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PersonalFileMode::Skip => "skip",
            PersonalFileMode::Custom => "custom",
            PersonalFileMode::Repo => "repo",
        }
    }
}

/// User-configurable deployment options (editable in TUI or via CLI).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    pub gpu_mode: GpuMode,
    pub upgrade_outdated_packages: bool,
    pub skip_bootloader_pkgs: bool,
    pub wallpaper_action: WallpaperAction,
    pub wallpaper_dir: PathBuf,
    pub live_wallpaper_dir: PathBuf,
    pub va_wall_output: String,
    pub openwhispr_appimage: Option<PathBuf>,
    pub add_input_group: bool,
    pub browser: BrowserChoice,
    pub enable_location_timer: bool,
    pub git_mode: PersonalFileMode,
    pub git_name: String,
    pub git_email: String,
    pub face_mode: PersonalFileMode,
    pub face_path: Option<PathBuf>,
    pub preserve_local_changes: bool,
    pub rebuild_va_wall: bool,
    pub force_theme: bool,
    pub download_starter_videos: bool,
    pub skip_packages: bool,
    pub skip_system: bool,
    pub skip_dconf: bool,
    pub dry_run: bool,
}

impl UserPreferences {
    pub fn defaults_for(target_home: &Path) -> Self {
        Self {
            gpu_mode: GpuMode::Auto,
            upgrade_outdated_packages: true,
            skip_bootloader_pkgs: true,
            wallpaper_action: WallpaperAction::Clone,
            wallpaper_dir: target_home.join("backgrounds/wallpaper"),
            live_wallpaper_dir: target_home.join("Videos/Wallpapers"),
            va_wall_output: String::new(),
            openwhispr_appimage: None,
            add_input_group: false,
            browser: BrowserChoice::Keep,
            enable_location_timer: false,
            git_mode: PersonalFileMode::Skip,
            git_name: String::new(),
            git_email: String::new(),
            face_mode: PersonalFileMode::Skip,
            face_path: None,
            preserve_local_changes: true,
            rebuild_va_wall: false,
            force_theme: false,
            download_starter_videos: false,
            skip_packages: false,
            skip_system: false,
            skip_dconf: false,
            dry_run: false,
        }
    }
}

/// Locate the dotfiles repository root relative to cwd, explicit flag, or executable location.
pub fn locate_repo_root(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.join("manifests/components.toml").is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(SetupError::RepoNotFound(p.to_path_buf()));
    }

    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..5 {
            if let Some(dir) = cur {
                candidates.push(dir.to_path_buf());
                cur = dir.parent();
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(home).join("caelestia-dotfiles"));
    }

    for c in candidates {
        if c.join("manifests/components.toml").is_file() {
            return Ok(c);
        }
    }
    Err(SetupError::RepoNotFound(PathBuf::from(".")))
}

pub fn expand_tilde(input: &str, home: &Path) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}
