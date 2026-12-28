use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::{Result, SetupError};
use crate::state::InstallState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupItem {
    pub rel_path: String,
    pub existed_before: bool,
    pub is_dir: bool,
    pub is_symlink: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub reason: String,
    pub items: Vec<BackupItem>,
}

pub struct BackupSession {
    pub id: String,
    pub root: PathBuf,
    manifest: BackupManifest,
    home: PathBuf,
    dry_run: bool,
}

impl BackupSession {
    pub fn new(home: &Path, reason: &str, dry_run: bool) -> Self {
        let now = Utc::now();
        let base_id = format!("backup-{}", now.format("%Y%m%d-%H%M%S-%3f"));
        let backups_root = InstallState::backups_dir(home);
        let mut id = base_id.clone();
        let mut counter = 1u32;
        while backups_root.join(&id).exists() {
            id = format!("{base_id}-{counter}");
            counter += 1;
        }
        let root = backups_root.join(&id);
        Self {
            id: id.clone(),
            root,
            manifest: BackupManifest {
                id,
                created_at: now,
                reason: reason.to_string(),
                items: Vec::new(),
            },
            home: home.to_path_buf(),
            dry_run,
        }
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.manifest.items.is_empty()
    }

    /// Safely snapshot a target relative path (file, directory, or symlink) before modifying it.
    pub fn backup_rel(&mut self, rel: &str) -> Result<()> {
        if self.manifest.items.iter().any(|i| i.rel_path == rel) {
            return Ok(());
        }
        let target = self.home.join(rel);
        let meta = match fs::symlink_metadata(&target) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.manifest.items.push(BackupItem {
                    rel_path: rel.to_string(),
                    existed_before: false,
                    is_dir: false,
                    is_symlink: false,
                });
                return Ok(());
            }
            Err(source) => {
                return Err(SetupError::IoPath {
                    path: target,
                    source,
                });
            }
        };

        let is_symlink = meta.file_type().is_symlink();
        let is_dir = meta.file_type().is_dir();

        if !self.dry_run {
            let dest = self.root.join("files").join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|source| SetupError::IoPath {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            if is_symlink {
                let link_target = fs::read_link(&target).map_err(|source| SetupError::IoPath {
                    path: target.clone(),
                    source,
                })?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(&link_target, &dest).map_err(|source| {
                    SetupError::IoPath {
                        path: dest.clone(),
                        source,
                    }
                })?;
            } else if is_dir {
                copy_dir_recursive(&target, &dest)?;
            } else {
                fs::copy(&target, &dest).map_err(|source| SetupError::IoPath {
                    path: target.clone(),
                    source,
                })?;
            }
        }

        self.manifest.items.push(BackupItem {
            rel_path: rel.to_string(),
            existed_before: true,
            is_dir,
            is_symlink,
        });
        Ok(())
    }

    pub fn finalize(&self) -> Result<Option<PathBuf>> {
        if self.dry_run || self.manifest.items.is_empty() {
            return Ok(None);
        }
        fs::create_dir_all(&self.root).map_err(|source| SetupError::IoPath {
            path: self.root.clone(),
            source,
        })?;
        let manifest_path = self.root.join("manifest.json");
        let data = serde_json::to_string_pretty(&self.manifest)?;
        fs::write(&manifest_path, format!("{data}\n")).map_err(|source| SetupError::IoPath {
            path: manifest_path.clone(),
            source,
        })?;
        Ok(Some(self.root.clone()))
    }
}

pub fn list_backups(home: &Path) -> Result<Vec<BackupManifest>> {
    let dir = InstallState::backups_dir(home);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|source| SetupError::IoPath {
        path: dir.clone(),
        source,
    })? {
        let entry = entry?;
        let mpath = entry.path().join("manifest.json");
        if mpath.is_file() {
            let text = fs::read_to_string(&mpath).map_err(|source| SetupError::IoPath {
                path: mpath,
                source,
            })?;
            if let Ok(m) = serde_json::from_str::<BackupManifest>(&text) {
                out.push(m);
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

pub fn restore_backup(home: &Path, backup_id: &str, dry_run: bool) -> Result<Vec<String>> {
    let backup_root = InstallState::backups_dir(home).join(backup_id);
    let mpath = backup_root.join("manifest.json");
    if !mpath.is_file() {
        return Err(SetupError::BackupNotFound(backup_id.to_string()));
    }
    let text = fs::read_to_string(&mpath).map_err(|source| SetupError::IoPath {
        path: mpath,
        source,
    })?;
    let manifest: BackupManifest = serde_json::from_str(&text)?;
    let mut actions = Vec::new();

    for item in manifest.items.iter().rev() {
        let target = home.join(&item.rel_path);
        let stored = backup_root.join("files").join(&item.rel_path);

        if !item.existed_before {
            actions.push(format!("remove newly created: {}", item.rel_path));
            if !dry_run {
                remove_any(&target)?;
            }
            continue;
        }

        actions.push(format!("restore: {}", item.rel_path));
        if !dry_run {
            remove_any(&target)?;
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|source| SetupError::IoPath {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            if item.is_symlink {
                let link_target = fs::read_link(&stored).map_err(|source| SetupError::IoPath {
                    path: stored.clone(),
                    source,
                })?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(&link_target, &target).map_err(|source| {
                    SetupError::IoPath {
                        path: target.clone(),
                        source,
                    }
                })?;
            } else if item.is_dir {
                copy_dir_recursive(&stored, &target)?;
            } else if stored.is_file() {
                fs::copy(&stored, &target).map_err(|source| SetupError::IoPath {
                    path: target.clone(),
                    source,
                })?;
            }
        }
    }
    Ok(actions)
}

pub fn remove_any(path: &Path) -> Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(SetupError::IoPath {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path).map_err(|source| SetupError::IoPath {
            path: path.to_path_buf(),
            source,
        })?;
    } else {
        fs::remove_file(path).map_err(|source| SetupError::IoPath {
            path: path.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    for entry in WalkDir::new(src) {
        let entry = entry.map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?;
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?;
        let target = dst.join(rel);
        let ft = entry.file_type();
        if ft.is_symlink() {
            let link_target =
                fs::read_link(entry.path()).map_err(|source| SetupError::IoPath {
                    path: entry.path().to_path_buf(),
                    source,
                })?;
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).ok();
            }
            remove_any(&target)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(&link_target, &target).map_err(|source| {
                SetupError::IoPath {
                    path: target.clone(),
                    source,
                }
            })?;
        } else if ft.is_dir() {
            fs::create_dir_all(&target).map_err(|source| SetupError::IoPath {
                path: target.clone(),
                source,
            })?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|source| SetupError::IoPath {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::copy(entry.path(), &target).map_err(|source| SetupError::IoPath {
                path: target.clone(),
                source,
            })?;
            #[cfg(unix)]
            if let Ok(meta) = fs::metadata(entry.path()) {
                let _ = fs::set_permissions(&target, meta.permissions());
            }
        }
    }
    Ok(())
}
