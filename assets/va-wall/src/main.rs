mod config;
mod hypr;
mod ipc;
mod playlist;
mod tui;

use config::{
    AppConfig, BatteryMode, LoopMode, MixedPolicy, PaceMode, ThemeMode, TransitionMode,
    UnknownPolicy, WindowRules, ensure_default_files, expand_tilde, fit_str, load_config,
    load_rules, load_state, parse_bool, parse_fit, parse_scale, save_config, save_rules,
    save_state, scale_str,
};
use hypr::{
    VisibilityState, WindowInfo, evaluate_workspace, hyprland_socket_path, is_hyprlock_running,
    is_on_battery,
};
use ipc::IpcServer;
use playlist::{Playlist, scan_inputs};

use std::collections::HashMap;
use std::env;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[repr(C)]
struct VwWl {
    _private: [u8; 0],
}

#[repr(C)]
struct VwVideo {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn vw_wl_init(output_name: *const i8, layer: i32, verbose: i32) -> *mut VwWl;
    fn vw_wl_get_buffer_size(wl: *const VwWl, w: *mut u32, h: *mut u32);
    fn vw_wl_is_closed(wl: *const VwWl) -> i32;
    fn vw_wl_frame_pending(wl: *const VwWl) -> i32;
    fn vw_wl_poll(wl: *mut VwWl, timeout_ms: i32) -> i32;
    fn vw_wl_find_free_slot(wl: *const VwWl) -> i32;
    fn vw_wl_supports_nv12(wl: *const VwWl) -> i32;
    fn vw_wl_commit_slot(wl: *mut VwWl, slot_idx: i32) -> i32;
    fn vw_wl_destroy(wl: *mut VwWl, v: *mut VwVideo);

    fn vw_video_init(dev_path: *const i8, out_fmt: i32, verbose: i32) -> *mut VwVideo;
    fn vw_video_open_file(v: *mut VwVideo, path: *const i8) -> i32;
    fn vw_video_get_fps(v: *const VwVideo) -> f64;
    fn vw_video_get_info(
        v: *const VwVideo,
        w: *mut i32,
        h: *mut i32,
        fps: *mut f64,
        duration_s: *mut f64,
    );
    fn vw_probe_video_meta(
        path: *const i8,
        out_w: *mut i32,
        out_h: *mut i32,
        out_fps: *mut f64,
        out_dur: *mut f64,
        codec_buf: *mut i8,
        codec_len: i32,
        out_bitrate_kbps: *mut i64,
        out_bytes: *mut i64,
    ) -> i32;
    fn vw_video_seek_start(v: *mut VwVideo) -> i32;
    fn vw_video_setup_vebox_slots(v: *mut VwVideo, wl: *mut VwWl, out_w: u32, out_h: u32) -> i32;
    fn vw_video_decode_next(v: *mut VwVideo) -> i32;
    fn vw_video_process_to_slot_cb(
        v: *mut VwVideo,
        wl: *mut VwWl,
        slot_idx: i32,
        fit_mode: i32,
        scale_mode: i32,
        brightness: f32,
        contrast: f32,
        saturation: f32,
        hue: f32,
    ) -> i32;
    fn vw_video_snapshot_prev(v: *mut VwVideo, wl: *mut VwWl, slot_idx: i32) -> i32;
    fn vw_video_prepare_next(
        v: *mut VwVideo,
        fit_mode: i32,
        scale_mode: i32,
        brightness: f32,
        contrast: f32,
        saturation: f32,
        hue: f32,
    ) -> i32;
    fn vw_video_render_transition(
        v: *mut VwVideo,
        wl: *mut VwWl,
        slot_idx: i32,
        trans_mode: i32,
        progress: f32,
    ) -> i32;
    fn vw_video_export_direct_to_slot(v: *mut VwVideo, wl: *mut VwWl, slot_idx: i32) -> i32;
    fn vw_video_destroy(v: *mut VwVideo);

    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;
const SIGUSR1: i32 = 10;
const SIGUSR2: i32 = 12;

static SHOULD_QUIT: AtomicBool = AtomicBool::new(false);
static SIG_TOGGLE_PAUSE: AtomicBool = AtomicBool::new(false);
static SIG_NEXT: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(sig: i32) {
    match sig {
        SIGINT | SIGTERM => SHOULD_QUIT.store(true, Ordering::Relaxed),
        SIGUSR1 => SIG_TOGGLE_PAUSE.store(true, Ordering::Relaxed),
        SIGUSR2 => SIG_NEXT.store(true, Ordering::Relaxed),
        _ => {}
    }
}

struct CliOpts {
    output: Option<String>,
    layer: i32,
    fit_mode: Option<i32>,
    out_fmt: i32,
    scale_mode: Option<i32>,
    no_vebox: bool,
    force_nv12: bool,
    fps_override: Option<f64>,
    covered_fps: Option<f64>,
    speed: Option<f64>,
    slideshow_secs: Option<u64>,
    shuffle: Option<bool>,
    loop_mode: Option<LoopMode>,
    auto_pause: bool,
    device: String,
    verbose: bool,
    inputs: Vec<PathBuf>,
}

fn print_usage() {
    eprintln!(
        "\
va-wall - Zero-copy Intel VA-API + VeBox + DMA-BUF live wallpaper engine

USAGE:
    va-wall cli [--simple]                   Open full-screen wallpaper manager TUI
    va-wall menu                             Open fuzzel/wofi popup menu (Caelestia .va-wall)
    va-wall start | bg                       Start daemon detached in background (systemd)
    va-wall stop                             Stop background daemon
    va-wall restart                          Restart background daemon
    va-wall status                           Show background daemon & active wallpaper status
    va-wall ctl <command> [args...]          Send one-shot command (for keybinds)
    va-wall [OPTIONS] [video|directory]...   Run daemon in foreground"
    );
    eprintln!(
        "\nOPTIONS:
    -o, --output <name>         Target Wayland output (default: config / eDP-1)
    -l, --layer <bg|bottom>     Layer-shell layer (default: bottom)
    -f, --fit <cover|fit|stretch>
                                Aspect scaling on VeBox (default: cover)
    -F, --format <xrgb|nv12>    Output DMA-BUF format (default: xrgb)
    -q, --scale <default|fast|hq>
                                VPP scaling (default: default = VeBox/SFC, 0% 3D)
        --no-vebox              Bypass VPP (requires compositor DRM_FORMAT_NV12)
        --force-nv12            Override missing compositor NV12 advertisement
        --fps-cap <fps>         Initial manual FPS cap (0 = auto/native)
        --covered-fps <fps>     FPS when only translucent apps are open (default: 24)
        --speed <mult>          Playback speed multiplier (default: 1.0)
    -n, --slideshow <secs>      Auto-rotate interval (0 disables; default: 300)
        --shuffle               Start with non-repeating shuffle enabled
        --loop <all|one>        Loop whole playlist or single video
        --no-auto-pause         Disable dynamic 3-tier visibility FPS rules
    -d, --device <path>         DRI render node (default: auto-detect Intel 0x8086)
    -v, --verbose               Log pipeline & visibility transitions
    -h, --help                  Show this help"
    );
}

fn parse_daemon_args(args: &[String]) -> Result<CliOpts, String> {
    let mut opts = CliOpts {
        output: None,
        layer: 1,
        fit_mode: None,
        out_fmt: 0,
        scale_mode: None,
        no_vebox: false,
        force_nv12: false,
        fps_override: None,
        covered_fps: None,
        speed: None,
        slideshow_secs: None,
        shuffle: None,
        loop_mode: None,
        auto_pause: true,
        device: String::new(),
        verbose: false,
        inputs: Vec::new(),
    };

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let next = |idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {a}"))
        };
        match a {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "-o" | "--output" => opts.output = Some(next(&mut i)?),
            "-l" | "--layer" => {
                let v = next(&mut i)?;
                opts.layer = match v.to_ascii_lowercase().as_str() {
                    "bg" | "background" => 0,
                    "bottom" => 1,
                    _ => return Err(format!("invalid layer: {v}")),
                };
            }
            "-f" | "--fit" => {
                let v = next(&mut i)?;
                opts.fit_mode = Some(parse_fit(&v).ok_or_else(|| format!("invalid fit: {v}"))?);
            }
            "-F" | "--format" => {
                let v = next(&mut i)?;
                opts.out_fmt = match v.to_ascii_lowercase().as_str() {
                    "xrgb" | "xrgb8888" | "bgrx" | "rgb" => 0,
                    "nv12" => 1,
                    _ => return Err(format!("invalid format: {v}")),
                };
            }
            "-q" | "--scale" => {
                let v = next(&mut i)?;
                opts.scale_mode =
                    Some(parse_scale(&v).ok_or_else(|| format!("invalid scale: {v}"))?);
            }
            "--no-vebox" => {
                opts.no_vebox = true;
                opts.out_fmt = 1;
            }
            "--force-nv12" => opts.force_nv12 = true,
            "--fps-cap" => {
                let v = next(&mut i)?;
                let n = v.parse::<f64>().map_err(|_| format!("invalid fps-cap: {v}"))?;
                opts.fps_override = if n > 0.0 { Some(n) } else { None };
            }
            "--covered-fps" => {
                let v = next(&mut i)?;
                let n = v
                    .parse::<f64>()
                    .map_err(|_| format!("invalid covered-fps: {v}"))?;
                if n < 0.0 {
                    return Err("covered-fps must be >= 0".into());
                }
                opts.covered_fps = Some(n);
            }
            "--speed" => {
                let v = next(&mut i)?;
                let n = v.parse::<f64>().map_err(|_| format!("invalid speed: {v}"))?;
                if n <= 0.0 || n > 10.0 {
                    return Err("speed must be in (0, 10]".into());
                }
                opts.speed = Some(n);
            }
            "-n" | "--slideshow" => {
                let v = next(&mut i)?;
                opts.slideshow_secs = Some(
                    v.parse::<u64>()
                        .map_err(|_| format!("invalid slideshow seconds: {v}"))?,
                );
            }
            "--shuffle" => opts.shuffle = Some(true),
            "--loop" => {
                let v = next(&mut i)?;
                opts.loop_mode =
                    Some(LoopMode::parse(&v).ok_or_else(|| format!("invalid loop mode: {v}"))?);
            }
            "-p" | "--auto-pause" => opts.auto_pause = true,
            "--no-auto-pause" => opts.auto_pause = false,
            "-a" | "--auto-mode" => {
                // Kept for CLI backwards compatibility; fullscreen/opaque always pause in v0.2
                let _ = next(&mut i)?;
            }
            "-d" | "--device" => opts.device = next(&mut i)?,
            "-v" | "--verbose" => opts.verbose = true,
            "--" => {
                for rest in &args[i + 1..] {
                    opts.inputs.push(PathBuf::from(rest));
                }
                break;
            }
            _ if a.starts_with('-') => return Err(format!("unknown option: {a}")),
            _ => opts.inputs.push(PathBuf::from(a)),
        }
        i += 1;
    }
    Ok(opts)
}

