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
    let pre_kitty = home.join(".config/kitty/kitty.conf");
    fs::create_dir_all(pre_kitty.parent().unwrap()).unwrap();
    fs::write(&pre_kitty, "# original user kitty config\n").unwrap();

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

    let edited = home.join(".config/kitty/kitty.conf");
    fs::write(&edited, "# user custom edit\n").unwrap();
    let st = run_setup(&home, &["status", "--json"]);
    assert!(st.status.success());
    let st_json: serde_json::Value = serde_json::from_slice(&st.stdout).unwrap();
    assert!(st_json["local_modifications"].as_u64().unwrap() >= 1);

    let upd = run_setup(&home, &["update", "--yes"]);
    assert!(upd.status.success(), "stderr: {}", String::from_utf8_lossy(&upd.stderr));
    assert_eq!(fs::read_to_string(&edited).unwrap(), "# user custom edit\n");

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

    let list = run_setup(&home, &["rollback", "--list"]);
    assert!(list.status.success());
    let backups: Vec<String> = String::from_utf8_lossy(&list.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    if let Some(oldest) = backups.last() {
        let rb_old = run_setup(&home, &["rollback", "--id", oldest, "--yes"]);
        assert!(rb_old.status.success());
    }
    assert_eq!(
        fs::read_to_string(&pre_kitty).unwrap(),
        "# original user kitty config\n"
    );

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn strict_idempotency_second_run_is_noop() {
    let home = make_temp_home("idempotent");
    let args = [
        "install",
        "--profile",
        "workstation",
        "--gpu-mode",
        "none",
        "--yes",
        "--skip-packages",
        "--skip-system",
        "--skip-dconf",
        "--skip-wallpapers",
    ];

    // Run 1: fresh deploy
    let run1 = run_setup(&home, &args);
    assert!(
        run1.status.success(),
        "run1 stderr: {}",
        String::from_utf8_lossy(&run1.stderr)
    );
    let backups_after_1 = run_setup(&home, &["rollback", "--list"]);
    let count_1 = String::from_utf8_lossy(&backups_after_1.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();

    // Simulate Caelestia dynamic theme regeneration & a user local edit
    let scheme = home.join(".local/state/caelestia/scheme.json");
    let custom_scheme = "{\"name\":\"custom-dynamic\",\"mode\":\"dark\"}\n";
    fs::write(&scheme, custom_scheme).unwrap();

    let kitty = home.join(".config/kitty/kitty.conf");
    fs::write(&kitty, "# user local tweak\n").unwrap();

    // Snapshot mtime of transformed files (shell.json & next-wallpaper)
    let shell_json = home.join(".config/caelestia/shell.json");
    let next_wall = home.join(".local/bin/next-wallpaper");
    let shell_mtime_1 = fs::metadata(&shell_json).unwrap().modified().unwrap();
    let wall_mtime_1 = fs::metadata(&next_wall).unwrap().modified().unwrap();

    std::thread::sleep(std::time::Duration::from_millis(50));

    // Run 2: exact same install command must be a complete no-op!
    let run2 = run_setup(&home, &args);
    assert!(
        run2.status.success(),
        "run2 stderr: {}",
        String::from_utf8_lossy(&run2.stderr)
    );
    let stdout2 = String::from_utf8_lossy(&run2.stdout);
    assert!(
        stdout2.contains("0 new, 0 updated"),
        "expected 0 new, 0 updated on second run, got:\n{stdout2}"
    );

    // Zero new backup snapshots created on run 2
    let backups_after_2 = run_setup(&home, &["rollback", "--list"]);
    let count_2 = String::from_utf8_lossy(&backups_after_2.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    assert_eq!(count_1, count_2, "second run created spurious backup!");

    // Transformed files were NOT rewritten
    assert_eq!(
        fs::metadata(&shell_json).unwrap().modified().unwrap(),
        shell_mtime_1,
        "shell.json was needlessly rewritten on run 2"
    );
    assert_eq!(
        fs::metadata(&next_wall).unwrap().modified().unwrap(),
        wall_mtime_1,
        "next-wallpaper was needlessly rewritten on run 2"
    );

    // Dynamic scheme.json and local kitty.conf edit were preserved intact
    assert_eq!(fs::read_to_string(&scheme).unwrap(), custom_scheme);
    assert_eq!(fs::read_to_string(&kitty).unwrap(), "# user local tweak\n");

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn starter_videos_skipped_when_folder_already_has_video() {
    let home = make_temp_home("starter-skip");
    let vids = home.join("Videos/Wallpapers");
    fs::create_dir_all(&vids).unwrap();
    fs::write(vids.join("existing.mp4"), b"dummy").unwrap();

    let out = run_setup(
        &home,
        &[
            "plan",
            "--profile",
            "full",
            "--gpu-mode",
            "intel",
            "--skip-packages",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let step = val["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "va_wall_starter_videos")
        .expect("starter videos step present");
    let reason = step["skip_reason"].as_str().unwrap_or("");
    assert!(reason.contains("already present"), "unexpected skip_reason: {reason}");

    let _ = fs::remove_dir_all(&home);
}
