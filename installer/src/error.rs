use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SetupError {
    #[error("Repository root not found (expected manifests/components.toml under {0})")]
    RepoNotFound(PathBuf),

    #[error("Profile '{0}' not found in profiles/")]
    ProfileNotFound(String),

    #[error("Unknown component '{0}' referenced by profile '{1}'")]
    UnknownComponent(String, String),

    #[error("Component conflict detected: {0} conflicts with {1}")]
    ComponentConflict(String, String),

    #[error("Dependency cycle detected involving component '{0}'")]
    DependencyCycle(String),

    #[error("Refusing to run installer as root (elevated steps invoke sudo individually)")]
    RunningAsRoot,

    #[error("Unsupported operating system: {0} (targets Arch Linux)")]
    UnsupportedOs(String),

    #[error("Backup '{0}' not found")]
    BackupNotFound(String),

    #[error("Command failed: {cmd} ({status})\n{stderr}")]
    CommandFailed {
        cmd: String,
        status: String,
        stderr: String,
    },

    #[error("I/O error at {path}: {source}")]
    IoPath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("TOML parse error in {path}: {source}")]
    TomlParse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, SetupError>;
