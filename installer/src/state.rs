use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::error::{Result, SetupError};

/// Hash of a file's contents (hex SHA-256).
pub fn sha256_file(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|source| SetupError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(sha256_bytes(&bytes))
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Deterministic SHA-256 of a directory tree (sorted relative paths + file contents).
pub fn sha256_dir(dir: &Path) -> Result<String> {
    let mut files = Vec::new();
    for entry in WalkDir::new(dir) {
        let entry = entry.map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?;
        if entry.file_type().is_file() {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    let mut hasher = Sha256::new();
    for path in files {
        let rel = path
            .strip_prefix(dir)
            .map_err(|e| SetupError::Io(std::io::Error::other(e.to_string())))?;
        hasher.update(rel.to_string_lossy().as_bytes());
        hasher.update([0u8]);
        let bytes = fs::read(&path).map_err(|source| SetupError::IoPath { path, source })?;
        hasher.update(&bytes);
        hasher.update([0u8]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployedFileRecord {
    pub rel_path: String,
    pub deployed_sha256: String,
    pub source_sha256: String,
    pub deployed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub step_id: String,
    pub description: String,
    pub status: String, // "completed" | "failed" | "skipped"
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallState {
    pub last_profile: Option<String>,
    pub last_gpu_mode: Option<String>,
    pub last_backup_id: Option<String>,
    pub last_repo_commit: Option<String>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub va_wall_source_hash: Option<String>,
    pub installed_components: Vec<String>,
    pub deployed_files: BTreeMap<String, DeployedFileRecord>,
    pub in_progress: bool,
    pub journal: Vec<JournalEntry>,
}

impl InstallState {
    pub fn state_dir(home: &Path) -> PathBuf {
        home.join(".local/state/caelestia-setup")
    }

    pub fn state_path(home: &Path) -> PathBuf {
        Self::state_dir(home).join("state.json")
    }

    pub fn backups_dir(home: &Path) -> PathBuf {
        Self::state_dir(home).join("backups")
    }

    #[allow(dead_code)]
    pub fn logs_dir(home: &Path) -> PathBuf {
        Self::state_dir(home).join("logs")
    }

    pub fn load(home: &Path) -> Result<Self> {
        let path = Self::state_path(home);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).map_err(|source| SetupError::IoPath {
            path: path.clone(),
            source,
        })?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        let path = Self::state_path(home);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| SetupError::IoPath {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, format!("{data}\n")).map_err(|source| SetupError::IoPath {
            path: tmp.clone(),
            source,
        })?;
        fs::rename(&tmp, &path).map_err(|source| SetupError::IoPath { path, source })?;
        Ok(())
    }

    pub fn record_file(&mut self, rel_path: String, source_sha256: String, deployed_sha256: String) {
        self.deployed_files.insert(
            rel_path.clone(),
            DeployedFileRecord {
                rel_path,
                deployed_sha256,
                source_sha256,
                deployed_at: Utc::now(),
            },
        );
    }

    pub fn record_journal(&mut self, step_id: &str, description: &str, status: &str) {
        self.journal.push(JournalEntry {
            step_id: step_id.to_string(),
            description: description.to_string(),
            status: status.to_string(),
            timestamp: Utc::now(),
        });
    }
}
