use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::config::GpuMode;
use crate::error::{Result, SetupError};

pub fn enable_user_unit(target_home: &Path, unit: &str, target: &str, dry_run: bool) -> Result<()> {
    let wants = target_home
        .join(".config/systemd/user")
        .join(format!("{target}.wants"));
    let link = wants.join(unit);
    let desired = format!("../{unit}");
    // Already linked to exact target -> no-op
    if fs::read_link(&link).ok().and_then(|p| p.to_str().map(String::from)).as_deref()
        == Some(desired.as_str())
    {
        return Ok(());
    }
    if dry_run {
        return Ok(());
    }
    fs::create_dir_all(&wants).map_err(|source| SetupError::IoPath {
        path: wants.clone(),
        source,
    })?;
    if link.exists() || fs::symlink_metadata(&link).is_ok() {
        let _ = fs::remove_file(&link);
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(desired, &link).map_err(|source| {
        SetupError::IoPath {
            path: link,
            source,
        }
    })?;
    Ok(())
}

pub fn disable_user_unit(target_home: &Path, unit: &str, target: &str, dry_run: bool) -> Result<()> {
    let link = target_home
        .join(".config/systemd/user")
        .join(format!("{target}.wants"))
        .join(unit);
    if !dry_run && (link.exists() || fs::symlink_metadata(&link).is_ok()) {
        fs::remove_file(&link).map_err(|source| SetupError::IoPath {
            path: link,
            source,
        })?;
    }
    Ok(())
}

pub fn system_services_for_gpu(gpu_mode: GpuMode) -> Vec<&'static str> {
    let mut svcs = vec![
        "bluetooth.service",
        "NetworkManager.service",
        "systemd-timesyncd.service",
        "gdm.service",
    ];
    if gpu_mode.has_nvidia() {
        svcs.extend([
            "nvidia-suspend.service",
            "nvidia-resume.service",
            "nvidia-hibernate.service",
        ]);
    }
    svcs
}

pub fn enable_system_services(gpu_mode: GpuMode, dry_run: bool) -> Result<String> {
    let svcs = system_services_for_gpu(gpu_mode);
    let missing: Vec<&str> = svcs
        .into_iter()
        .filter(|s| {
            !Command::new("systemctl")
                .args(["is-enabled", "--quiet", s])
                .status()
                .map(|st| st.success())
                .unwrap_or(false)
        })
        .collect();
    if missing.is_empty() {
        return Ok("All target system services already enabled (skipped sudo)".to_string());
    }
    if dry_run {
        return Ok(format!("[dry-run] would enable: {}", missing.join(", ")));
    }
    let status = Command::new("sudo")
        .arg("systemctl")
        .arg("enable")
        .args(&missing)
        .status()?;
    if !status.success() {
        return Err(SetupError::CommandFailed {
            cmd: format!("sudo systemctl enable {}", missing.join(" ")),
            status: status.to_string(),
            stderr: String::new(),
        });
    }
    let startable: Vec<&str> = missing
        .iter()
        .copied()
        .filter(|s| {
            matches!(
                *s,
                "bluetooth.service" | "NetworkManager.service" | "systemd-timesyncd.service"
            )
        })
        .collect();
    if !startable.is_empty() {
        let _ = Command::new("sudo")
            .args(["systemctl", "start"])
            .args(&startable)
            .status();
    }
    Ok(format!("Enabled: {}", missing.join(", ")))
}

pub fn install_uinput_rule(repo_root: &Path, dry_run: bool) -> Result<String> {
    let src = repo_root.join("assets/udev/99-uinput.rules");
    if !src.is_file() {
        return Ok("uinput rule asset missing; skipped".to_string());
    }
    let dst = Path::new("/etc/udev/rules.d/99-uinput.rules");
    if dst.is_file()
        && let (Ok(sb), Ok(db)) = (fs::read(&src), fs::read(dst))
        && sb == db
    {
        return Ok("/etc/udev/rules.d/99-uinput.rules already up to date (skipped sudo)".to_string());
    }
    if dry_run {
        return Ok("[dry-run] would install /etc/udev/rules.d/99-uinput.rules".to_string());
    }
    let status = Command::new("sudo")
        .args(["install", "-m", "644"])
        .arg(&src)
        .arg("/etc/udev/rules.d/99-uinput.rules")
        .status()?;
    if !status.success() {
        return Err(SetupError::CommandFailed {
            cmd: "sudo install 99-uinput.rules".into(),
            status: status.to_string(),
            stderr: String::new(),
        });
    }
    let _ = Command::new("sudo")
        .args(["udevadm", "control", "--reload-rules"])
        .status();
    let _ = Command::new("sudo").args(["udevadm", "trigger"]).status();
    Ok("Installed /etc/udev/rules.d/99-uinput.rules".to_string())
}

