use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state::InstallState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyCheck {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyReport {
    pub checks: Vec<VerifyCheck>,
}

impl VerifyReport {
    pub fn passed(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Pass)
            .count()
    }

    pub fn warned(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Warn)
            .count()
    }

    pub fn failed(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .count()
    }
}

pub fn verify_installation(target_home: &Path) -> VerifyReport {
    let mut checks = Vec::new();
    let state = InstallState::load(target_home).unwrap_or_default();

    // Interruption check
    checks.push(if state.in_progress {
        VerifyCheck {
            name: "Install journal".into(),
            status: CheckStatus::Warn,
            detail: "Previous run was interrupted — consider running rollback or re-running install".into(),
        }
    } else {
        VerifyCheck {
            name: "Install journal".into(),
            status: CheckStatus::Pass,
            detail: "Clean (no interrupted installation)".into(),
        }
    });

    // Core config checks
    for (label, rel) in [
        ("Hyprland config", ".config/hypr/hyprland.lua"),
        ("Caelestia shell.json", ".config/caelestia/shell.json"),
        ("Caelestia scheme.json", ".local/state/caelestia/scheme.json"),
        ("Caelestia hypr-user.lua", ".config/caelestia/hypr-user.lua"),
    ] {
        let p = target_home.join(rel);
        checks.push(if p.is_file() {
            VerifyCheck {
                name: label.into(),
                status: CheckStatus::Pass,
                detail: format!("Present ({rel})"),
            }
        } else {
            VerifyCheck {
                name: label.into(),
                status: CheckStatus::Fail,
                detail: format!("Missing ({rel})"),
            }
        });
    }

    // Secure file permissions on shell.json & scheme.json
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (label, rel, expected) in [
            ("shell.json mode", ".config/caelestia/shell.json", 0o600),
            ("scheme.json mode", ".local/state/caelestia/scheme.json", 0o600),
            ("next-wallpaper exec", ".local/bin/next-wallpaper", 0o755),
        ] {
            let p = target_home.join(rel);
            if let Ok(meta) = fs::metadata(&p) {
                let actual = meta.permissions().mode() & 0o777;
                if actual == expected {
                    checks.push(VerifyCheck {
                        name: label.into(),
                        status: CheckStatus::Pass,
                        detail: format!("{actual:o}"),
                    });
                } else {
                    checks.push(VerifyCheck {
                        name: label.into(),
                        status: CheckStatus::Warn,
                        detail: format!("Expected {expected:o}, got {actual:o}"),
                    });
                }
            }
        }
    }

    // JSON validity of shell.json
    let shell_json = target_home.join(".config/caelestia/shell.json");
    if shell_json.is_file() {
        let ok = fs::read_to_string(&shell_json)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .is_some();
        checks.push(VerifyCheck {
            name: "shell.json syntax".into(),
            status: if ok {
                CheckStatus::Pass
            } else {
                CheckStatus::Fail
            },
            detail: if ok {
                "Valid JSON".into()
            } else {
                "Invalid JSON".into()
            },
        });
    }

    // Symlink check on Pictures/Wallpapers
    let wall_link = target_home.join("Pictures/Wallpapers");
    if fs::symlink_metadata(&wall_link).is_ok() {
        checks.push(if wall_link.is_dir() {
            VerifyCheck {
                name: "Pictures/Wallpapers".into(),
                status: CheckStatus::Pass,
                detail: "Valid wallpaper directory/link".into(),
            }
        } else {
            VerifyCheck {
                name: "Pictures/Wallpapers".into(),
                status: CheckStatus::Warn,
                detail: "Broken symlink — point to an existing folder".into(),
            }
        });
    }

    // Optional va-wall check if component was installed
    if state.installed_components.iter().any(|c| c == "va_wall") {
        let bin = target_home.join(".local/bin/va-wall");
        let unit = target_home.join(".config/systemd/user/graphical-session.target.wants/va-wall.service");
        checks.push(if bin.is_file() && fs::symlink_metadata(&unit).is_ok() {
            VerifyCheck {
                name: "va-wall daemon".into(),
                status: CheckStatus::Pass,
                detail: "Binary installed & user unit enabled".into(),
            }
        } else {
            VerifyCheck {
                name: "va-wall daemon".into(),
                status: CheckStatus::Warn,
                detail: "va-wall binary or systemd link missing (build tools/libs may have been absent)".into(),
            }
        });
    }

    VerifyReport { checks }
}