fn read_self_rss_mb() -> f64 {
    let Ok(txt) = fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:")
            && let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok())
        {
            return kb / 1024.0;
        }
    }
    0.0
}

struct SelfGpuSampler {
    prev_ns: [u64; 3], // render, video, video-enhance
    prev_t: Instant,
    pcts: [f64; 3],
}

impl SelfGpuSampler {
    fn read_ns() -> [u64; 3] {
        let mut totals = [0u64; 3];
        let mut seen = Vec::new();
        let Ok(rd) = fs::read_dir("/proc/self/fdinfo") else {
            return totals;
        };
        for entry in rd.flatten() {
            let Ok(txt) = fs::read_to_string(entry.path()) else {
                continue;
            };
            if !txt.contains("drm-driver:\ti915") {
                continue;
            }
            let mut cid = None;
            let mut vals = [0u64; 3];
            for line in txt.lines() {
                if let Some(r) = line.strip_prefix("drm-client-id:") {
                    cid = r.trim().parse::<u64>().ok();
                } else if let Some(r) = line.strip_prefix("drm-engine-render:") {
                    vals[0] = r.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(r) = line.strip_prefix("drm-engine-video:") {
                    vals[1] = r.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(r) = line.strip_prefix("drm-engine-video-enhance:") {
                    vals[2] = r.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if let Some(id) = cid
                && !seen.contains(&id)
            {
                seen.push(id);
                totals[0] += vals[0];
                totals[1] += vals[1];
                totals[2] += vals[2];
            }
        }
        totals
    }

    fn new() -> Self {
        Self {
            prev_ns: Self::read_ns(),
            prev_t: Instant::now(),
            pcts: [0.0; 3],
        }
    }

    fn maybe_update(&mut self) {
        let dt = self.prev_t.elapsed().as_secs_f64();
        if dt < 1.0 {
            return;
        }
        let now_ns = Self::read_ns();
        for i in 0..3 {
            let d = now_ns[i].saturating_sub(self.prev_ns[i]) as f64;
            self.pcts[i] = (d / (dt * 1e9)) * 100.0;
        }
        self.prev_ns = now_ns;
        self.prev_t = Instant::now();
    }
}

fn open_video(video: *mut VwVideo, path: &Path) -> bool {
    let Some(s) = path.to_str() else {
        return false;
    };
    let Ok(cs) = CString::new(s) else {
        return false;
    };
    unsafe { vw_video_open_file(video, cs.as_ptr()) == 0 }
}

#[derive(Clone, Debug)]
struct VideoMeta {
    w: i32,
    h: i32,
    fps: f64,
    dur: f64,
    codec: String,
    bitrate_kbps: i64,
    bytes: i64,
}

fn probe_meta_cached(cache: &mut HashMap<PathBuf, VideoMeta>, path: &Path) -> Option<VideoMeta> {
    if let Some(m) = cache.get(path) {
        return Some(m.clone());
    }
    let cs = CString::new(path.to_str()?).ok()?;
    let mut w = 0i32;
    let mut h = 0i32;
    let mut fps = 0.0f64;
    let mut dur = 0.0f64;
    let mut codec_buf = [0u8; 32];
    let mut br = 0i64;
    let mut bytes = 0i64;
    let rc = unsafe {
        vw_probe_video_meta(
            cs.as_ptr(),
            &mut w,
            &mut h,
            &mut fps,
            &mut dur,
            codec_buf.as_mut_ptr() as *mut i8,
            codec_buf.len() as i32,
            &mut br,
            &mut bytes,
        )
    };
    if rc != 0 {
        return None;
    }
    let end = codec_buf.iter().position(|&b| b == 0).unwrap_or(codec_buf.len());
    let codec = String::from_utf8_lossy(&codec_buf[..end]).to_string();
    let m = VideoMeta {
        w,
        h,
        fps,
        dur,
        codec,
        bitrate_kbps: br,
        bytes,
    };
    cache.insert(path.to_path_buf(), m.clone());
    Some(m)
}

fn apply_caelestia_actions(enabled: bool) -> String {
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    let script = PathBuf::from(home).join(".local/share/va-wall/caelestia-actions.py");
    let action = if enabled { "enable" } else { "disable" };
    match std::process::Command::new("python3")
        .arg(&script)
        .arg(action)
        .output()
    {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if s.is_empty() {
                format!("caelestia_actions = {enabled}\n")
            } else {
                format!("{s}\n")
            }
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            format!("caelestia-actions failed: {err}\n")
        }
        Err(e) => format!("failed to run caelestia-actions.py: {e}\n"),
    }
}

fn read_caelestia_static_wall() -> String {
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    let p = PathBuf::from(home).join(".local/state/caelestia/wallpaper/path.txt");
    fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

fn pick_random_transition(prev_mode: i32) -> i32 {
    // Modes 1..=5: crossfade, fade, fade-in, wipe-left, wipe-right
    let mut choice = 1 + (playlist::rand_u64() as i32).rem_euclid(5);
    if choice == prev_mode {
        choice = 1 + (choice % 5);
    }
    choice
}

fn caelestia_theme_script() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/va-wall/caelestia-theme.py")
}

fn spawn_theme_apply(enabled: bool, path: &Path, mode: ThemeMode) {
    if !enabled {
        return;
    }
    let script = caelestia_theme_script();
    if !script.exists() {
        return;
    }
    let _ = std::process::Command::new("python3")
        .arg(&script)
        .arg("apply")
        .arg(path)
        .arg("--mode")
        .arg(mode.as_str())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn restore_static_theme(mode: ThemeMode) {
    let script = caelestia_theme_script();
    if !script.exists() {
        return;
    }
    let _ = std::process::Command::new("python3")
        .arg(&script)
        .arg("restore")
        .arg("--mode")
        .arg(mode.as_str())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

fn restore_static_theme_async(mode: ThemeMode) {
    let script = caelestia_theme_script();
    if !script.exists() {
        return;
    }
    let _ = std::process::Command::new("python3")
        .arg(&script)
        .arg("restore")
        .arg("--mode")
        .arg(mode.as_str())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn send_desktop_toast(enabled: bool, title: &str, body: &str) {
    if !enabled {
        return;
    }
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "va-wall", "-r", "98765", "-t", "1800", "-i", "va-wall", title, body])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn save_all_state(playlist: &Playlist, video_cfps: &HashMap<PathBuf, f64>) {
    let st = config::PersistState {
        current_path: playlist.current().cloned(),
        favorites: playlist.favorites.clone(),
        excluded: playlist.excluded.clone(),
        video_covered_fps: video_cfps.clone(),
    };
    save_state(&st);
}

fn format_status(
    video: *mut VwVideo,
    cfg: &AppConfig,
    playlist: &Playlist,
    vis_label: &str,
    target_fps: f64,
    manual_paused: bool,
    fps_override: Option<f64>,
    gpu_pcts: [f64; 3],
    last_switch: Instant,
) -> String {
    let mut w = 0i32;
    let mut h = 0i32;
    let mut fps = 0.0f64;
    let mut dur = 0.0f64;
    unsafe { vw_video_get_info(video, &mut w, &mut h, &mut fps, &mut dur) };

    let cur_name = playlist
        .current()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("(none)");
    let star = playlist
        .current()
        .map(|p| if playlist.is_favorite(p) { " ★" } else { "" })
        .unwrap_or("");

    let mode_tag = if manual_paused {
        "manual pause -> 0 fps".into()
    } else if let Some(ov) = fps_override {
        format!("manual override -> {ov:.0} fps")
    } else {
        format!("{vis_label} -> {target_fps:.0} fps")
    };

    let ss = if cfg.slideshow_secs == 0 {
        "off".into()
    } else if cfg.playlist_paused {
        format!("paused ({}s)", cfg.slideshow_secs)
    } else {
        let elapsed = last_switch.elapsed().as_secs();
        let rem = cfg.slideshow_secs.saturating_sub(elapsed);
        format!("{rem}s/{}s", cfg.slideshow_secs)
    };

    format!(
        "Now playing: {cur_name}{star}  [{}/{}]  ({w}x{h} @ {fps:.0}fps, {dur:.1}s)\n\
         State:       {mode_tag}\n\
         Engines:     3D={:.1}%  Decode={:.1}%  VeBox={:.1}%  RAM={:.1} MB\n\
         Playlist:    shuffle={}  loop={}  fav-only={}  slideshow={ss}\n\
         Output:      fit={}  scale={}  speed={:.2}x  cfps={:.0}  color(b={:+.2} c={:.2} s={:.2} h={:+.2})\n",
        playlist.pos_1based(),
        playlist.len(),
        gpu_pcts[0],
        gpu_pcts[1],
        gpu_pcts[2],
        read_self_rss_mb(),
        if playlist.shuffle { "on" } else { "off" },
        cfg.loop_mode.as_str(),
        if playlist.fav_only { "on" } else { "off" },
        fit_str(cfg.fit_mode),
        scale_str(cfg.scale_mode),
        cfg.speed,
        cfg.covered_fps,
        cfg.brightness,
        cfg.contrast,
        cfg.saturation,
        cfg.hue
    )
}

fn format_windows(wins: &[WindowInfo], rules: &WindowRules, covered_fps: f64) -> String {
    if wins.is_empty() {
        return "Active workspace is blank (0 visible windows -> full native FPS).\n".into();
    }
    let mut out = String::from("Active workspace windows:\n");
    for w in wins {
        let tag = if w.classification == "translucent" {
            format!("{covered_fps:.0}fps")
        } else {
            " 0fps".into()
        };
        out.push_str(&format!(
            "  [{tag}] class={:?} title={:?} fs={} ({})\n",
            w.class, w.title, w.fullscreen, w.why
        ));
    }
    let up = match rules.unknown_policy {
        config::UnknownPolicy::Opaque => "opaque (0 fps)".into(),
        config::UnknownPolicy::Translucent => format!("translucent ({covered_fps:.0} fps)"),
    };
    out.push_str(&format!("Unknown app policy: {up}\n"));
    out
}

fn run_daemon(args: &[String]) -> ExitCode {
    let opts = match parse_daemon_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("va-wall: {e}");
            return ExitCode::from(2);
        }
    };

    let mut cfg = load_config();
    let mut rules = load_rules();
    ensure_default_files(&cfg, &rules);

    if let Some(o) = opts.output {
        cfg.output = o;
    }
    if let Some(f) = opts.fit_mode {
        cfg.fit_mode = f;
    }
    if let Some(s) = opts.scale_mode {
        cfg.scale_mode = s;
    }
    if let Some(c) = opts.covered_fps {
        cfg.covered_fps = c;
    }
    if let Some(sp) = opts.speed {
        cfg.speed = sp;
    }
    if let Some(ss) = opts.slideshow_secs {
        cfg.slideshow_secs = ss;
    }
    if let Some(sh) = opts.shuffle {
        cfg.shuffle = sh;
    }
    if let Some(lm) = opts.loop_mode {
        cfg.loop_mode = lm;
    }

    let mut source_inputs = if opts.inputs.is_empty() {
        vec![cfg.wallpaper_dir.clone()]
    } else {
        opts.inputs.clone()
    };

    let pstate = load_state();
    let mut pending_resume = pstate.current_path.clone();
    let mut video_cfps = pstate.video_covered_fps;
    let mut meta_cache: HashMap<PathBuf, VideoMeta> = HashMap::new();
    let items = scan_inputs(&source_inputs);
    let mut playlist = Playlist::new(
        items,
        pstate.favorites,
        pstate.excluded,
        cfg.shuffle,
        cfg.fav_only,
        pstate.current_path.as_deref(),
    );

    let ipc_server = match IpcServer::bind() {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("va-wall: {e}");
            return ExitCode::from(1);
        }
    };

    unsafe {
        signal(SIGINT, handle_signal);
        signal(SIGTERM, handle_signal);
        signal(SIGUSR1, handle_signal);
        signal(SIGUSR2, handle_signal);
    }

    let Ok(c_output) = CString::new(cfg.output.as_str()) else {
        eprintln!("va-wall: invalid output name (contains NUL byte)");
        return ExitCode::from(2);
    };
    let Ok(c_device) = CString::new(opts.device.as_str()) else {
        eprintln!("va-wall: invalid device path (contains NUL byte)");
        return ExitCode::from(2);
    };

    let wl = unsafe { vw_wl_init(c_output.as_ptr(), opts.layer, opts.verbose as i32) };
    if wl.is_null() {
        return ExitCode::from(1);
    }

    if opts.out_fmt == 1 && !opts.force_nv12 && unsafe { vw_wl_supports_nv12(wl) } == 0 {
        eprintln!(
            "va-wall: compositor did not advertise DRM_FORMAT_NV12 in linux-dmabuf feedback; \
             refusing NV12/--no-vebox (would mis-render as solid red R8 plane). \
             Use default XRGB8888 (VeBox/SFC, 0% 3D!) or pass --force-nv12 to override."
        );
        unsafe { vw_wl_destroy(wl, std::ptr::null_mut()) };
        return ExitCode::from(1);
    }

    let video = unsafe { vw_video_init(c_device.as_ptr(), opts.out_fmt, opts.verbose as i32) };
    if video.is_null() {
        unsafe { vw_wl_destroy(wl, std::ptr::null_mut()) };
        return ExitCode::from(1);
    }

    let mut out_w = 0u32;
    let mut out_h = 0u32;
    unsafe { vw_wl_get_buffer_size(wl, &mut out_w, &mut out_h) };

    if !opts.no_vebox && unsafe { vw_video_setup_vebox_slots(video, wl, out_w, out_h) } != 0 {
        eprintln!("va-wall: failed to initialize VeBox pipeline");
        unsafe {
            vw_wl_destroy(wl, video);
            vw_video_destroy(video);
        }
        return ExitCode::from(1);
    }

    struct PlayerState {
        has_video: bool,
        last_committed_slot: i32,
        trans_start: Option<Instant>,
        trans_active_mode: i32,
        last_switch: Instant,
        next_decode_at: Instant,
        next_present_at: Instant,
    }

    let mut ps = PlayerState {
        has_video: false,
        last_committed_slot: -1,
        trans_start: None,
        trans_active_mode: 0,
        last_switch: Instant::now(),
        next_decode_at: Instant::now(),
        next_present_at: Instant::now(),
    };
    if let Some(first) = playlist.current().cloned()
        && open_video(video, &first)
    {
        ps.has_video = true;
        pending_resume = None;
        save_all_state(&playlist, &video_cfps);
        if !opts.no_vebox
            && cfg.transition != TransitionMode::None
            && cfg.transition_ms > 0
            && unsafe {
                vw_video_prepare_next(
                    video,
                    cfg.fit_mode,
                    cfg.scale_mode,
                    cfg.brightness,
                    cfg.contrast,
                    cfg.saturation,
                    cfg.hue,
                )
            } == 0
        {
            ps.trans_start = Some(Instant::now());
            ps.trans_active_mode = TransitionMode::FadeIn.as_i32();
        }
        spawn_theme_apply(cfg.dynamic_theme, &first, cfg.theme_mode);
    } else if opts.verbose || playlist.len() == 0 {
        eprintln!(
            "va-wall: waiting for wallpapers in {} (will auto-retry every 2s)",
            cfg.wallpaper_dir.display()
        );
    }

    let hypr_sock = if opts.auto_pause {
        hyprland_socket_path()
    } else {
        None
    };

    let mut manual_paused = false;
    let mut fps_override = opts.fps_override;
    let mut last_vis_check = Instant::now() - Duration::from_secs(1);
    let mut last_lock_check = Instant::now() - Duration::from_secs(2);
    let mut last_static_check = Instant::now() - Duration::from_secs(1);
    let mut last_bat_check = Instant::now() - Duration::from_secs(10);
    let mut last_mount_retry = Instant::now();
    let mut last_static_wall = read_caelestia_static_wall();
    let mut reapply_theme_at: Option<Instant> = None;
    let mut locked = false;
    let mut on_battery = false;
    let mut vis_state = VisibilityState::Full {
        fps_cap: cfg.blank_fps,
        reason: "startup".into(),
    };
    let mut last_windows: Vec<WindowInfo> = Vec::new();
    let mut was_paused = false;
    let mut gpu_sampler = SelfGpuSampler::new();
    let mut last_vis_label = String::from("blank");

    let switch_to = |video: *mut VwVideo,
                     wl: *mut VwWl,
                     cfg: &AppConfig,
                     playlist: &Playlist,
                     video_cfps: &HashMap<PathBuf, f64>,
                     ps: &mut PlayerState,
                     allow_transition: bool|
     -> String {
        if let Some(p) = playlist.current().cloned() {
            if allow_transition
                && ps.has_video
                && ps.last_committed_slot >= 0
                && cfg.transition != TransitionMode::None
                && cfg.transition_ms > 0
            {
                unsafe { vw_video_snapshot_prev(video, wl, ps.last_committed_slot) };
            }
            if open_video(video, &p) {
                ps.has_video = true;
                let now = Instant::now();
                ps.last_switch = now;
                ps.next_decode_at = now;
                ps.next_present_at = now;
                if allow_transition
                    && !opts.no_vebox
                    && cfg.transition != TransitionMode::None
                    && cfg.transition_ms > 0
                    && unsafe {
                        vw_video_prepare_next(
                            video,
                            cfg.fit_mode,
                            cfg.scale_mode,
                            cfg.brightness,
                            cfg.contrast,
                            cfg.saturation,
                            cfg.hue,
                        )
                    } == 0
                {
                    // Start clock AFTER frame 1 is decoded & ready in next_surf (zero lag!)
                    ps.trans_start = Some(Instant::now());
                    ps.trans_active_mode = if cfg.transition == TransitionMode::Random {
                        pick_random_transition(ps.trans_active_mode)
                    } else {
                        cfg.transition.as_i32()
                    };
                } else {
                    ps.trans_start = None;
                }
                spawn_theme_apply(cfg.dynamic_theme, &p, cfg.theme_mode);
                save_all_state(playlist, video_cfps);
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                return format!("[{}/{}] {name}\n", playlist.pos_1based(), playlist.len());
            }
            ps.has_video = false;
            ps.trans_start = None;
            return format!("failed to open {}\n", p.display());
        }
        ps.has_video = false;
        ps.trans_start = None;
        "playlist is empty\n".into()
    };

    while !SHOULD_QUIT.load(Ordering::Relaxed) {
        if unsafe { vw_wl_is_closed(wl) } != 0 {
            break;
        }

        if SIG_TOGGLE_PAUSE.swap(false, Ordering::Relaxed) {
            manual_paused = !manual_paused;
            send_desktop_toast(
                cfg.notifications,
                "va-wall",
                if manual_paused { "Paused" } else { "Resumed" },
            );
        }
        if SIG_NEXT.swap(false, Ordering::Relaxed) {
            playlist.next();
            let msg = switch_to(
                video,
                wl,
                &cfg,
                &playlist,
                &video_cfps,
                &mut ps,
                !was_paused && !manual_paused,
            );
            send_desktop_toast(cfg.notifications, "va-wall — Next", msg.trim());
        }

        if !ps.has_video && last_mount_retry.elapsed() >= Duration::from_secs(2) {
            last_mount_retry = Instant::now();
            let found = scan_inputs(&source_inputs);
            if !found.is_empty() {
                playlist.reload_keep(found, pending_resume.as_deref());
                let _ = switch_to(video, wl, &cfg, &playlist, &video_cfps, &mut ps, !was_paused);
                if ps.has_video {
                    pending_resume = None;
                }
            }
        }

        let cur_video_cfps_opt = playlist.current().and_then(|p| video_cfps.get(p).copied());
        let eff_covered_fps = cur_video_cfps_opt.unwrap_or(cfg.covered_fps);

        // Refresh GPU engine stats once/sec
        gpu_sampler.maybe_update();

        // Check lock screen once every 1s
        if last_lock_check.elapsed() >= Duration::from_secs(1) {
            last_lock_check = Instant::now();
            locked = cfg.lock_pause && is_hyprlock_running();
        }

        // Check static wallpaper changes every 200ms for near-instant theme re-sync
        if cfg.dynamic_theme
            && ps.has_video
            && last_static_check.elapsed() >= Duration::from_millis(200)
        {
            last_static_check = Instant::now();
            let cur_static = read_caelestia_static_wall();
            if !cur_static.is_empty() && cur_static != last_static_wall {
                last_static_wall = cur_static;
                reapply_theme_at = Some(Instant::now() + Duration::from_millis(150));
            }
        }
        if let Some(when) = reapply_theme_at
            && Instant::now() >= when
        {
            reapply_theme_at = None;
            if cfg.dynamic_theme
                && ps.has_video
                && let Some(cur) = playlist.current()
            {
                spawn_theme_apply(true, cur, cfg.theme_mode);
            }
        }
        if cfg.battery_mode != BatteryMode::Rules
            && last_bat_check.elapsed() >= Duration::from_secs(5)
        {
            last_bat_check = Instant::now();
            on_battery = is_on_battery();
        }

        // Refresh Hyprland 3-tier visibility state every 250ms
        if let Some(ref sock) = hypr_sock
            && last_vis_check.elapsed() >= Duration::from_millis(250)
        {
            last_vis_check = Instant::now();
            let (st, wins) = if locked {
                (
                    VisibilityState::Paused {
                        reason: "screen locked (hyprlock)".into(),
                    },
                    last_windows.clone(),
                )
            } else {
                evaluate_workspace(sock, &rules, &cfg, cur_video_cfps_opt)
            };
            if opts.verbose {
                let new_label = match &st {
                    VisibilityState::Full { reason, .. } => format!("full ({reason})"),
                    VisibilityState::Translucent { fps, reason } => {
                        format!("translucent {fps:.0}fps ({reason})")
                    }
                    VisibilityState::Opaque { fps, reason } => {
                        format!("opaque {fps:.0}fps ({reason})")
                    }
                    VisibilityState::Paused { reason } => format!("paused ({reason})"),
                };
                if new_label != last_vis_label {
                    eprintln!("va-wall: tier -> {new_label}");
                    last_vis_label = new_label;
                }
            }
            vis_state = st;
            last_windows = wins;
        }

        let base_fps = (unsafe { vw_video_get_fps(video) } * cfg.speed).max(1.0);
        let (mut target_fps, mut vis_reason): (f64, String) = if !ps.has_video {
            (0.0, format!("waiting for {}", cfg.wallpaper_dir.display()))
        } else if manual_paused {
            (0.0, "manual pause".into())
        } else if let Some(ov) = fps_override {
            (ov.min(base_fps), "manual override".into())
        } else {
            match &vis_state {
                VisibilityState::Full { fps_cap, reason } => {
                    let eff = if *fps_cap > 0.0 { (*fps_cap).min(base_fps) } else { base_fps };
                    (eff, reason.clone())
                }
                VisibilityState::Translucent { fps, reason } => ((*fps).min(base_fps), reason.clone()),
                VisibilityState::Opaque { fps, reason } => ((*fps).min(base_fps), reason.clone()),
                VisibilityState::Paused { reason } => (0.0, reason.clone()),
            }
        };

        if !manual_paused && fps_override.is_none() && target_fps > 0.0 {
            match cfg.battery_mode {
                BatteryMode::Rules => {}
                BatteryMode::Cap24 if on_battery => {
                    if target_fps > 24.0 {
                        target_fps = 24.0;
                        vis_reason.push_str(" [bat]");
                    }
                }
                BatteryMode::Pause if on_battery => {
                    target_fps = 0.0;
                    vis_reason = "on battery (paused)".into();
                }
                _ => {}
            }
        }

        // Handle IPC commands (non-blocking)
        if let Some(ref srv) = ipc_server {
            let mut need_quit = false;
            srv.poll_commands(|raw| {
                let mut parts = raw.splitn(2, char::is_whitespace);
                let verb = parts.next().unwrap_or("").trim();
                let arg = parts.next().unwrap_or("").trim();
                let can_trans = target_fps > 0.0;

                match verb {
                    "n" | "next" => {
                        playlist.next();
                        let msg = switch_to(
                            video,
                            wl,
                            &cfg,
                            &playlist,
                            &video_cfps,
                            &mut ps,
                            can_trans,
                        );
                        send_desktop_toast(cfg.notifications, "va-wall — Next", msg.trim());
                        msg
                    }
                    "p" | "prev" => {
                        playlist.prev();
                        let msg = switch_to(
                            video,
                            wl,
                            &cfg,
                            &playlist,
                            &video_cfps,
                            &mut ps,
                            can_trans,
                        );
                        send_desktop_toast(cfg.notifications, "va-wall — Previous", msg.trim());
                        msg
                    }
                    "info" => {
                        let target_path = if let Some(rest) = arg.strip_prefix("excl:") {
                            rest.trim().parse::<usize>().ok().and_then(|n| playlist.excluded_path_at_1based(n))
                        } else if arg.is_empty() || arg == "cur" || arg == "current" {
                            playlist.current().cloned()
                        } else if let Ok(n) = arg.parse::<usize>() {
                            playlist.path_at_1based(n).cloned()
                        } else {
                            None
                        };
                        match target_path {
                            None => "error=not found\n".into(),
                            Some(p) => {
                                let cfps = video_cfps
                                    .get(&p)
                                    .map(|v| format!("{v:.0}"))
                                    .unwrap_or_else(|| "default".into());
                                let is_excl = playlist.excluded.contains(&p);
                                let is_fav = playlist.is_favorite(&p);
                                match probe_meta_cached(&mut meta_cache, &p) {
                                    Some(m) => format!(
                                        "w={}\nh={}\nfps={:.2}\ndur={:.1}\ncodec={}\nbitrate_kbps={}\nbytes={}\ncfps={cfps}\nfav={is_fav}\nexcluded={is_excl}\n",
                                        m.w, m.h, m.fps, m.dur, m.codec, m.bitrate_kbps, m.bytes
                                    ),
                                    None => format!("error=probe failed\ncfps={cfps}\n"),
                                }
                            }
                        }
                    }
                    "exclude" => {
                        let target_path = if arg.is_empty() || arg == "cur" || arg == "current" {
                            playlist.current().cloned()
                        } else if let Ok(n) = arg.parse::<usize>() {
                            playlist.path_at_1based(n).cloned()
                        } else {
                            None
                        };
                        match target_path {
                            None => "invalid video index\n".into(),
                            Some(p) => {
                                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?").to_string();
                                let was_cur = playlist.exclude_path(&p);
                                save_all_state(&playlist, &video_cfps);
                                if was_cur {
                                    let _ = switch_to(
                                        video,
                                        wl,
                                        &cfg,
                                        &playlist,
                                        &video_cfps,
                                        &mut ps,
                                        can_trans,
                                    );
                                }
                                format!("excluded: {name} (press X to view/restore)\n")
                            }
                        }
                    }
                    "include" | "restore" => {
                        match playlist.include_match(arg) {
                            Some(p) => {
                                save_all_state(&playlist, &video_cfps);
                                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                                if !ps.has_video {
                                    let _ = switch_to(
                                        video,
                                        wl,
                                        &cfg,
                                        &playlist,
                                        &video_cfps,
                                        &mut ps,
                                        can_trans,
                                    );
                                }
                                format!("restored: {name}\n")
                            }
                            None => format!("no excluded match for '{arg}'\n"),
                        }
                    }
                    "excluded" => playlist.list_excluded_lines(),
                    "g" | "jump" => {
                        if playlist.jump(arg).is_some() {
                            switch_to(
                                video,
                                wl,
                                &cfg,
                                &playlist,
                                &video_cfps,
                                &mut ps,
                                can_trans,
                            )
                        } else {
                            format!("no match for '{arg}'\n")
                        }
                    }
                    "dir" => {
                        if arg.is_empty() {
                            format!("{}\n", cfg.wallpaper_dir.display())
                        } else {
                            let target = expand_tilde(arg);
                            if !target.is_dir() {
                                format!("directory not found: {}\n", target.display())
                            } else {
                                let found = scan_inputs(std::slice::from_ref(&target));
                                if found.is_empty() {
                                    format!("no video files in {}\n", target.display())
                                } else {
                                    cfg.wallpaper_dir = target.clone();
                                    source_inputs = vec![target.clone()];
                                    save_config(&cfg);
                                    playlist.reload(found);
                                    let switched = switch_to(
                                        video,
                                        wl,
                                        &cfg,
                                        &playlist,
                                        &video_cfps,
                                        &mut ps,
                                        can_trans,
                                    );
                                    format!("folder -> {} ({} videos) {switched}", target.display(), playlist.len())
                                }
                            }
                        }
                    }
                    "video-cfps" => {
                        let mut sp = arg.split_whitespace();
                        let who = sp.next().unwrap_or("cur");
                        let val = sp.next().unwrap_or("default");
                        let target_path = if who == "cur" || who == "current" {
                            playlist.current().cloned()
                        } else if let Ok(n) = who.parse::<usize>() {
                            playlist.path_at_1based(n).cloned()
                        } else {
                            None
                        };
                        match target_path {
                            None => "invalid video index\n".into(),
                            Some(p) => {
                                let name = p
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("?")
                                    .to_string();
                                if val.eq_ignore_ascii_case("default") || val.is_empty() {
                                    video_cfps.remove(&p);
                                    save_all_state(&playlist, &video_cfps);
                                    last_vis_check = Instant::now() - Duration::from_secs(1);
                                    format!("{name}: translucent FPS reset to global ({:.0})\n", cfg.covered_fps)
                                } else if let Ok(f) = val.parse::<f64>() && (0.0..=120.0).contains(&f) {
                                    video_cfps.insert(p, f);
                                    save_all_state(&playlist, &video_cfps);
                                    last_vis_check = Instant::now() - Duration::from_secs(1);
                                    format!("{name}: translucent FPS = {f:.0}\n")
                                } else {
                                    video_cfps.remove(&p);
                                    save_all_state(&playlist, &video_cfps);
                                    last_vis_check = Instant::now() - Duration::from_secs(1);
                                    format!("Invalid FPS — {name} reset to global ({:.0})\n", cfg.covered_fps)
                                }
                            }
                        }
                    }
                    "ls" | "list" => playlist.list_lines(),
                    "find" | "search" => playlist.search_lines(arg),
                    "t" | "toggle" => {
                        manual_paused = !manual_paused;
                        if manual_paused {
                            send_desktop_toast(cfg.notifications, "va-wall", "Paused");
                            "paused\n".into()
                        } else {
                            let now = Instant::now();
                            ps.next_decode_at = now;
                            ps.next_present_at = now;
                            send_desktop_toast(cfg.notifications, "va-wall", "Resumed");
                            "resumed\n".into()
                        }
                    }
                    "pause" => {
                        manual_paused = true;
                        "paused\n".into()
                    }
                    "resume" => {
                        manual_paused = false;
                        let now = Instant::now();
                        ps.next_decode_at = now;
                        ps.next_present_at = now;
                        "resumed\n".into()
                    }
                    "playlist-pause" => {
                        cfg.playlist_paused = true;
                        save_config(&cfg);
                        send_desktop_toast(cfg.notifications, "va-wall", "Playlist paused");
                        "playlist_paused = true\n".into()
                    }
                    "playlist-resume" => {
                        cfg.playlist_paused = false;
                        ps.last_switch = Instant::now();
                        save_config(&cfg);
                        send_desktop_toast(cfg.notifications, "va-wall", "Playlist resumed");
                        "playlist_paused = false\n".into()
                    }
                    "playlist-toggle" => {
                        cfg.playlist_paused = !cfg.playlist_paused;
                        if !cfg.playlist_paused {
                            ps.last_switch = Instant::now();
                        }
                        save_config(&cfg);
                        let msg = if cfg.playlist_paused {
                            "Playlist paused"
                        } else {
                            "Playlist resumed"
                        };
                        send_desktop_toast(cfg.notifications, "va-wall", msg);
                        format!("playlist_paused = {}\n", cfg.playlist_paused)
                    }
                    "s" | "shuffle" => {
                        let on = match arg.to_ascii_lowercase().as_str() {
                            "on" | "1" | "true" => true,
                            "off" | "0" | "false" => false,
                            _ => !playlist.shuffle,
                        };
                        playlist.set_shuffle(on);
                        cfg.shuffle = on;
                        save_config(&cfg);
                        format!("shuffle = {}\n", if on { "on" } else { "off" })
                    }
                    "l" | "loop" => {
                        cfg.loop_mode = match arg.to_ascii_lowercase().as_str() {
                            "one" | "single" => LoopMode::One,
                            "all" | "playlist" => LoopMode::All,
                            _ => {
                                if cfg.loop_mode == LoopMode::All {
                                    LoopMode::One
                                } else {
                                    LoopMode::All
                                }
                            }
                        };
                        save_config(&cfg);
                        format!("loop = {}\n", cfg.loop_mode.as_str())
                    }
                    "*" | "fav" => match playlist.toggle_current_favorite() {
                        Some((p, added)) => {
                            save_all_state(&playlist, &video_cfps);
                            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                            if added {
                                format!("★ added to favorites: {name}\n")
                            } else {
                                format!("removed from favorites: {name}\n")
                            }
                        }
                        None => "no active wallpaper\n".into(),
                    },
                    "fo" | "fav-only" => {
                        let want = match arg.to_ascii_lowercase().as_str() {
                            "on" | "1" | "true" => true,
                            "off" | "0" | "false" => false,
                            _ => !playlist.fav_only,
                        };
                        if playlist.set_fav_only(want) {
                            cfg.fav_only = want;
                            save_config(&cfg);
                            format!("fav-only = {}\n", if want { "on" } else { "off" })
                        } else {
                            "no favorites saved yet (use 'fav' or '*' first)\n".into()
                        }
                    }
                    "ss" | "slideshow" => {
                        let secs = if arg.eq_ignore_ascii_case("off") {
                            Some(0)
                        } else {
                            arg.parse::<u64>().ok()
                        };
                        if let Some(s) = secs {
                            cfg.slideshow_secs = s;
                            ps.last_switch = Instant::now();
                            save_config(&cfg);
                            if s == 0 {
                                "slideshow = off\n".into()
                            } else {
                                format!("slideshow = {s}s\n")
                            }
                        } else {
                            "usage: slideshow <secs|off>\n".into()
                        }
                    }
                    "fit" => {
                        if let Some(m) = parse_fit(arg) {
                            cfg.fit_mode = m;
                            save_config(&cfg);
                            format!("fit = {}\n", fit_str(m))
                        } else {
                            "usage: fit <cover|fit|stretch>\n".into()
                        }
                    }
                    "scale" => {
                        if let Some(m) = parse_scale(arg) {
                            cfg.scale_mode = m;
                            save_config(&cfg);
                            format!("scale = {}\n", scale_str(m))
                        } else {
                            "usage: scale <default|hq|fast> (default = VeBox/SFC, 0% 3D)\n".into()
                        }
                    }
                    "speed" => {
                        if let Ok(sp) = arg.parse::<f64>()
                            && (0.25..=4.0).contains(&sp)
                        {
                            cfg.speed = sp;
                            save_config(&cfg);
                            format!("speed = {sp:.2}x\n")
                        } else {
                            "usage: speed <0.25..4.0>\n".into()
                        }
                    }
                    "fps" => {
                        if arg.eq_ignore_ascii_case("auto") {
                            fps_override = None;
                            "fps = auto (3-tier dynamic)\n".into()
                        } else if let Ok(v) = arg.parse::<f64>()
                            && v >= 0.0
                        {
                            fps_override = Some(v);
                            format!("fps override = {v:.0}\n")
                        } else {
                            "usage: fps <auto|0|24|30|60>\n".into()
                        }
                    }
                    "cfps" => {
                        if let Ok(v) = arg.parse::<f64>()
                            && v >= 0.0
                        {
                            cfg.covered_fps = v;
                            save_config(&cfg);
                            format!("covered_fps = {v:.0}\n")
                        } else {
                            "usage: cfps <0..60>\n".into()
                        }
                    }
                    "color" => {
                        if arg.eq_ignore_ascii_case("reset") {
                            cfg.brightness = 0.0;
                            cfg.contrast = 1.0;
                            cfg.saturation = 1.0;
                            cfg.hue = 0.0;
                            save_config(&cfg);
                            "color balance reset\n".into()
                        } else {
                            let mut cp = arg.split_whitespace();
                            let ch = cp.next().unwrap_or("");
                            let val = cp.next().and_then(|s| s.parse::<f32>().ok());
                            match (ch, val) {
                                ("b" | "brightness", Some(v)) => {
                                    cfg.brightness = v.clamp(-1.0, 1.0);
                                    save_config(&cfg);
                                    format!("brightness = {:+.2}\n", cfg.brightness)
                                }
                                ("c" | "contrast", Some(v)) => {
                                    cfg.contrast = v.clamp(0.0, 2.0);
                                    save_config(&cfg);
                                    format!("contrast = {:.2}\n", cfg.contrast)
                                }
                                ("s" | "saturation", Some(v)) => {
                                    cfg.saturation = v.clamp(0.0, 2.0);
                                    save_config(&cfg);
                                    format!("saturation = {:.2}\n", cfg.saturation)
                                }
                                ("h" | "hue", Some(v)) => {
                                    cfg.hue = v.clamp(-1.0, 1.0);
                                    save_config(&cfg);
                                    format!("hue = {:+.2}\n", cfg.hue)
                                }
                                _ => "usage: color <b|c|s|h> <val> | color reset\n".into(),
                            }
                        }
                    }
                    "w" | "windows" => format_windows(&last_windows, &rules, eff_covered_fps),
                    "allow" => {
                        let c = arg.to_ascii_lowercase();
                        if c.is_empty() {
                            "usage: allow <window-class>\n".into()
                        } else {
                            rules.opaque_classes.retain(|x| x != &c);
                            if !rules.translucent_classes.contains(&c) {
                                rules.translucent_classes.push(c.clone());
                            }
                            save_rules(&rules);
                            last_vis_check = Instant::now() - Duration::from_secs(1);
                            format!("allowed '{c}' as translucent ({:.0} fps) & saved\n", cfg.covered_fps)
                        }
                    }
                    "block" => {
                        let c = arg.to_ascii_lowercase();
                        if c.is_empty() {
                            "usage: block <window-class>\n".into()
                        } else {
                            rules.translucent_classes.retain(|x| x != &c);
                            if !rules.opaque_classes.contains(&c) {
                                rules.opaque_classes.push(c.clone());
                            }
                            save_rules(&rules);
                            last_vis_check = Instant::now() - Duration::from_secs(1);
                            format!("blocked '{c}' as opaque (0 fps) & saved\n")
                        }
                    }
                    "block-title" => {
                        let t = arg.to_ascii_lowercase();
                        if t.is_empty() {
                            "usage: block-title <substring>\n".into()
                        } else {
                            rules.translucent_titles.retain(|x| x != &t);
                            if !rules.opaque_titles.contains(&t) {
                                rules.opaque_titles.push(t.clone());
                            }
                            save_rules(&rules);
                            last_vis_check = Instant::now() - Duration::from_secs(1);
                            format!("blocked title containing '{t}' (0 fps) & saved\n")
                        }
                    }
                    "rm-rule" => {
                        let n = arg.to_ascii_lowercase();
                        let before = rules.translucent_classes.len()
                            + rules.opaque_classes.len()
                            + rules.opaque_titles.len()
                            + rules.translucent_titles.len();
                        rules.translucent_classes.retain(|x| x != &n);
                        rules.opaque_classes.retain(|x| x != &n);
                        rules.opaque_titles.retain(|x| x != &n);
                        rules.translucent_titles.retain(|x| x != &n);
                        let after = rules.translucent_classes.len()
                            + rules.opaque_classes.len()
                            + rules.opaque_titles.len()
                            + rules.translucent_titles.len();
                        if after < before {
                            save_rules(&rules);
                            last_vis_check = Instant::now() - Duration::from_secs(1);
                            format!("removed '{n}' from rules\n")
                        } else {
                            format!("'{n}' not found in rules\n")
                        }
                    }
                    "r" | "reload" => {
                        rules = load_rules();
                        meta_cache.clear();
                        let old_dir = cfg.wallpaper_dir.clone();
                        let reloaded_cfg = load_config();
                        let out_keep = cfg.output.clone();
                        cfg = reloaded_cfg;
                        cfg.output = out_keep;
                        if cfg.wallpaper_dir != old_dir {
                            source_inputs = vec![cfg.wallpaper_dir.clone()];
                        }
                        playlist.set_shuffle(cfg.shuffle);
                        let _ = playlist.set_fav_only(cfg.fav_only);
                        let new_items = scan_inputs(&source_inputs);
                        if !new_items.is_empty() {
                            playlist.reload_keep(new_items, pending_resume.as_deref());
                            if !ps.has_video {
                                let _ = switch_to(video, wl, &cfg, &playlist, &video_cfps, &mut ps, can_trans);
                                if ps.has_video {
                                    pending_resume = None;
                                }
                            }
                        }
                        last_vis_check = Instant::now() - Duration::from_secs(1);
                        last_bat_check = Instant::now() - Duration::from_secs(10);
                        format!("reloaded config, rules & playlist ({} videos)\n", playlist.len())
                    }
                    "state-kv" => {
                        let mut w = 0i32;
                        let mut h = 0i32;
                        let mut vfps = 0.0f64;
                        let mut dur = 0.0f64;
                        unsafe { vw_video_get_info(video, &mut w, &mut h, &mut vfps, &mut dur) };
                        let cur_name = playlist
                            .current()
                            .and_then(|p| p.file_name())
                            .and_then(|s| s.to_str())
                            .unwrap_or("(none)");
                        let is_fav = playlist
                            .current()
                            .map(|p| playlist.is_favorite(p))
                            .unwrap_or(false);
                        let ss = if cfg.slideshow_secs == 0 {
                            "off".into()
                        } else if cfg.playlist_paused {
                            "paused".into()
                        } else {
                            let rem = cfg.slideshow_secs.saturating_sub(ps.last_switch.elapsed().as_secs());
                            format!("{rem}s/{}s", cfg.slideshow_secs)
                        };
                        let ov = match fps_override {
                            Some(v) => format!("{v:.0}"),
                            None => "auto".into(),
                        };
                        let vcfps = match cur_video_cfps_opt {
                            Some(v) => format!("{v:.0}"),
                            None => "default".into(),
                        };
                        let vcfps_map = playlist.cfps_map_string(&video_cfps);
                        format!(
                            "name={cur_name}\n\
                             pos={}\n\
                             total={}\n\
                             is_fav={is_fav}\n\
                             res={w}x{h}\n\
                             vid_fps={vfps:.0}\n\
                             target_fps={target_fps:.0}\n\
                             reason={vis_reason}\n\
                             gpu_3d={:.1}\n\
                             gpu_dec={:.1}\n\
                             gpu_vecs={:.1}\n\
                             rss_mb={:.1}\n\
                             shuffle={}\n\
                             loop={}\n\
                             fav_only={}\n\
                             ss_status={ss}\n\
                             wallpaper_dir={}\n\
                             blank_fps={:.0}\n\
                             covered_fps={:.0}\n\
                             video_covered_fps={vcfps}\n\
                             video_cfps_map={vcfps_map}\n\
                             opaque_fps={:.0}\n\
                             mixed_policy={}\n\
                             unknown_policy={}\n\
                             pace_mode={}\n\
                             battery_mode={}\n\
                             lock_pause={}\n\
                             notifications={}\n\
                             caelestia_actions={}\n\
                             transition={}\n\
                             transition_ms={}\n\
                             dynamic_theme={}\n\
                             theme_mode={}\n\
                             playlist_paused={}\n\
                             excluded_count={}\n\
                             fps_override={ov}\n\
                             fit={}\n\
                             scale={}\n\
                             speed={:.2}\n\
                             slideshow={}\n\
                             brightness={:.2}\n\
                             contrast={:.2}\n\
                             saturation={:.2}\n\
                             hue={:.2}\n\
                             rules_trans={}\n\
                             rules_opaque={}\n\
                             rules_otitle={}\n",
                            playlist.pos_1based(),
                            playlist.len(),
                            gpu_sampler.pcts[0],
                            gpu_sampler.pcts[1],
                            gpu_sampler.pcts[2],
                            read_self_rss_mb(),
                            playlist.shuffle,
                            cfg.loop_mode.as_str(),
                            playlist.fav_only,
                            cfg.wallpaper_dir.display(),
                            cfg.blank_fps,
                            cfg.covered_fps,
                            cfg.opaque_fps,
                            cfg.mixed_policy.as_str(),
                            rules.unknown_policy.as_str(),
                            cfg.pace_mode.as_str(),
                            cfg.battery_mode.as_str(),
                            cfg.lock_pause,
                            cfg.notifications,
                            cfg.caelestia_actions,
                            cfg.transition.as_str(),
                            cfg.transition_ms,
                            cfg.dynamic_theme,
                            cfg.theme_mode.as_str(),
                            cfg.playlist_paused,
                            playlist.excluded.len(),
                            fit_str(cfg.fit_mode),
                            scale_str(cfg.scale_mode),
                            cfg.speed,
                            cfg.slideshow_secs,
                            cfg.brightness,
                            cfg.contrast,
                            cfg.saturation,
                            cfg.hue,
                            rules.translucent_classes.join(", "),
                            rules.opaque_classes.join(", "),
                            rules.opaque_titles.join(", "),
                        )
                    }
                    "set" => {
                        let mut sp = arg.splitn(2, char::is_whitespace);
                        let key = sp.next().unwrap_or("").trim();
                        let val = sp.next().unwrap_or("").trim();
                        let mut msg = format!("unknown setting '{key}'\n");
                        match key {
                            "blank_fps" => if let Ok(v) = val.parse::<f64>() && v >= 0.0 {
                                cfg.blank_fps = v;
                                save_config(&cfg);
                                last_vis_check = Instant::now() - Duration::from_secs(1);
                                msg = if v == 0.0 { "blank_fps = native (0)\n".into() } else { format!("blank_fps = {v:.0}\n") };
                            },
                            "covered_fps" => if let Ok(v) = val.parse::<f64>() && v >= 0.0 {
                                cfg.covered_fps = v;
                                save_config(&cfg);
                                last_vis_check = Instant::now() - Duration::from_secs(1);
                                msg = format!("covered_fps = {v:.0}\n");
                            },
                            "video_covered_fps" => {
                                if let Some(cur) = playlist.current().cloned() {
                                    if val.eq_ignore_ascii_case("default") || val.is_empty() {
                                        video_cfps.remove(&cur);
                                        save_all_state(&playlist, &video_cfps);
                                        last_vis_check = Instant::now() - Duration::from_secs(1);
                                        msg = format!("video_covered_fps = default ({:.0})\n", cfg.covered_fps);
                                    } else if let Ok(v) = val.parse::<f64>() && (0.0..=120.0).contains(&v) {
                                        video_cfps.insert(cur, v);
                                        save_all_state(&playlist, &video_cfps);
                                        last_vis_check = Instant::now() - Duration::from_secs(1);
                                        msg = format!("video_covered_fps = {v:.0}\n");
                                    }
                                } else {
                                    msg = "no active video\n".into();
                                }
                            },
                            "wallpaper_dir" => {
                                let target = expand_tilde(val);
                                if !target.is_dir() {
                                    msg = format!("directory not found: {}\n", target.display());
                                } else {
                                    let found = scan_inputs(std::slice::from_ref(&target));
                                    if found.is_empty() {
                                        msg = format!("no video files in {}\n", target.display());
                                    } else {
                                        cfg.wallpaper_dir = target.clone();
                                        source_inputs = vec![target.clone()];
                                        save_config(&cfg);
                                        playlist.reload(found);
                                        let _ = switch_to(video, wl, &cfg, &playlist, &video_cfps, &mut ps, can_trans);
                                        msg = format!("wallpaper_dir = {} ({} videos)\n", target.display(), playlist.len());
                                    }
                                }
                            },
                            "transition" => if let Some(m) = TransitionMode::parse(val) {
                                cfg.transition = m;
                                save_config(&cfg);
                                msg = format!("transition = {}\n", m.as_str());
                            },
                            "transition_ms" => if let Ok(v) = val.parse::<u32>() && v <= 3000 {
                                cfg.transition_ms = v;
                                save_config(&cfg);
                                msg = format!("transition_ms = {v}\n");
                            },
                            "dynamic_theme" => if let Some(b) = parse_bool(val) {
                                cfg.dynamic_theme = b;
                                save_config(&cfg);
                                if b {
                                    if let Some(cur) = playlist.current() {
                                        spawn_theme_apply(true, cur, cfg.theme_mode);
                                    }
                                    msg = "dynamic_theme = on (syncing Caelestia)\n".into();
                                } else {
                                    restore_static_theme_async(cfg.theme_mode);
                                    msg = "dynamic_theme = off (restoring static theme)\n".into();
                                }
                            },
                            "theme_mode" => if let Some(m) = ThemeMode::parse(val) {
                                cfg.theme_mode = m;
                                save_config(&cfg);
                                if cfg.dynamic_theme && let Some(cur) = playlist.current() {
                                    spawn_theme_apply(true, cur, cfg.theme_mode);
                                }
                                msg = format!("theme_mode = {}\n", m.as_str());
                            },
                            "playlist_paused" => if let Some(b) = parse_bool(val) {
                                cfg.playlist_paused = b;
                                if !b {
                                    ps.last_switch = Instant::now();
                                }
                                save_config(&cfg);
                                msg = format!("playlist_paused = {b}\n");
                            },
                            "opaque_fps" => if let Ok(v) = val.parse::<f64>() && v >= 0.0 {
                                cfg.opaque_fps = v;
                                save_config(&cfg);
                                last_vis_check = Instant::now() - Duration::from_secs(1);
                                msg = if v == 0.0 { "opaque_fps = paused (0)\n".into() } else { format!("opaque_fps = {v:.0}\n") };
                            },
                            "mixed_policy" => if let Some(m) = MixedPolicy::parse(val) {
                                cfg.mixed_policy = m;
                                save_config(&cfg);
                                last_vis_check = Instant::now() - Duration::from_secs(1);
                                msg = format!("mixed_policy = {}\n", m.as_str());
                            },
                            "unknown_policy" => {
                                rules.unknown_policy = if val.eq_ignore_ascii_case("translucent") {
                                    UnknownPolicy::Translucent
                                } else {
                                    UnknownPolicy::Opaque
                                };
                                save_rules(&rules);
                                last_vis_check = Instant::now() - Duration::from_secs(1);
                                msg = format!("unknown_policy = {}\n", rules.unknown_policy.as_str());
                            },
                            "pace_mode" => if let Some(m) = PaceMode::parse(val) {
                                cfg.pace_mode = m;
                                save_config(&cfg);
                                msg = format!("pace_mode = {}\n", m.as_str());
                            },
                            "battery_mode" => if let Some(m) = BatteryMode::parse(val) {
                                cfg.battery_mode = m;
                                save_config(&cfg);
                                last_bat_check = Instant::now() - Duration::from_secs(10);
                                msg = format!("battery_mode = {}\n", m.as_str());
                            },
                            "lock_pause" => if let Some(b) = parse_bool(val) {
                                cfg.lock_pause = b;
                                save_config(&cfg);
                                msg = format!("lock_pause = {b}\n");
                            },
                            "notifications" => if let Some(b) = parse_bool(val) {
                                cfg.notifications = b;
                                save_config(&cfg);
                                msg = format!("notifications = {b}\n");
                            },
                            "caelestia_actions" => if let Some(b) = parse_bool(val) {
                                cfg.caelestia_actions = b;
                                save_config(&cfg);
                                msg = apply_caelestia_actions(b);
                            },
                            "fps_override" => {
                                if val.eq_ignore_ascii_case("auto") {
                                    fps_override = None;
                                    msg = "fps_override = auto\n".into();
                                } else if let Ok(v) = val.parse::<f64>() && v >= 0.0 {
                                    fps_override = Some(v);
                                    msg = format!("fps_override = {v:.0}\n");
                                }
                            },
                            "fit" => if let Some(m) = parse_fit(val) {
                                cfg.fit_mode = m;
                                save_config(&cfg);
                                msg = format!("fit = {}\n", fit_str(m));
                            },
                            "scale" => if let Some(m) = parse_scale(val) {
                                cfg.scale_mode = m;
                                save_config(&cfg);
                                msg = format!("scale = {}\n", scale_str(m));
                            },
                            "speed" => if let Ok(v) = val.parse::<f64>() && (0.25..=4.0).contains(&v) {
                                cfg.speed = v;
                                save_config(&cfg);
                                msg = format!("speed = {v:.2}x\n");
                            },
                            "slideshow" => if let Ok(v) = val.parse::<u64>() {
                                cfg.slideshow_secs = v;
                                ps.last_switch = Instant::now();
                                save_config(&cfg);
                                msg = if v == 0 { "slideshow = off\n".into() } else { format!("slideshow = {v}s\n") };
                            },
                            "shuffle" => if let Some(b) = parse_bool(val) {
                                playlist.set_shuffle(b);
                                cfg.shuffle = b;
                                save_config(&cfg);
                                msg = format!("shuffle = {b}\n");
                            },
                            "loop" => if let Some(m) = LoopMode::parse(val) {
                                cfg.loop_mode = m;
                                save_config(&cfg);
                                msg = format!("loop = {}\n", m.as_str());
                            },
                            "fav_only" => if let Some(b) = parse_bool(val) {
                                if playlist.set_fav_only(b) {
                                    cfg.fav_only = b;
                                    save_config(&cfg);
                                    msg = format!("fav_only = {b}\n");
                                } else {
                                    msg = "no favorites saved yet\n".into();
                                }
                            },
                            _ => {}
                        }
                        msg
                    }
                    "st" | "status" => format_status(
                        video,
                        &cfg,
                        &playlist,
                        &vis_reason,
                        target_fps,
                        manual_paused,
                        fps_override,
                        gpu_sampler.pcts,
                        ps.last_switch,
                    ),
                    "quit" => {
                        need_quit = true;
                        "stopping va-wall\n".into()
                    }
                    _ => format!("unknown command '{verb}' (try 'h' in va-wall cli)\n"),
                }
            });
            if need_quit {
                SHOULD_QUIT.store(true, Ordering::Relaxed);
                continue;
            }
        }

        // Slideshow timer (only advances while neither manually paused nor playlist-paused)
        if !manual_paused
            && !cfg.playlist_paused
            && cfg.slideshow_secs > 0
            && cfg.loop_mode == LoopMode::All
            && playlist.len() > 1
            && target_fps > 0.0
            && ps.last_switch.elapsed() >= Duration::from_secs(cfg.slideshow_secs)
        {
            playlist.next();
            let _ = switch_to(video, wl, &cfg, &playlist, &video_cfps, &mut ps, true);
        }

        // Full pause (0 fps) when opaque / unlisted / fullscreen / locked / manual pause / waiting
        if !ps.has_video || target_fps <= 0.0 {
            was_paused = true;
            if unsafe { vw_wl_poll(wl, 120) } < 0 {
                break;
            }
            continue;
        }

        if was_paused {
            was_paused = false;
            let now = Instant::now();
            ps.next_decode_at = now;
            ps.next_present_at = now;
        }

        // Dedicated silky-smooth 60 fps transition loop using cached prev_surf + next_surf
        if !opts.no_vebox
            && let Some(t0) = ps.trans_start
        {
            let dur_ms = cfg.transition_ms.max(1) as f32;
            let p = (t0.elapsed().as_secs_f32() * 1000.0) / dur_ms;
            if unsafe { vw_wl_frame_pending(wl) } != 0 {
                if unsafe { vw_wl_poll(wl, 8) } < 0 {
                    break;
                }
                continue;
            }
            let slot = unsafe { vw_wl_find_free_slot(wl) };
            if slot < 0 {
                if unsafe { vw_wl_poll(wl, 4) } < 0 {
                    break;
                }
                continue;
            }
            if unsafe { vw_video_render_transition(video, wl, slot, ps.trans_active_mode, p) } != 0 {
                ps.trans_start = None;
                continue;
            }
            if unsafe { vw_wl_commit_slot(wl, slot) } != 0 {
                break;
            }
            ps.last_committed_slot = slot;
            if p >= 1.0 {
                ps.trans_start = None;
                let now = Instant::now();
                ps.next_decode_at = now;
                ps.next_present_at = now;
            }
            if unsafe { vw_wl_poll(wl, 0) } < 0 {
                break;
            }
            continue;
        }

        let now = Instant::now();
        if now < ps.next_decode_at {
            let wait_ms = ps.next_decode_at
                .duration_since(now)
                .as_millis()
                .clamp(1, 50) as i32;
            if unsafe { vw_wl_poll(wl, wait_ms) } < 0 {
                break;
            }
            continue;
        }

        // Decode next frame at TRUE 1x real-time speed (keeps H.264 DPB references intact)
        let dec = unsafe { vw_video_decode_next(video) };
        if dec < 0 {
            eprintln!("va-wall: decode error, advancing");
            if playlist.len() > 1 {
                playlist.next();
                let _ = switch_to(video, wl, &cfg, &playlist, &video_cfps, &mut ps, true);
                continue;
            }
            let _ = unsafe { vw_video_seek_start(video) };
            continue;
        }
        if dec == 0 {
            continue;
        }

        // In 'drop' mode, decode at 1x real-time speed; in 'slow' mode, decode at target_fps
        let decode_fps = if cfg.pace_mode == PaceMode::Slow && target_fps < base_fps - 0.5 {
            target_fps
        } else {
            base_fps
        };
        let src_dur = Duration::from_secs_f64((1.0 / decode_fps).max(0.001));
        ps.next_decode_at += src_dur;
        if ps.next_decode_at + src_dur < Instant::now() {
            ps.next_decode_at = Instant::now() + src_dur;
        }

        // True frame-dropping: skip VeBox + Hyprland commit if not yet due for presentation!
        let drop_mode = cfg.pace_mode == PaceMode::Drop && target_fps < base_fps - 0.5;
        let now2 = Instant::now();
        if drop_mode && now2 < ps.next_present_at {
            if unsafe { vw_wl_poll(wl, 0) } < 0 {
                break;
            }
            continue;
        }

        // Wait briefly only if compositor hasn't released a buffer / finished last frame
        if unsafe { vw_wl_frame_pending(wl) } != 0 {
            if unsafe { vw_wl_poll(wl, 0) } < 0 {
                break;
            }
            if unsafe { vw_wl_frame_pending(wl) } != 0 {
                continue;
            }
        }

        let slot = unsafe { vw_wl_find_free_slot(wl) };
        if slot < 0 {
            if unsafe { vw_wl_poll(wl, 0) } < 0 {
                break;
            }
            continue;
        }

        let proc_rc = if opts.no_vebox {
            unsafe { vw_video_export_direct_to_slot(video, wl, slot) }
        } else {
            unsafe {
                vw_video_process_to_slot_cb(
                    video,
                    wl,
                    slot,
                    cfg.fit_mode,
                    cfg.scale_mode,
                    cfg.brightness,
                    cfg.contrast,
                    cfg.saturation,
                    cfg.hue,
                )
            }
        };
        if proc_rc != 0 {
            break;
        }

        if unsafe { vw_wl_commit_slot(wl, slot) } != 0 {
            break;
        }
        ps.last_committed_slot = slot;

        let present_dur = Duration::from_secs_f64((1.0 / target_fps.max(1.0)).max(0.001));
        ps.next_present_at += present_dur;
        if ps.next_present_at + present_dur < now2 {
            ps.next_present_at = now2 + present_dur;
        }

        if unsafe { vw_wl_poll(wl, 0) } < 0 {
            break;
        }
    }

    save_all_state(&playlist, &video_cfps);
    unsafe {
        vw_wl_destroy(wl, video);
        vw_video_destroy(video);
    }
    if cfg.dynamic_theme {
        restore_static_theme(cfg.theme_mode);
    }
    ExitCode::SUCCESS
}

fn run_systemctl(action: &str) -> ExitCode {
    let status = std::process::Command::new("systemctl")
        .args(["--user", action, "va-wall.service"])
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("va-wall.service: {action} ok");
            ExitCode::SUCCESS
        }
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("va-wall: failed to run systemctl: {e}");
            ExitCode::from(1)
        }
    }
}