pub fn add_user_to_input_group(username: &str, dry_run: bool) -> Result<String> {
    if dry_run {
        return Ok(format!("[dry-run] would run: sudo usermod -aG input {username}"));
    }
    let status = Command::new("sudo")
        .args(["usermod", "-aG", "input", username])
        .status()?;
    if !status.success() {
        return Err(SetupError::CommandFailed {
            cmd: format!("sudo usermod -aG input {username}"),
            status: status.to_string(),
            stderr: String::new(),
        });
    }
    Ok(format!("Added {username} to 'input' group (re-login required)"))
}

pub fn load_gnome_dconf(
    repo_root: &Path,
    target_home: &Path,
    gnome_wall: &Path,
    gnome_lock: &Path,
    enable_isle: bool,
    dry_run: bool,
) -> Result<String> {
    let pairs = [
        ("desktop.ini", "/org/gnome/desktop/"),
        ("shell.ini", "/org/gnome/shell/"),
        ("mutter.ini", "/org/gnome/mutter/"),
        ("nautilus.ini", "/org/gnome/nautilus/"),
        ("settings-daemon.ini", "/org/gnome/settings-daemon/"),
        ("console.ini", "/org/gnome/Console/"),
        ("extensions.ini", "/org/gnome/Extensions/"),
        ("tweaks.ini", "/org/gnome/tweaks/"),
        ("software.ini", "/org/gnome/software/"),
    ];
    if dry_run {
        return Ok(format!(
            "[dry-run] would load {} dconf files (isle enabled={enable_isle})",
            pairs.len()
        ));
    }
    let use_session = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    for (file, dpath) in pairs {
        let fpath = repo_root.join("gnome/dconf").join(file);
        if !fpath.is_file() {
            continue;
        }
        let mut content = fs::read_to_string(&fpath)?.replace("/home/sachi", &target_home.to_string_lossy());
        if file == "desktop.ini" {
            content = patch_desktop_ini(&content, gnome_wall, gnome_lock);
        } else if file == "shell.ini" && !enable_isle {
            content = content
                .replace(", 'isle@zickrian.github.io'", "")
                .replace("'isle@zickrian.github.io', ", "")
                .replace("'isle@zickrian.github.io'", "");
        }
        let mut cmd = if use_session {
            let mut c = Command::new("dconf");
            c.arg("load").arg(dpath);
            c
        } else {
            let mut c = Command::new("dbus-run-session");
            c.args(["--", "dconf", "load", dpath]);
            c
        };
        let mut child = cmd.stdin(Stdio::piped()).spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(content.as_bytes())?;
        }
        let _ = child.wait();
    }
    Ok("Loaded GNOME dconf settings".to_string())
}

fn patch_desktop_ini(content: &str, gnome_wall: &Path, gnome_lock: &Path) -> String {
    let mut section = String::new();
    let mut out = Vec::new();
    for line in content.lines() {
        if let Some(s) = line.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = s.to_string();
            out.push(line.to_string());
        } else if section == "background" && line.starts_with("picture-uri=") {
            out.push(format!("picture-uri='file://{}'", gnome_wall.display()));
        } else if section == "background" && line.starts_with("picture-uri-dark=") {
            out.push(format!("picture-uri-dark='file://{}'", gnome_wall.display()));
        } else if section == "screensaver" && line.starts_with("picture-uri=") {
            out.push(format!("picture-uri='file://{}'", gnome_lock.display()));
        } else {
            out.push(line.to_string());
        }
    }
    format!("{}\n", out.join("\n"))
}
