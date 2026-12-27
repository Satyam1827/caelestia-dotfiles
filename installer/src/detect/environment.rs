use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::detect::hardware::command_exists;
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReport {
    pub os_id: String,
    pub os_pretty_name: String,
    pub is_arch: bool,
    pub kernel: String,
    pub username: String,
    pub home: PathBuf,
    pub has_sudo: bool,
    pub has_pacman: bool,
    pub has_yay: bool,
    pub has_cargo: bool,
    pub has_curl: bool,
    pub has_dconf: bool,
    pub has_grub: bool,
    pub has_systemd_boot: bool,
    pub is_root: bool,
    pub installed_packages: BTreeMap<String, String>,
    pub outdated_packages: BTreeMap<String, String>,
    pub aur_outdated_packages: BTreeMap<String, String>,
    pub existing_wallpaper_count: usize,
    pub existing_openwhispr_appimage: Option<PathBuf>,
    pub has_isle_extension: bool,
    pub has_opencode: bool,
    pub has_agy: bool,
    pub has_fdm: bool,
    pub has_gitconfig: bool,
    pub has_face: bool,
    pub in_input_group: bool,
    pub display_manager: Option<String>,
}

impl EnvironmentReport {
    pub fn detect(target_home: &Path, wallpaper_dir: &Path) -> Result<Self> {
        let (os_id, os_pretty_name) = read_os_release();
        let is_arch = Path::new("/etc/arch-release").is_file() || os_id == "arch";
        let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let username = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        let is_root = Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
            .unwrap_or(false);

        let installed_packages = query_pacman_versions(&["-Q"]);
        let outdated_packages = query_pacman_updates(&["pacman", "-Qu"]);
        let aur_outdated_packages = if command_exists("yay") {
            query_pacman_updates(&["yay", "-Qua"])
        } else {
            BTreeMap::new()
        };

        let in_input_group = Command::new("id")
            .args(["-nG", &username])
            .output()
            .ok()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .split_whitespace()
                    .any(|g| g == "input")
            })
            .unwrap_or(false);

        let display_manager = detect_display_manager();
        let existing_wallpaper_count = count_media_files(wallpaper_dir, true);
        let existing_openwhispr_appimage = find_openwhispr_appimage(target_home);

        Ok(Self {
            os_id,
            os_pretty_name,
            is_arch,
            kernel,
            username,
            home: target_home.to_path_buf(),
            has_sudo: command_exists("sudo"),
            has_pacman: command_exists("pacman"),
            has_yay: command_exists("yay"),
            has_cargo: command_exists("cargo"),
            has_curl: command_exists("curl"),
            has_dconf: command_exists("dconf"),
            has_grub: Path::new("/boot/grub").is_dir(),
            has_systemd_boot: Path::new("/boot/loader").is_dir(),
            is_root,
            installed_packages,
            outdated_packages,
            aur_outdated_packages,
            existing_wallpaper_count,
            existing_openwhispr_appimage,
            has_isle_extension: target_home
                .join(".local/share/gnome-shell/extensions/isle@zickrian.github.io")
                .is_dir(),
            has_opencode: command_exists("opencode")
                || target_home.join(".opencode/bin/opencode").is_file(),
            has_agy: target_home.join(".local/bin/agy").is_file(),
            has_fdm: Path::new("/opt/freedownloadmanager/fdm").is_file(),
            has_gitconfig: target_home.join(".gitconfig").is_file(),
            has_face: target_home.join(".face").is_file(),
            in_input_group,
            display_manager,
        })
    }
}

fn read_os_release() -> (String, String) {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut id = "unknown".to_string();
    let mut pretty = "Linux".to_string();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            pretty = v.trim_matches('"').to_string();
        }
    }
    (id, pretty)
}

fn query_pacman_versions(args: &[&str]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(out) = Command::new("pacman").args(args).output() else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.split_whitespace();
        if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
            map.insert(name.to_string(), ver.to_string());
        }
    }
    map
}

fn query_pacman_updates(cmd: &[&str]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some((prog, args)) = cmd.split_first() else {
        return map;
    };
    let Ok(out) = Command::new(prog).args(args).output() else {
        return map;
    };
    // pacman -Qu exits 1 when there are no updates, so parse stdout whenever present
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 4 && parts[2] == "->" {
            map.insert(parts[0].to_string(), parts[3].to_string());
        }
    }
    map
}

fn detect_display_manager() -> Option<String> {
    for dm in ["gdm", "sddm", "lightdm", "ly", "greetd"] {
        if let Ok(out) = Command::new("systemctl")
            .args(["is-enabled", &format!("{dm}.service")])
            .output()
            && out.status.success()
        {
            return Some(dm.to_string());
        }
    }
    None
}

pub fn count_media_files(dir: &Path, images: bool) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    let exts: &[&str] = if images {
        &["jpg", "jpeg", "png", "webp"]
    } else {
        &["mp4", "mkv", "webm", "mov", "avi"]
    };
    WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|ext| exts.iter().any(|x| ext.eq_ignore_ascii_case(x)))
                .unwrap_or(false)
        })
        .count()
}

pub fn find_openwhispr_appimage(home: &Path) -> Option<PathBuf> {
    let dl = home.join("Downloads");
    let mut matches: Vec<PathBuf> = fs::read_dir(dl)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("OpenWhispr-") && n.ends_with(".AppImage"))
                    .unwrap_or(false)
        })
        .collect();
    matches.sort();
    matches.pop()
}
