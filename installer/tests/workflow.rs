use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_caelestia-setup"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("installer sits under repo root")
        .to_path_buf()
}

fn make_temp_home(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "caelestia-setup-test-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_setup(target_home: &Path, args: &[&str]) -> std::process::Output {
    Command::new(bin_path())
        .arg("--repo")
        .arg(repo_root())
        .arg("--target-home")
        .arg(target_home)
        .args(args)
        .output()
        .expect("failed to execute caelestia-setup")
}

#[test]
fn detect_outputs_valid_json() {
    let home = make_temp_home("detect");
    let out = run_setup(&home, &["detect", "--json"]);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert!(val.get("hardware").is_some());
    assert!(val.get("environment").is_some());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn low_end_plan_excludes_va_wall_and_nvidia() {
    let home = make_temp_home("plan-low");
    let out = run_setup(
        &home,
        &[
            "plan",
            "--profile",
            "low-end",
            "--gpu-mode",
            "none",
            "--skip-packages",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let comps = val["resolved_components"].as_array().unwrap();
    assert!(!comps.iter().any(|c| c == "va_wall"));
    assert!(!comps.iter().any(|c| c == "gpu_helpers"));
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn dry_run_makes_no_writes() {
    let home = make_temp_home("dry-run");
    let out = run_setup(
        &home,
        &[
            "install",
            "--profile",
            "minimal",
            "--gpu-mode",
            "none",
            "--yes",
            "--dry-run",
            "--skip-packages",
            "--skip-system",
            "--skip-dconf",
            "--skip-wallpapers",
        ],
    );
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let entries: Vec<_> = fs::read_dir(&home).unwrap().collect();
    assert!(entries.is_empty(), "dry-run wrote files: {:?}", entries);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn full_lifecycle_install_verify_drift_update_rollback() {
    let home = make_temp_home("lifecycle");
    // Pre-existing file to verify backup & restore
    let pre_kitty = home.join(".config/kitty/kitty.conf");
    fs::create_dir_all(pre_kitty.parent().unwrap()).unwrap();
    fs::write(&pre_kitty, "# original user kitty config\n").unwrap();

    // 1. Fresh install (minimal, no sudo, safe fake home)
    let out = run_setup(
        &home,
        &[
            "install",
            "--profile",
            "minimal",
            "--gpu-mode",
            "none",
            "--yes",
            "--skip-packages",
            "--skip-system",
            "--skip-dconf",
            "--skip-wallpapers",
        ],
    );
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(home.join(".config/hypr/hyprland.lua").is_file());
    assert!(home.join(".config/caelestia/shell.json").is_file());
    assert!(home.join(".local/state/caelestia/scheme.json").is_file());

    // 2. Verify passes with 0 failures
    let ver = run_setup(&home, &["verify", "--json"]);
    assert!(ver.status.success());
    let ver_json: serde_json::Value = serde_json::from_slice(&ver.stdout).unwrap();
    let failed = ver_json["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["status"] == "fail")
        .count();
    assert_eq!(failed, 0, "verify had failures: {ver_json}");

    // 3. Simulate local user edit -> check status & update preserves local edit
    let edited = home.join(".config/kitty/kitty.conf");
    fs::write(&edited, "# user custom edit\n").unwrap();
    let st = run_setup(&home, &["status", "--json"]);
    assert!(st.status.success());
    let st_json: serde_json::Value = serde_json::from_slice(&st.stdout).unwrap();
    assert!(st_json["local_modifications"].as_u64().unwrap() >= 1);

    let upd = run_setup(&home, &["update", "--yes"]);
    assert!(upd.status.success(), "stderr: {}", String::from_utf8_lossy(&upd.stderr));
    assert_eq!(fs::read_to_string(&edited).unwrap(), "# user custom edit\n");

    // 4. Repeat install is idempotent and preserves local edit
    let out2 = run_setup(
        &home,
        &[
            "install",
            "--profile",
            "minimal",
            "--gpu-mode",
            "none",
            "--yes",
            "--skip-packages",
            "--skip-system",
            "--skip-dconf",
            "--skip-wallpapers",
        ],
    );
    assert!(out2.status.success());
    assert_eq!(fs::read_to_string(&edited).unwrap(), "# user custom edit\n");

    // 5. Rollback restores original pre-existing kitty.conf
    let list = run_setup(&home, &["rollback", "--list"]);
    assert!(list.status.success());
    let first_line = String::from_utf8_lossy(&list.stdout)
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_string();
    let backup_id = first_line.split_whitespace().next().unwrap();
    let rb = run_setup(&home, &["rollback", "--id", backup_id, "--yes"]);
    assert!(rb.status.success(), "stderr: {}", String::from_utf8_lossy(&rb.stderr));

    // Confirm latest backup list includes our original snapshot and restore the oldest one
    let backups: Vec<String> = String::from_utf8_lossy(&list.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    if let Some(oldest) = backups.last() {
        let rb_old = run_setup(&home, &["rollback", "--id", oldest, "--yes"]);
        assert!(rb_old.status.success());
    }
    let restored = fs::read_to_string(&pre_kitty).unwrap();
    assert_eq!(restored, "# original user kitty config\n");

    let _ = fs::remove_dir_all(&home);
}
