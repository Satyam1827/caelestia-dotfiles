use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::backup::{BackupSession, copy_dir_recursive};
use crate::deploy::{deploy_file_checked, write_atomic, write_bytes_if_changed};
use crate::detect::hardware::command_exists;
use crate::error::Result;
use crate::services::enable_user_unit;
use crate::state::{InstallState, sha256_dir};

/// Build and deploy the vendored zero-copy Intel VA-API `va-wall` daemon in a temp directory.
#[allow(clippy::too_many_arguments)]
pub fn install_va_wall(
    repo_root: &Path,
    target_home: &Path,
    username: &str,
    live_wallpaper_dir: &Path,
    output_name: &str,
    rebuild_force: bool,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<String> {
    let src_dir = repo_root.join("assets/va-wall");
    let current_hash = sha256_dir(&src_dir)?;
    let bin_path = target_home.join(".local/bin/va-wall");
    let up_to_date = !rebuild_force
        && bin_path.is_file()
        && state.va_wall_source_hash.as_deref() == Some(current_hash.as_str());

    if up_to_date {
        enable_user_unit(target_home, "va-wall.service", "graphical-session.target", dry_run)?;
        return Ok("va-wall already built from latest source (skipped rebuild)".to_string());
    }

    if dry_run {
        return Ok(format!(
            "[dry-run] would build va-wall v0.9.0, config dir={}, output={}",
            live_wallpaper_dir.display(),
            output_name
        ));
    }

    for tool in ["cargo", "pkg-config", "wayland-scanner", "cc"] {
        if !command_exists(tool) {
            return Ok(format!("Skipped va-wall: missing build tool '{tool}'"));
        }
    }

    let ok_libs = Command::new("pkg-config")
        .args([
            "--exists",
            "libva",
            "libva-drm",
            "libdrm",
            "libavformat",
            "libavcodec",
            "libavutil",
            "wayland-client",
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok_libs {
        return Ok("Skipped va-wall: missing libva/ffmpeg/wayland development libs".to_string());
    }

    let tmp = std::env::temp_dir().join(format!("caelestia-va-wall-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    copy_dir_recursive(&src_dir, &tmp)?;

    let status = Command::new("cargo")
        .args(["build", "--release"])
        .current_dir(&tmp)
        .status()?;
    if !status.success() {
        let _ = fs::remove_dir_all(&tmp);
        return Ok("va-wall build failed; continuing without va-wall".to_string());
    }

    backup.backup_rel(".local/bin/va-wall")?;
    let bin_bytes = fs::read(tmp.join("target/release/va-wall"))?;
    write_atomic(&bin_path, &bin_bytes, Some(0o755))?;
    let _ = fs::remove_dir_all(&tmp);
    state.va_wall_source_hash = Some(current_hash);

    fs::create_dir_all(live_wallpaper_dir).ok();
    // Preserve existing user-tuned config.conf (playlist, FPS, VeBox color balance)
    let cfg_dst = target_home.join(".config/va-wall/config.conf");
    if !cfg_dst.is_file() {
        let cfg_src = repo_root.join("assets/va-wall-extra/config.conf");
        let cfg_text = fs::read_to_string(&cfg_src)?;
        let mut cfg_lines = Vec::new();
        for line in cfg_text.lines() {
            if line.starts_with("wallpaper_dir = ") {
                cfg_lines.push(format!("wallpaper_dir = {}", live_wallpaper_dir.display()));
            } else if line.starts_with("output = ") {
                cfg_lines.push(format!("output = {output_name}"));
            } else {
                cfg_lines.push(line.to_string());
            }
        }
        write_atomic(
            &cfg_dst,
            format!("{}\n", cfg_lines.join("\n")).as_bytes(),
            Some(0o644),
        )?;
    }

    deploy_file_checked(
        &repo_root.join("assets/va-wall-extra/rules.conf"),
        &target_home.join(".config/va-wall/rules.conf"),
        ".config/va-wall/rules.conf",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        false,
    )?;
    deploy_file_checked(
        &repo_root.join("assets/va-wall-extra/va-wall.service"),
        &target_home.join(".config/systemd/user/va-wall.service"),
        ".config/systemd/user/va-wall.service",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        false,
    )?;
    deploy_file_checked(
        &repo_root.join("assets/va-wall-extra/va-wall.desktop"),
        &target_home.join(".local/share/applications/va-wall.desktop"),
        ".local/share/applications/va-wall.desktop",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        false,
    )?;
    deploy_file_checked(
        &repo_root.join("assets/va-wall-extra/va-wall.svg"),
        &target_home.join(".local/share/icons/hicolor/scalable/apps/va-wall.svg"),
        ".local/share/icons/hicolor/scalable/apps/va-wall.svg",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        false,
    )?;
    enable_user_unit(target_home, "va-wall.service", "graphical-session.target", false)?;
    Ok(format!(
        "Built va-wall v0.9.0 and enabled va-wall.service ({})",
        output_name
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn install_openwhispr_helper(
    repo_root: &Path,
    target_home: &Path,
    username: &str,
    appimage: Option<&Path>,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<String> {
    deploy_file_checked(
        &repo_root.join("assets/openwhispr/openwhispr-toggle"),
        &target_home.join(".local/bin/openwhispr-toggle"),
        ".local/bin/openwhispr-toggle",
        Some(0o755),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        dry_run,
    )?;
    deploy_file_checked(
        &repo_root.join("assets/openwhispr/openwhispr-binds.lua"),
        &target_home.join(".config/hypr/openwhispr-binds.lua"),
        ".config/hypr/openwhispr-binds.lua",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        dry_run,
    )?;
    deploy_file_checked(
        &repo_root.join("assets/openwhispr/open-whispr.png"),
        &target_home.join(".local/share/icons/hicolor/256x256/apps/open-whispr.png"),
        ".local/share/icons/hicolor/256x256/apps/open-whispr.png",
        Some(0o644),
        target_home,
        username,
        None,
        false,
        backup,
        state,
        dry_run,
    )?;
    if let Some(app) = appimage
        && !dry_run
    {
        let content = format!("{}\n", app.display());
        write_bytes_if_changed(
            &target_home.join(".config/openwhispr-appimage-path"),
            content.as_bytes(),
            Some(0o644),
        )?;
    }
    for desk in ["openwhispr.desktop", "openwhispr-url-handler.desktop"] {
        let src = repo_root.join("assets/openwhispr").join(desk);
        let rel = format!(".local/share/applications/{desk}");
        let dst = target_home.join(&rel);
        let mut text = fs::read_to_string(&src)?
            .replace("__HOME__", &target_home.to_string_lossy());
        if let Some(app) = appimage {
            text = text
                .lines()
                .map(|l| {
                    if l.starts_with("Exec=") {
                        format!("Exec={} %U", app.display())
                    } else {
                        l.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
        }
        if dst.is_file() && fs::read_to_string(&dst).ok().as_deref() == Some(text.as_str()) {
            continue;
        }
        backup.backup_rel(&rel)?;
        if !dry_run {
            write_atomic(&dst, text.as_bytes(), Some(0o644))?;
        }
    }
    Ok("Installed OpenWhispr helper, Hyprland binds, desktop entries, and icon".to_string())
}

pub fn pick_openwhispr_asset(json: &serde_json::Value) -> Option<(String, String, f64)> {
    for asset in json.get("assets")?.as_array()? {
        let name = asset.get("name")?.as_str()?;
        if name.ends_with(".AppImage") && name.contains("x86_64") {
            let url = asset.get("browser_download_url")?.as_str()?;
            let mb = asset.get("size").and_then(|v| v.as_f64()).unwrap_or(0.0) / (1024.0 * 1024.0);
            return Some((name.to_string(), url.to_string(), mb));
        }
    }
    None
}

pub fn download_openwhispr_appimage(target_home: &Path, dry_run: bool) -> Result<Option<PathBuf>> {
    if dry_run {
        return Ok(None);
    }
    if !command_exists("curl") {
        return Ok(None);
    }
    let meta_out = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: caelestia-setup",
            "https://api.github.com/repos/OpenWhispr/openwhispr/releases/latest",
        ])
        .output()?;
    if !meta_out.status.success() {
        return Ok(None);
    }
    let json: serde_json::Value = serde_json::from_slice(&meta_out.stdout)?;
    let Some((name, url, _mb)) = pick_openwhispr_asset(&json) else {
        return Ok(None);
    };
    let dl_dir = target_home.join("Downloads");
    fs::create_dir_all(&dl_dir)?;
    let dest = dl_dir.join(&name);
    let part = dl_dir.join(format!("{name}.part"));
    let status = Command::new("curl")
        .args(["-fL", "--progress-bar", &url, "-o"])
        .arg(&part)
        .status()?;
    if status.success() {
        fs::rename(&part, &dest)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
        }
        Ok(Some(dest))
    } else {
        let _ = fs::remove_file(&part);
        Ok(None)
    }
}

pub fn install_isle_extension(dry_run: bool) -> Result<String> {
    if dry_run {
        return Ok("[dry-run] would run official zickrian/isle get.sh".to_string());
    }
    if !command_exists("curl") {
        return Ok("Skipped Isle: curl not found".to_string());
    }
    let status = Command::new("bash")
        .args([
            "-c",
            "curl -fsSL https://raw.githubusercontent.com/zickrian/isle/main/get.sh | bash",
        ])
        .status()?;
    if status.success() {
        Ok("Installed Isle GNOME extension (re-login on Wayland to load)".to_string())
    } else {
        Ok("Isle installer failed; continuing".to_string())
    }
}

pub fn install_opencode_package(dry_run: bool) -> Result<String> {
    if dry_run {
        return Ok("[dry-run] would run: sudo pacman -S --needed --noconfirm opencode".to_string());
    }
    let status = Command::new("sudo")
        .args(["pacman", "-S", "--needed", "--noconfirm", "opencode"])
        .status()?;
    if status.success() {
        Ok("Installed opencode via pacman".to_string())
    } else {
        Ok("opencode install failed; continuing".to_string())
    }
}

/// Strictly idempotent starter live video downloader (~179 MB GitHub Release tarball).
/// Skips silently if `live_wallpaper_dir` already contains at least one video file.
pub fn download_starter_videos(
    url: &str,
    live_wallpaper_dir: &Path,
    dry_run: bool,
) -> Result<String> {
    let existing = crate::detect::environment::count_media_files(live_wallpaper_dir, false);
    if existing > 0 {
        return Ok(format!(
            "Skipped starter videos ({existing} video(s) already in {})",
            live_wallpaper_dir.display()
        ));
    }
    if dry_run {
        return Ok(format!(
            "[dry-run] would download starter videos from {url} -> {}",
            live_wallpaper_dir.display()
        ));
    }
    if !command_exists("curl") || !command_exists("tar") {
        return Ok("Skipped starter videos: curl or tar not found".to_string());
    }
    fs::create_dir_all(live_wallpaper_dir)?;
    let tmp_tar = std::env::temp_dir().join(format!("starter-videos-{}.tar.gz", std::process::id()));
    let status = Command::new("curl")
        .args(["-fL", "--progress-bar", url, "-o"])
        .arg(&tmp_tar)
        .status()?;
    if !status.success() {
        let _ = fs::remove_file(&tmp_tar);
        return Ok("Starter video download failed; continuing without sample videos".to_string());
    }
    let extracted = Command::new("tar")
        .arg("-xzf")
        .arg(&tmp_tar)
        .arg("-C")
        .arg(live_wallpaper_dir)
        .status()?;
    let _ = fs::remove_file(&tmp_tar);
    if extracted.success() {
        let count = crate::detect::environment::count_media_files(live_wallpaper_dir, false);
        Ok(format!(
            "Downloaded & extracted {count} starter video(s) to {}",
            live_wallpaper_dir.display()
        ))
    } else {
        Ok("Failed to extract starter-videos.tar.gz; continuing".to_string())
    }
}
