use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::backup::BackupSession;
use crate::deploy::{FileSyncOutcome, deploy_file_checked};
use crate::error::Result;
use crate::state::{InstallState, sha256_file};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftStatus {
    UpToDate,
    UpstreamUpdated,
    LocalModified,
    BothChanged,
    MissingLocally,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftItem {
    pub rel_path: String,
    pub status: DriftStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateReport {
    pub current_commit: Option<String>,
    pub commits_behind: Option<usize>,
    pub drift: Vec<DriftItem>,
}

impl UpdateReport {
    pub fn pending_updates(&self) -> usize {
        self.drift
            .iter()
            .filter(|d| {
                matches!(
                    d.status,
                    DriftStatus::UpstreamUpdated
                        | DriftStatus::BothChanged
                        | DriftStatus::MissingLocally
                )
            })
            .count()
    }

    pub fn local_modifications(&self) -> usize {
        self.drift
            .iter()
            .filter(|d| matches!(d.status, DriftStatus::LocalModified | DriftStatus::BothChanged))
            .count()
    }
}

pub fn check_updates(repo_root: &Path, target_home: &Path, fetch: bool) -> Result<UpdateReport> {
    if fetch {
        let _ = Command::new("git")
            .args(["-C", &repo_root.to_string_lossy(), "fetch", "--quiet"])
            .status();
    }

    let current_commit = crate::executor::git_head_commit(repo_root);
    let commits_behind = Command::new("git")
        .args([
            "-C",
            &repo_root.to_string_lossy(),
            "rev-list",
            "--count",
            "HEAD..@{u}",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<usize>().ok());

    let state = InstallState::load(target_home)?;
    let mut drift = Vec::new();

    for (rel, rec) in &state.deployed_files {
        let src = repo_root.join("home").join(rel);
        let dst = target_home.join(rel);
        if !src.is_file() {
            continue;
        }
        let repo_hash = sha256_file(&src)?;
        if !dst.is_file() {
            drift.push(DriftItem {
                rel_path: rel.clone(),
                status: DriftStatus::MissingLocally,
            });
            continue;
        }
        let live_hash = sha256_file(&dst)?;
        let upstream_changed = repo_hash != rec.source_sha256;
        let local_changed = live_hash != rec.deployed_sha256;

        let status = match (upstream_changed, local_changed) {
            (false, false) => DriftStatus::UpToDate,
            (true, false) => DriftStatus::UpstreamUpdated,
            (false, true) => DriftStatus::LocalModified,
            (true, true) => DriftStatus::BothChanged,
        };
        if status != DriftStatus::UpToDate {
            drift.push(DriftItem {
                rel_path: rel.clone(),
                status,
            });
        }
    }

    drift.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(UpdateReport {
        current_commit,
        commits_behind,
        drift,
    })
}

pub fn apply_updates(
    repo_root: &Path,
    target_home: &Path,
    username: &str,
    report: &UpdateReport,
    overwrite_local: bool,
    dry_run: bool,
) -> Result<(usize, usize, Option<String>)> {
    let mut state = InstallState::load(target_home)?;
    let mut backup = BackupSession::new(target_home, "config update", dry_run);
    let mut updated = 0usize;
    let mut preserved = 0usize;

    for item in &report.drift {
        match item.status {
            DriftStatus::UpToDate => continue,
            DriftStatus::LocalModified if !overwrite_local => {
                preserved += 1;
                continue;
            }
            DriftStatus::BothChanged if !overwrite_local => {
                preserved += 1;
                continue;
            }
            _ => {}
        }
        let src = repo_root.join("home").join(&item.rel_path);
        let dst = target_home.join(&item.rel_path);
        let outcome = deploy_file_checked(
            &src,
            &dst,
            &item.rel_path,
            None,
            target_home,
            username,
            None,
            !overwrite_local,
            &mut backup,
            &mut state,
            dry_run,
        )?;
        match outcome {
            FileSyncOutcome::Created | FileSyncOutcome::Updated => updated += 1,
            FileSyncOutcome::PreservedLocal => preserved += 1,
            FileSyncOutcome::UpToDate => {}
        }
    }

    let backup_path = backup.finalize()?;
    if !dry_run {
        if backup_path.is_some() {
            state.last_backup_id = Some(backup.id.clone());
        }
        state.last_repo_commit = crate::executor::git_head_commit(repo_root);
        state.save(target_home)?;
    }

    Ok((updated, preserved, backup_path.map(|p| p.display().to_string())))
}
