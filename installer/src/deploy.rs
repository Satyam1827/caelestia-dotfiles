use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use walkdir::WalkDir;

use crate::backup::{BackupSession, remove_any};
use crate::config::{BrowserChoice, GpuMode, PersonalFileMode, UserPreferences};
use crate::error::{Result, SetupError};
use crate::state::{InstallState, sha256_bytes, sha256_file};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSyncOutcome {
    UpToDate,
    Created,
    Updated,
    PreservedLocal,
}

/// Deploy a single file with SHA-256 drift detection, backup, and placeholder substitution.
#[allow(clippy::too_many_arguments)]
pub fn deploy_file_checked(
    src: &Path,
    dst: &Path,
    rel_path: &str,
    mode: Option<u32>,
    home: &Path,
    username: &str,
    transform: Option<&dyn Fn(&str) -> String>,
    preserve_local: bool,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<FileSyncOutcome> {
    let raw_bytes = fs::read(src).map_err(|source| SetupError::IoPath {
        path: src.to_path_buf(),
        source,
    })?;
    let source_hash = sha256_bytes(&raw_bytes);

    let out_bytes = if let Some(tf) = transform {
        let s = String::from_utf8_lossy(&raw_bytes);
        let replaced = tf(&s);
        replaced.into_bytes()
    } else if raw_bytes.windows(8).any(|w| w == b"__HOME__" || w == b"__USER__") {
        let s = String::from_utf8_lossy(&raw_bytes)
            .replace("__HOME__", &home.to_string_lossy())
            .replace("__USER__", username);
        s.into_bytes()
    } else {
        raw_bytes
    };
    let target_hash = sha256_bytes(&out_bytes);

    if dst.is_file() {
        let live_hash = sha256_file(dst)?;
        if live_hash == target_hash {
            state.record_file(rel_path.to_string(), source_hash, live_hash);
            return Ok(FileSyncOutcome::UpToDate);
        }
        // If previously deployed and user edited locally, preserve when requested
        if preserve_local
            && let Some(prev) = state.deployed_files.get(rel_path)
            && live_hash != prev.deployed_sha256
        {
            return Ok(FileSyncOutcome::PreservedLocal);
        }
        backup.backup_rel(rel_path)?;
        if !dry_run {
            write_atomic(dst, &out_bytes, mode)?;
        }
        state.record_file(rel_path.to_string(), source_hash, target_hash);
        Ok(FileSyncOutcome::Updated)
    } else {
        backup.backup_rel(rel_path)?;
        if !dry_run {
            write_atomic(dst, &out_bytes, mode)?;
        }
        state.record_file(rel_path.to_string(), source_hash, target_hash);
        Ok(FileSyncOutcome::Created)
    }
}

/// Deploy a file or directory tree from `repo_root/home/<rel>` to `<target_home>/<rel>`.
/// Files that need personalized content (e.g. `shell.json`, `next-wallpaper`,
/// `gtk-3.0/bookmarks`) are transformed inline before SHA-256 comparison so
/// repeat runs never cause hash mismatch loops or spurious backups.
#[allow(clippy::too_many_arguments)]
pub fn deploy_home_rel(
    repo_root: &Path,
    target_home: &Path,
    rel: &str,
    username: &str,
    preserve_local: bool,
    va_wall_enabled: bool,
    wallpaper_dir: &Path,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<Vec<(String, FileSyncOutcome)>> {
    let src = repo_root.join("home").join(rel);
    if !src.exists() && fs::symlink_metadata(&src).is_err() {
        return Ok(Vec::new());
    }
    let mut results = Vec::new();
    if src.is_file() {
        let mode = file_mode(&src);
        let outcome = deploy_with_inline_transform(
            &src,
            &target_home.join(rel),
            rel,
            mode,
            target_home,
            username,
            va_wall_enabled,
            wallpaper_dir,
            preserve_local,
            backup,
            state,
            dry_run,
        )?;
        results.push((rel.to_string(), outcome));
    } else if src.is_dir() {
        for entry in WalkDir::new(&src) {
            let entry =
                entry.map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?;
            if !entry.file_type().is_file() {
                continue;
            }
            let sub_rel = entry
                .path()
                .strip_prefix(repo_root.join("home"))
                .map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?
                .to_string_lossy()
                .to_string();
            let mode = if sub_rel == ".config/caelestia/shell.json" {
                Some(0o600)
            } else {
                file_mode(entry.path())
            };
            let outcome = deploy_with_inline_transform(
                entry.path(),
                &target_home.join(&sub_rel),
                &sub_rel,
                mode,
                target_home,
                username,
                va_wall_enabled,
                wallpaper_dir,
                preserve_local,
                backup,
                state,
                dry_run,
            )?;
            results.push((sub_rel, outcome));
        }
    }
    Ok(results)
}

#[allow(clippy::too_many_arguments)]
fn deploy_with_inline_transform(
    src: &Path,
    dst: &Path,
    rel_path: &str,
    mode: Option<u32>,
    target_home: &Path,
    username: &str,
    va_wall_enabled: bool,
    wallpaper_dir: &Path,
    preserve_local: bool,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<FileSyncOutcome> {
    if rel_path == ".config/caelestia/shell.json" {
        let tf = |s: &str| transform_shell_json(s, target_home, username, va_wall_enabled);
        return deploy_file_checked(
            src,
            dst,
            rel_path,
            Some(0o600),
            target_home,
            username,
            Some(&tf),
            preserve_local,
            backup,
            state,
            dry_run,
        );
    }
    if rel_path == ".local/bin/next-wallpaper" {
        let tf = |s: &str| transform_next_wallpaper(s, wallpaper_dir);
        return deploy_file_checked(
            src,
            dst,
            rel_path,
            Some(0o755),
            target_home,
            username,
            Some(&tf),
            preserve_local,
            backup,
            state,
            dry_run,
        );
    }
    if rel_path == ".config/gtk-3.0/bookmarks" {
        let home_s = target_home.to_string_lossy().to_string();
        let tf = |s: &str| s.replace("/home/sachi", &home_s);
        return deploy_file_checked(
            src,
            dst,
            rel_path,
            Some(0o644),
            target_home,
            username,
            Some(&tf),
            preserve_local,
            backup,
            state,
            dry_run,
        );
    }
    deploy_file_checked(
        src,
        dst,
        rel_path,
        mode,
        target_home,
        username,
        None,
        preserve_local,
        backup,
        state,
        dry_run,
    )
}

fn transform_shell_json(
    text: &str,
    target_home: &Path,
    username: &str,
    va_wall_enabled: bool,
) -> String {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(text) else {
        return text.to_string();
    };
    let home_s = target_home.to_string_lossy();
    if let Some(actions) = val
        .get_mut("launcher")
        .and_then(|l| l.get_mut("actions"))
        .and_then(|a| a.as_array_mut())
    {
        actions.retain(|act| {
            va_wall_enabled || act.get("name").and_then(|v| v.as_str()) != Some("va-wall")
        });
        for act in actions.iter_mut() {
            if let Some(cmds) = act.get_mut("command").and_then(|c| c.as_array_mut()) {
                for item in cmds.iter_mut() {
                    if let Some(s) = item.as_str() {
                        *item = serde_json::Value::String(
                            s.replace("__HOME__", &home_s)
                                .replace("__USER__", username),
                        );
                    }
                }
            }
        }
    }
    serde_json::to_string_pretty(&val)
        .map(|s| format!("{s}\n"))
        .unwrap_or_else(|_| text.to_string())
}

fn transform_next_wallpaper(text: &str, wallpaper_dir: &Path) -> String {
    let mut out = Vec::new();
    let mut replaced = false;
    for line in text.lines() {
        if !replaced && line.starts_with("WALLPAPER_DIR=") {
            out.push(format!("WALLPAPER_DIR=\"{}\"", wallpaper_dir.display()));
            replaced = true;
        } else {
            out.push(line.to_string());
        }
    }
    format!("{}\n", out.join("\n"))
}

pub fn apply_browser_mime(
    repo_root: &Path,
    target_home: &Path,
    choice: BrowserChoice,
    backup: &mut BackupSession,
    dry_run: bool,
) -> Result<()> {
    let dst = target_home.join(".config/mimeapps.list");
    let src = repo_root.join("home/.config/mimeapps.list");
    if choice == BrowserChoice::Keep {
        if !dst.is_file() && src.is_file() && !dry_run {
            let bytes = fs::read(&src)?;
            write_atomic(&dst, &bytes, Some(0o644))?;
        }
        return Ok(());
    }
    let Some(bid) = choice.desktop_id() else {
        return Ok(());
    };
    let text = fs::read_to_string(&src).map_err(|source| SetupError::IoPath {
        path: src,
        source,
    })?;
    let mut in_added = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim() == "[Added Associations]" {
            in_added = true;
            out.push(line.to_string());
            continue;
        }
        if line.starts_with('[') {
            in_added = false;
            out.push(line.to_string());
            continue;
        }
        if let Some((key, _)) = line.split_once('=')
            && (key.starts_with("x-scheme-handler/http")
                || key.starts_with("x-scheme-handler/chrome")
                || key.starts_with("x-scheme-handler/about")
                || key.starts_with("x-scheme-handler/unknown")
                || key == "application/xhtml+xml"
                || key == "text/html"
                || key.starts_with("application/x-extension-"))
        {
            if in_added {
                out.push(format!("{key}={bid};"));
            } else {
                out.push(format!("{key}={bid}"));
            }
        } else {
            out.push(line.to_string());
        }
    }
    let rendered = format!("{}\n", out.join("\n"));
    if dst.is_file() && fs::read_to_string(&dst).ok().as_deref() == Some(rendered.as_str()) {
        return Ok(());
    }
    backup.backup_rel(".config/mimeapps.list")?;
    if !dry_run {
        write_atomic(&dst, rendered.as_bytes(), Some(0o644))?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn apply_gpu_helpers(
    repo_root: &Path,
    target_home: &Path,
    username: &str,
    gpu_mode: GpuMode,
    preserve_local: bool,
    backup: &mut BackupSession,
    state: &mut InstallState,
    dry_run: bool,
) -> Result<String> {
    let env_dst = target_home.join(".config/hypr/hyprland/env-gpu.lua");
    match gpu_mode {
        GpuMode::HybridIntelNvidia => {
            deploy_file_checked(
                &repo_root.join("assets/gpu/env-hybrid-intel-nvidia.lua"),
                &env_dst,
                ".config/hypr/hyprland/env-gpu.lua",
                Some(0o644),
                target_home,
                username,
                None,
                preserve_local,
                backup,
                state,
                dry_run,
            )?;
            for name in ["btop-gpu", "mpvpaper", "prime-run"] {
                let rel = format!(".local/bin/{name}");
                deploy_file_checked(
                    &repo_root.join("assets/gpu/bin").join(name),
                    &target_home.join(&rel),
                    &rel,
                    Some(0o755),
                    target_home,
                    username,
                    None,
                    preserve_local,
                    backup,
                    state,
                    dry_run,
                )?;
            }
            deploy_file_checked(
                &repo_root.join("assets/gpu/btop-gpu.conf"),
                &target_home.join(".config/btop/btop-gpu.conf"),
                ".config/btop/btop-gpu.conf",
                Some(0o644),
                target_home,
                username,
                None,
                preserve_local,
                backup,
                state,
                dry_run,
            )?;
            deploy_file_checked(
                &repo_root.join("assets/gpu/btop-gpu.desktop"),
                &target_home.join(".local/share/applications/btop-gpu.desktop"),
                ".local/share/applications/btop-gpu.desktop",
                Some(0o644),
                target_home,
                username,
                None,
                preserve_local,
                backup,
                state,
                dry_run,
            )?;
            tune_btop_conf(target_home, Some("mem net proc"), Some("intel"), dry_run)?;
            Ok("Applied hybrid Intel+NVIDIA env, prime-run, btop-gpu, mpvpaper wrapper".into())
        }
        GpuMode::Intel => {
            deploy_file_checked(
                &repo_root.join("assets/gpu/env-intel.lua"),
                &env_dst,
                ".config/hypr/hyprland/env-gpu.lua",
                Some(0o644),
                target_home,
                username,
                None,
                preserve_local,
                backup,
                state,
                dry_run,
            )?;
            tune_btop_conf(target_home, None, Some("intel"), dry_run)?;
            Ok("Applied Intel iGPU VA-API hints (no NVIDIA extras)".into())
        }
        GpuMode::Amd => {
            if !dry_run && env_dst.exists() {
                remove_any(&env_dst)?;
            }
            tune_btop_conf(target_home, None, Some("amd"), dry_run)?;
            Ok("Applied AMD profile (removed Intel Vulkan pin)".into())
        }
        GpuMode::Nvidia | GpuMode::None | GpuMode::Auto => {
            if !dry_run && env_dst.exists() {
                remove_any(&env_dst)?;
            }
            Ok("Kept GPU-agnostic Hyprland environment".into())
        }
    }
}

fn tune_btop_conf(
    target_home: &Path,
    shown_boxes: Option<&str>,
    shown_gpus: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let path = target_home.join(".config/btop/btop.conf");
    if !path.is_file() || dry_run {
        return Ok(());
    }
    let text = fs::read_to_string(&path).map_err(|source| SetupError::IoPath {
        path: path.clone(),
        source,
    })?;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(boxes) = shown_boxes
            && line.starts_with("shown_boxes = ")
        {
            out.push(format!("shown_boxes = \"{boxes}\""));
        } else if let Some(gpus) = shown_gpus
            && line.starts_with("shown_gpus = ")
        {
            out.push(format!("shown_gpus = \"{gpus}\""));
        } else {
            out.push(line.to_string());
        }
    }
    let rendered = format!("{}\n", out.join("\n"));
    if rendered != text {
        write_atomic(&path, rendered.as_bytes(), Some(0o644))?;
    }
    Ok(())
}

pub fn apply_personal_files(
    repo_root: &Path,
    target_home: &Path,
    prefs: &UserPreferences,
    backup: &mut BackupSession,
    dry_run: bool,
) -> Result<()> {
    match prefs.git_mode {
        PersonalFileMode::Skip => {}
        PersonalFileMode::Repo => {
            let src = repo_root.join("home/.gitconfig");
            if src.is_file() {
                backup.backup_rel(".gitconfig")?;
                if !dry_run {
                    let bytes = fs::read(&src)?;
                    write_atomic(&target_home.join(".gitconfig"), &bytes, Some(0o644))?;
                }
            }
        }
        PersonalFileMode::Custom => {
            if !prefs.git_name.is_empty() && !prefs.git_email.is_empty() && !dry_run {
                backup.backup_rel(".gitconfig")?;
                let gc = target_home.join(".gitconfig");
                let _ = Command::new("git")
                    .args(["config", "--file"])
                    .arg(&gc)
                    .args(["user.name", &prefs.git_name])
                    .status();
                let _ = Command::new("git")
                    .args(["config", "--file"])
                    .arg(&gc)
                    .args(["user.email", &prefs.git_email])
                    .status();
            }
        }
    }

    match prefs.face_mode {
        PersonalFileMode::Skip => {}
        PersonalFileMode::Repo => {
            let src = repo_root.join("home/.face");
            if src.is_file() {
                backup.backup_rel(".face")?;
                if !dry_run {
                    let bytes = fs::read(&src)?;
                    write_atomic(&target_home.join(".face"), &bytes, Some(0o644))?;
                }
            }
        }
        PersonalFileMode::Custom => {
            if let Some(p) = &prefs.face_path
                && p.is_file()
            {
                backup.backup_rel(".face")?;
                if !dry_run {
                    let bytes = fs::read(p)?;
                    write_atomic(&target_home.join(".face"), &bytes, Some(0o644))?;
                }
            }
        }
    }
    Ok(())
}

pub fn apply_autostart(repo_root: &Path, target_home: &Path, dry_run: bool) -> Result<()> {
    write_if_changed(
        &repo_root.join("home/.config/autostart/org.gnome.clocks.desktop"),
        &target_home.join(".config/autostart/org.gnome.clocks.desktop"),
        Some(0o644),
        dry_run,
    )?;
    if Path::new("/opt/freedownloadmanager/fdm").is_file() {
        write_if_changed(
            &repo_root.join("home/.config/autostart/FDM.desktop"),
            &target_home.join(".config/autostart/FDM.desktop"),
            Some(0o644),
            dry_run,
        )?;
    }
    Ok(())
}

pub fn apply_optional_desktop_entries(
    repo_root: &Path,
    target_home: &Path,
    dry_run: bool,
) -> Result<()> {
    let agy_bin = target_home.join(".local/bin/agy");
    if agy_bin.is_file() && !dry_run {
        let src = repo_root.join("assets/optional-apps/agy.desktop");
        if src.is_file() {
            let text = fs::read_to_string(&src)?
                .replace("__HOME__", &target_home.to_string_lossy());
            write_bytes_if_changed(
                &target_home.join(".local/share/applications/agy.desktop"),
                text.as_bytes(),
                Some(0o644),
            )?;
        }
    }
    let local_oc = target_home.join(".opencode/bin/opencode");
    let oc_bin: Option<PathBuf> = if local_oc.is_file() {
        Some(local_oc)
    } else if Path::new("/usr/bin/opencode").is_file() {
        Some(PathBuf::from("/usr/bin/opencode"))
    } else {
        None
    };
    if let Some(oc) = oc_bin
        && !dry_run
    {
        let src = repo_root.join("assets/optional-apps/opencode.desktop");
        if src.is_file() {
            let text = fs::read_to_string(&src)?
                .replace("__OPENCODE_BIN__", &oc.to_string_lossy());
            write_bytes_if_changed(
                &target_home.join(".local/share/applications/opencode.desktop"),
                text.as_bytes(),
                Some(0o644),
            )?;
        }
    }
    Ok(())
}

pub fn apply_caelestia_state(
    repo_root: &Path,
    target_home: &Path,
    force_theme: bool,
    backup: &mut BackupSession,
    dry_run: bool,
) -> Result<String> {
    let src_dir = repo_root.join("assets/caelestia-state");
    let dst_dir = target_home.join(".local/state/caelestia");
    let (mut created, mut skipped) = (0usize, 0usize);
    for name in ["scheme.json", "sequences.txt", "state.json"] {
        let src = src_dir.join(name);
        if !src.is_file() {
            continue;
        }
        let dst = dst_dir.join(name);
        // Never clobber an active dynamic palette Caelestia generated unless --force-theme
        if dst.is_file() && !force_theme {
            skipped += 1;
            continue;
        }
        let bytes = fs::read(&src)?;
        if dst.is_file() && fs::read(&dst).ok().as_deref() == Some(bytes.as_slice()) {
            skipped += 1;
            continue;
        }
        let rel = format!(".local/state/caelestia/{name}");
        backup.backup_rel(&rel)?;
        if !dry_run {
            let mode = if name == "scheme.json" {
                Some(0o600)
            } else {
                Some(0o644)
            };
            write_atomic(&dst, &bytes, mode)?;
        }
        created += 1;
    }
    // Bundled fallback wallpaper asset (only if missing)
    let bg_src = repo_root.join("assets/backgrounds");
    if bg_src.is_dir() && !dry_run {
        for entry in WalkDir::new(&bg_src).max_depth(2).into_iter().flatten() {
            if entry.file_type().is_file() {
                let dst = target_home
                    .join(".local/share/backgrounds")
                    .join(entry.file_name());
                if !dst.exists() {
                    let bytes = fs::read(entry.path())?;
                    write_atomic(&dst, &bytes, Some(0o644))?;
                }
            }
        }
    }
    Ok(format!("Theme state: {created} written, {skipped} preserved/up-to-date"))
}

fn write_if_changed(src: &Path, dst: &Path, mode: Option<u32>, dry_run: bool) -> Result<()> {
    if !src.is_file() || dry_run {
        return Ok(());
    }
    let bytes = fs::read(src)?;
    write_bytes_if_changed(dst, &bytes, mode)?;
    Ok(())
}

pub fn write_bytes_if_changed(dst: &Path, bytes: &[u8], mode: Option<u32>) -> Result<bool> {
    if dst.is_file() && fs::read(dst).ok().as_deref() == Some(bytes) {
        return Ok(false);
    }
    write_atomic(dst, bytes, mode)?;
    Ok(true)
}

pub fn write_atomic(dst: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|source| SetupError::IoPath {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let tmp = dst.with_extension("caelestia-tmp");
    fs::write(&tmp, bytes).map_err(|source| SetupError::IoPath {
        path: tmp.clone(),
        source,
    })?;
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(m));
    }
    fs::rename(&tmp, dst).map_err(|source| SetupError::IoPath {
        path: dst.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn file_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).ok().map(|m| m.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}
