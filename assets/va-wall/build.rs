use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run_ok(cmd: &mut Command, label: &str) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("failed to run {label}: {e}"));
    if !status.success() {
        panic!("{label} exited with {status}");
    }
}

fn pkg_config(flag: &str, pkgs: &[&str]) -> Vec<String> {
    let out = Command::new("pkg-config")
        .arg(flag)
        .args(pkgs)
        .output()
        .unwrap_or_else(|e| panic!("pkg-config {flag} failed: {e}"));
    if !out.status.success() {
        panic!(
            "pkg-config {flag} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .map(String::from)
        .collect()
}

fn generate_protocol(xml: &Path, name: &str, out_dir: &Path) -> (PathBuf, PathBuf) {
    let header = out_dir.join(format!("{name}-client-protocol.h"));
    let code = out_dir.join(format!("{name}-protocol.c"));
    run_ok(
        Command::new("wayland-scanner")
            .arg("client-header")
            .arg(xml)
            .arg(&header),
        &format!("wayland-scanner client-header {name}"),
    );
    run_ok(
        Command::new("wayland-scanner")
            .arg("private-code")
            .arg(xml)
            .arg(&code),
        &format!("wayland-scanner private-code {name}"),
    );
    (header, code)
}

fn main() {
    println!("cargo:rerun-if-changed=src/shim.c");
    println!("cargo:rerun-if-changed=protocols/wlr-layer-shell-unstable-v1.xml");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    let protocols = [
        (
            PathBuf::from("/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml"),
            "xdg-shell",
        ),
        (
            manifest_dir.join("protocols/wlr-layer-shell-unstable-v1.xml"),
            "wlr-layer-shell-unstable-v1",
        ),
        (
            PathBuf::from("/usr/share/wayland-protocols/stable/viewporter/viewporter.xml"),
            "viewporter",
        ),
        (
            PathBuf::from("/usr/share/wayland-protocols/stable/linux-dmabuf/linux-dmabuf-v1.xml"),
            "linux-dmabuf-v1",
        ),
    ];

    let mut c_sources = vec![manifest_dir.join("src/shim.c")];
    for (xml, name) in &protocols {
        let (_, code) = generate_protocol(xml, name, &out_dir);
        c_sources.push(code);
    }

    let pkgs = [
        "libva",
        "libva-drm",
        "libdrm",
        "libavformat",
        "libavcodec",
        "libavutil",
        "wayland-client",
    ];
    let cflags = pkg_config("--cflags", &pkgs);
    let libs = pkg_config("--libs", &pkgs);

    let mut objs = Vec::new();
    for src in &c_sources {
        let stem = src.file_stem().unwrap().to_str().unwrap();
        let obj = out_dir.join(format!("{stem}.o"));
        let mut cmd = Command::new("cc");
        cmd.arg("-O2")
            .arg("-fPIC")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Wno-unused-parameter")
            .arg("-I")
            .arg(&out_dir)
            .args(&cflags)
            .arg("-c")
            .arg(src)
            .arg("-o")
            .arg(&obj);
        run_ok(&mut cmd, &format!("cc {stem}.c"));
        objs.push(obj);
    }

    let lib = out_dir.join("libva_wall_shim.a");
    run_ok(
        Command::new("ar").arg("rcs").arg(&lib).args(&objs),
        "ar rcs libva_wall_shim.a",
    );

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=va_wall_shim");

    for flag in libs {
        if let Some(dir) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
        } else if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        }
    }
}