fn scheme_hex(json: &str, key: &str, fallback: &str, alpha: &str) -> String {
    let needle = format!("\"{key}\":");
    if let Some(pos) = json.find(&needle) {
        let rest = json[pos + needle.len()..].trim_start();
        if let Some(after_q) = rest.strip_prefix('"')
            && after_q.len() >= 6
            && after_q.as_bytes()[..6].iter().all(|b| b.is_ascii_hexdigit())
        {
            return format!("{}{alpha}", &after_q[..6]);
        }
    }
    format!("{fallback}{alpha}")
}

fn run_popup_menu() -> ExitCode {
    use std::io::Write;
    let kv_res = ipc::send_command("state-kv");
    let running = kv_res.is_ok();

    let (items, lines) = if !running {
        ("Start va-wall\nOpen Manager\n".to_string(), "2")
    } else {
        let kv = kv_res.unwrap_or_default();
        let pl_paused = kv.lines().any(|l| l.trim() == "playlist_paused=true");
        let pl_item = if pl_paused {
            "Resume Playlist"
        } else {
            "Pause Playlist"
        };
        (format!("Stop va-wall\n{pl_item}\nOpen Manager\n"), "3")
    };

    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    let scheme = fs::read_to_string(PathBuf::from(home).join(".local/state/caelestia/scheme.json"))
        .unwrap_or_default();
    let bg = format!("--background={}", scheme_hex(&scheme, "surfaceContainer", "1e1e2e", "ee"));
    let fg = format!("--text-color={}", scheme_hex(&scheme, "onSurface", "cdd6f4", "ff"));
    let mc = format!("--match-color={}", scheme_hex(&scheme, "primary", "89b4fa", "ff"));
    let sc = format!(
        "--selection-color={}",
        scheme_hex(&scheme, "surfaceContainerHighest", "313244", "ff")
    );
    let stc = format!("--selection-text-color={}", scheme_hex(&scheme, "onSurface", "cdd6f4", "ff"));
    let bc = format!("--border-color={}", scheme_hex(&scheme, "primary", "89b4fa", "ff"));
    let lines_arg = format!("--lines={lines}");

    let mut child = match std::process::Command::new("fuzzel")
        .args([
            "--dmenu",
            "--prompt=va-wall ❯ ",
            &lines_arg,
            "--width=28",
            &bg,
            &fg,
            &mc,
            &sc,
            &stc,
            &bc,
            "--border-radius=12",
            "--border-width=2",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            // Fallback to wofi
            match std::process::Command::new("wofi")
                .args(["--dmenu", "--prompt", "va-wall"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("va-wall menu: need fuzzel or wofi ({e})");
                    return ExitCode::from(1);
                }
            }
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(items.as_bytes());
    }
    let Ok(out) = child.wait_with_output() else {
        return ExitCode::SUCCESS;
    };
    let pick = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match pick.as_str() {
        "Start va-wall" => return run_systemctl("start"),
        "Stop va-wall" => {
            let rc = run_systemctl("stop");
            if ipc::send_command("state-kv").is_ok() {
                let _ = ipc::send_command("quit");
            }
            return rc;
        }
        "Pause Playlist" => {
            let _ = ipc::send_command("playlist-pause");
        }
        "Resume Playlist" => {
            let _ = ipc::send_command("playlist-resume");
        }
        "Open Manager" => {
            let exe = env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    let h = env::var("HOME").unwrap_or_default();
                    format!("{h}/.local/bin/va-wall")
                });
            let _ = std::process::Command::new("/usr/bin/kitty")
                .args([
                    "--title",
                    "va-wall",
                    "-o",
                    "initial_window_width=105c",
                    "-o",
                    "initial_window_height=32c",
                    "-o",
                    "remember_window_size=no",
                    "-e",
                    &exe,
                    "cli",
                ])
                .spawn();
        }
        _ => {}
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(first) = args.first() {
        match first.as_str() {
            "cli" => {
                let simple = args.iter().any(|a| a == "--simple");
                return ExitCode::from(ipc::run_interactive_cli(simple) as u8);
            }
            "ctl" => return ExitCode::from(ipc::run_ctl(&args[1..]) as u8),
            "menu" => return run_popup_menu(),
            "start" | "bg" => return run_systemctl("start"),
            "stop" => return run_systemctl("stop"),
            "restart" => return run_systemctl("restart"),
            "status" => {
                let active = std::process::Command::new("systemctl")
                    .args(["--user", "is-active", "va-wall.service"])
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_else(|| "unknown".into());
                println!("va-wall.service: {active}");
                if let Ok(resp) = ipc::send_command("status") {
                    print!("{resp}");
                }
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    run_daemon(&args)
}
