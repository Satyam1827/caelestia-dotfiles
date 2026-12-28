use crate::ipc::{send_command, socket_exists};
use crate::playlist::is_video_ext;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

unsafe extern "C" {
    fn vw_term_is_tty() -> i32;
    fn vw_term_enter_raw() -> i32;
    fn vw_term_leave_raw();
    fn vw_term_size(cols: *mut i32, rows: *mut i32);
    fn vw_term_read(buf: *mut u8, max_len: i32, timeout_ms: i32) -> i32;
}

pub fn is_tty() -> bool {
    unsafe { vw_term_is_tty() != 0 }
}

struct RawTerm;

impl RawTerm {
    fn enter() -> Option<Self> {
        if unsafe { vw_term_enter_raw() } != 0 {
            return None;
        }
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J");
        let _ = out.flush();
        Some(Self)
    }
}

impl Drop for RawTerm {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[?25h\x1b[0m\x1b[?1049l");
        let _ = out.flush();
        unsafe { vw_term_leave_raw() };
    }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Tab {
    Playlist,
    Windows,
    Settings,
    Color,
}

#[derive(Clone, Eq, PartialEq)]
enum PromptKind {
    Search,
    BlockTitle,
    VideoCfps(usize),
    NumericSetting(usize),
    ColorValue(usize),
    DirPath,
}

struct FolderBrowser {
    cwd: PathBuf,
    entries: Vec<(String, PathBuf, usize)>, // (display, path, video_count)
    sel: usize,
    scroll: usize,
}

fn count_videos_in_dir(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| e.path().is_file() && is_video_ext(&e.path()))
        .count()
}

impl FolderBrowser {
    fn open(start: &Path) -> Self {
        let cwd = if start.is_dir() {
            start.to_path_buf()
        } else {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/"))
        };
        let mut fb = Self {
            cwd,
            entries: Vec::new(),
            sel: 0,
            scroll: 0,
        };
        fb.refresh();
        fb
    }

    fn refresh(&mut self) {
        self.entries.clear();
        if let Some(parent) = self.cwd.parent() {
            let cnt = count_videos_in_dir(parent);
            self.entries
                .push((".. (parent)".into(), parent.to_path_buf(), cnt));
        }
        let mut dirs = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.cwd) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let cnt = count_videos_in_dir(&p);
                    dirs.push((format!("{name}/"), p, cnt));
                }
            }
        }
        dirs.sort_by_key(|a| a.0.to_ascii_lowercase());
        self.entries.extend(dirs);
        if self.sel >= self.entries.len() {
            self.sel = self.entries.len().saturating_sub(1);
        }
        self.scroll = 0;
    }
}

enum Key {
    None,
    Eof,
    Up,
    Down,
    Left,
    Right,
    Enter,
    Esc,
    Tab,
    Backspace,
    Char(char),
}

struct KeyReader {
    q: VecDeque<u8>,
}

impl KeyReader {
    fn new() -> Self {
        Self { q: VecDeque::new() }
    }

    fn fill(&mut self, timeout_ms: i32) -> i32 {
        let mut buf = [0u8; 64];
        let n = unsafe { vw_term_read(buf.as_mut_ptr(), buf.len() as i32, timeout_ms) };
        if n > 0 {
            self.q.extend(&buf[..n as usize]);
        }
        n
    }

    fn read_key(&mut self, timeout_ms: i32) -> Key {
        if self.q.is_empty() {
            let n = self.fill(timeout_ms);
            if n < 0 {
                return Key::Eof;
            }
            if n == 0 {
                return Key::None;
            }
        }
        let Some(b) = self.q.pop_front() else {
            return Key::None;
        };
        match b {
            0x03 => Key::Char('q'),
            0x09 => Key::Tab,
            0x0d | 0x0a => Key::Enter,
            0x7f | 0x08 => Key::Backspace,
            0x1b => {
                if self.q.is_empty() {
                    let _ = self.fill(10);
                }
                if self.q.front() == Some(&b'[') {
                    self.q.pop_front();
                    // Collect full CSI sequence (params 0x30..=0x3f, intermediates 0x20..=0x2f, final 0x40..=0x7e)
                    let mut final_b = None;
                    let mut params = Vec::new();
                    for _ in 0..16 {
                        if self.q.is_empty() && self.fill(5) <= 0 {
                            break;
                        }
                        let Some(c) = self.q.pop_front() else {
                            break;
                        };
                        if (0x40..=0x7e).contains(&c) {
                            final_b = Some(c);
                            break;
                        }
                        params.push(c);
                    }
                    if params.is_empty() {
                        match final_b {
                            Some(b'A') => Key::Up,
                            Some(b'B') => Key::Down,
                            Some(b'C') => Key::Right,
                            Some(b'D') => Key::Left,
                            _ => Key::None,
                        }
                    } else {
                        Key::None
                    }
                } else {
                    Key::Esc
                }
            }
            c if (0x20..0x7f).contains(&c) => Key::Char(c as char),
            _ => Key::None,
        }
    }
}

fn trunc(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let mut out = String::new();
    for _ in 0..max_chars {
        match it.next() {
            Some(c) => out.push(c),
            None => return out,
        }
    }
    if it.next().is_some() && max_chars > 1 {
        out.pop();
        out.push('…');
    }
    out
}

fn parse_kv(resp: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in resp.lines() {
        if let Some((k, v)) = line.split_once('=') {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    m
}

fn parse_cfps_map(s: &str) -> HashMap<usize, String> {
    let mut m = HashMap::new();
    for item in s.split(',') {
        if let Some((k, v)) = item.split_once(':')
            && let Ok(idx) = k.trim().parse::<usize>()
        {
            m.insert(idx, v.trim().to_string());
        }
    }
    m
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum NumKind {
    None,
    Fps { min: u32, max: u32, default: &'static str },
    Speed,
    Slideshow,
    TransMs,
    Dir,
}

struct SettingItem {
    key: &'static str,
    label: &'static str,
    help: &'static str,
    options: &'static [&'static str],
    num: NumKind,
}

const SETTINGS: &[SettingItem] = &[
    SettingItem {
        key: "wallpaper_dir",
        label: "Wallpaper folder",
        help: "Enter/e to browse folders or press / inside picker",
        options: &[],
        num: NumKind::Dir,
    },
    SettingItem {
        key: "blank_fps",
        label: "Blank workspace FPS",
        help: "0 = native FPS (type number or ←→)",
        options: &["0", "60", "48", "30", "24"],
        num: NumKind::Fps { min: 0, max: 120, default: "0" },
    },
    SettingItem {
        key: "covered_fps",
        label: "Translucent window FPS",
        help: "Global FPS behind terminals (type or ←→)",
        options: &["0", "12", "15", "24", "30", "48", "60"],
        num: NumKind::Fps { min: 0, max: 120, default: "24" },
    },
    SettingItem {
        key: "video_covered_fps",
        label: "This video trans. FPS",
        help: "Override for current video only (empty=default)",
        options: &["default", "0", "12", "15", "24", "30", "48", "60"],
        num: NumKind::Fps { min: 0, max: 120, default: "default" },
    },
    SettingItem {
        key: "opaque_fps",
        label: "Opaque window FPS",
        help: "0 = paused behind zen/ytm-rs/btop",
        options: &["0", "12", "15", "24", "30"],
        num: NumKind::Fps { min: 0, max: 120, default: "0" },
    },
    SettingItem {
        key: "mixed_policy",
        label: "Mixed workspace policy",
        help: "any_opaque = 0 fps if any opaque; majority = area",
        options: &["any_opaque", "majority"],
        num: NumKind::None,
    },
    SettingItem {
        key: "unknown_policy",
        label: "Unlisted apps policy",
        help: "How to treat apps not in rules.conf",
        options: &["opaque", "translucent"],
        num: NumKind::None,
    },
    SettingItem {
        key: "pace_mode",
        label: "Frame pacing mode",
        help: "drop = 1x speed (recommended); slow = decode slower",
        options: &["drop", "slow"],
        num: NumKind::None,
    },
    SettingItem {
        key: "battery_mode",
        label: "On-battery mode",
        help: "rules = window rules decide; cap_24; pause",
        options: &["rules", "cap_24", "pause"],
        num: NumKind::None,
    },
    SettingItem {
        key: "lock_pause",
        label: "Pause on hyprlock",
        help: "Auto-pause while screen is locked",
        options: &["true", "false"],
        num: NumKind::None,
    },
    SettingItem {
        key: "notifications",
        label: "Desktop notifications",
        help: "Show toast on shortcut next/prev/pause",
        options: &["true", "false"],
        num: NumKind::None,
    },
    SettingItem {
        key: "caelestia_actions",
        label: "Caelestia actions",
        help: "Add .va-wall popup menu in launcher",
        options: &["true", "false"],
        num: NumKind::None,
    },
    SettingItem {
        key: "transition",
        label: "Transition effect",
        help: "VeBox hardware transition (random picks per switch)",
        options: &["random", "crossfade", "fade", "fade-in", "wipe-left", "wipe-right", "none"],
        num: NumKind::None,
    },
    SettingItem {
        key: "transition_ms",
        label: "Transition duration",
        help: "ms, 0-3000 (type or ←→)",
        options: &["0", "250", "400", "600", "900", "1200"],
        num: NumKind::TransMs,
    },
    SettingItem {
        key: "dynamic_theme",
        label: "Dynamic theme sync",
        help: "Match Caelestia colors; restore static on stop",
        options: &["true", "false"],
        num: NumKind::None,
    },
    SettingItem {
        key: "theme_mode",
        label: "Theme light/dark mode",
        help: "keep = preserve dark/light; auto = by video",
        options: &["keep", "auto"],
        num: NumKind::None,
    },
    SettingItem {
        key: "fps_override",
        label: "Manual FPS override",
        help: "auto = use 3-tier dynamic rules",
        options: &["auto", "0", "24", "30", "60"],
        num: NumKind::Fps { min: 0, max: 120, default: "auto" },
    },
    SettingItem {
        key: "fit",
        label: "Aspect fit mode",
        help: "cover = fill; fit = letterbox; stretch = warp",
        options: &["cover", "fit", "stretch"],
        num: NumKind::None,
    },
    SettingItem {
        key: "scale",
        label: "Scaler (Intel VPP)",
        help: "default = VeBox/SFC (0% 3D!); hq/fast use 3D",
        options: &["default", "hq", "fast"],
        num: NumKind::None,
    },
    SettingItem {
        key: "speed",
        label: "Playback speed",
        help: "0.25 - 4.00x (type or ←→)",
        options: &["0.50", "0.75", "1.00", "1.25", "1.50", "2.00"],
        num: NumKind::Speed,
    },
    SettingItem {
        key: "slideshow",
        label: "Slideshow interval",
        help: "seconds, 0 = off (type or ←→)",
        options: &["0", "30", "60", "120", "300", "600"],
        num: NumKind::Slideshow,
    },
    SettingItem {
        key: "playlist_paused",
        label: "Pause playlist",
        help: "Freeze slideshow rotation (keep video playing)",
        options: &["false", "true"],
        num: NumKind::None,
    },
    SettingItem {
        key: "shuffle",
        label: "Shuffle playlist",
        help: "Non-repeating Fisher-Yates shuffle",
        options: &["false", "true"],
        num: NumKind::None,
    },
    SettingItem {
        key: "loop",
        label: "Loop mode",
        help: "all = cycle playlist; one = repeat video",
        options: &["all", "one"],
        num: NumKind::None,
    },
    SettingItem {
        key: "fav_only",
        label: "Favorites only",
        help: "Play only starred wallpapers",
        options: &["false", "true"],
        num: NumKind::None,
    },
];

fn cycle_option<'a>(options: &[&'a str], current: &str, dir: i32) -> &'a str {
    let cur = current.trim();
    let idx = options
        .iter()
        .position(|&o| {
            o == cur
                || cur
                    .parse::<f64>()
                    .ok()
                    .zip(o.parse::<f64>().ok())
                    .is_some_and(|(a, b)| (a - b).abs() < 0.01)
        })
        .unwrap_or(0);
    let len = options.len() as i32;
    let next = (idx as i32 + dir).rem_euclid(len) as usize;
    options[next]
}

fn bar(val: f64, lo: f64, hi: f64, width: usize) -> String {
    let frac = ((val - lo) / (hi - lo)).clamp(0.0, 1.0);
    let fill = (frac * width as f64).round() as usize;
    let mut s = String::with_capacity(width * 3);
    for i in 0..width {
        if i < fill {
            s.push('█');
        } else {
            s.push('░');
        }
    }
    s
}

fn parse_playlist_rows(raw: &str) -> Vec<(usize, bool, bool, String)> {
    let mut rows = Vec::new();
    for line in raw.lines() {
        let l = line.trim_end();
        if l.is_empty() || l.starts_with('(') {
            continue;
        }
        let active = l.starts_with('>');
        let star = l.contains('★');
        if let Some(dot) = l.find(". ") {
            let num = l[..dot]
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<usize>()
                .unwrap_or(rows.len() + 1);
            let name = l[dot + 2..].trim().to_string();
            rows.push((num, active, star, name));
        }
    }
    rows
}

struct LiveWinRow {
    tag: String,
    class: String,
    title: String,
    why: String,
}

fn extract_debug_quoted(s: &str, key: &str) -> String {
    let needle = format!("{key}=\"");
    let Some(pos) = s.find(&needle) else {
        return String::new();
    };
    let mut out = String::new();
    let mut chars = s[pos + needle.len()..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            },
            other => out.push(other),
        }
    }
    out
}

fn parse_win_rows(raw: &str) -> Vec<LiveWinRow> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if !t.starts_with('[') {
            continue;
        }
        let Some(end_tag) = t.find(']') else {
            continue;
        };
        let tag = t[1..end_tag].trim().to_string();
        let class = extract_debug_quoted(t, "class");
        let title = extract_debug_quoted(t, "title");
        let why = t
            .rfind('(')
            .and_then(|i| t.rfind(')').filter(|&e| e > i).map(|e| t[i + 1..e].to_string()))
            .unwrap_or_default();
        out.push(LiveWinRow {
            tag,
            class,
            title,
            why,
        });
    }
    out
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum DaemonState {
    Stopped,
    Busy,
    WaitingForDir,
    Online,
}

fn service_is_active() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "va-wall.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|st| st.success())
        .unwrap_or(false)
}

fn save_wallpaper_dir_offline(dir: &Path) -> String {
    let mut cfg = crate::config::load_config();
    cfg.wallpaper_dir = dir.to_path_buf();
    crate::config::save_config(&cfg);
    format!(
        "saved folder -> {} (press s/S to start va-wall)",
        dir.display()
    )
}

fn apply_folder_choice(chosen: &str, dstate: DaemonState) -> (bool, String) {
    if dstate == DaemonState::Online || dstate == DaemonState::WaitingForDir {
        let resp = send_command(&format!("dir {chosen}"))
            .unwrap_or_else(|e| e)
            .trim()
            .to_string();
        if resp.starts_with("folder ->") {
            return (true, resp);
        }
        // Fallback if daemon rejected or disconnected
        if resp.contains("no video files") {
            return (false, resp);
        }
    }
    let msg = save_wallpaper_dir_offline(Path::new(chosen));
    (true, msg)
}

fn start_daemon_and_wait() -> String {
    match Command::new("systemctl")
        .args(["--user", "start", "va-wall.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(out) if out.status.success() => {
            for _ in 0..40 {
                if send_command("state-kv").is_ok() {
                    return "Started va-wall in background (safe to close terminal)".into();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            "va-wall.service started — still loading first video…".into()
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if err.is_empty() {
                "Failed to start va-wall.service".into()
            } else {
                format!("Start failed: {err}")
            }
        }
        Err(e) => format!("Failed to run systemctl: {e}"),
    }
}

pub fn run_tui() -> i32 {
    if !is_tty() {
        return crate::ipc::run_line_cli();
    }

    let _raw = match RawTerm::enter() {
        Some(r) => r,
        None => return crate::ipc::run_line_cli(),
    };

    let mut tab = Tab::Playlist;
    let mut pl_sel: usize = 0;
    let mut pl_scroll: usize = 0;
    let mut show_excluded = false;
    let mut win_sel: usize = 0;
    let mut set_sel: usize = 0;
    let mut col_sel: usize = 0;
    let mut search = String::new();
    let mut prompt_mode: Option<PromptKind> = None;
    let mut prompt_buf = String::new();
    let mut browser: Option<FolderBrowser> = None;
    let mut kr = KeyReader::new();
    let mut toast = String::from("Ready — 1-4 tabs, D folder picker, c per-video FPS, e/digits edit");

    loop {
        let mut cols_i = 80i32;
        let mut rows_i = 24i32;
        unsafe { vw_term_size(&mut cols_i, &mut rows_i) };
        let cols = (cols_i as usize).max(60);
        let rows = (rows_i as usize).max(18);
        let inner = cols.saturating_sub(2);

        let kv_res = send_command("state-kv");
        let (mut dstate, kv) = match kv_res {
            Ok(r) => (DaemonState::Online, parse_kv(&r)),
            Err(_) => {
                let busy = socket_exists() || service_is_active();
                (
                    if busy { DaemonState::Busy } else { DaemonState::Stopped },
                    HashMap::new(),
                )
            }
        };
        let cur_tot_chk = kv
            .get("total")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let reason_chk = kv.get("reason").map(String::as_str).unwrap_or("");
        if dstate == DaemonState::Online
            && (cur_tot_chk == 0 || reason_chk.starts_with("waiting for "))
        {
            dstate = DaemonState::WaitingForDir;
        }
        let cfps_map = kv
            .get("video_cfps_map")
            .map(|s| parse_cfps_map(s))
            .unwrap_or_default();
        let pl_raw = if show_excluded {
            send_command("excluded").unwrap_or_default()
        } else if search.is_empty() {
            send_command("list").unwrap_or_default()
        } else {
            send_command(&format!("find {search}")).unwrap_or_default()
        };
        let pl_rows = parse_playlist_rows(&pl_raw);
        if pl_sel >= pl_rows.len() && !pl_rows.is_empty() {
            pl_sel = pl_rows.len() - 1;
        }
        let excl_count = kv
            .get("excluded_count")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let hover_info = if tab == Tab::Playlist && browser.is_none() {
            pl_rows.get(pl_sel).and_then(|(num, _, _, _)| {
                let q = if show_excluded {
                    format!("info excl:{num}")
                } else {
                    format!("info {num}")
                };
                send_command(&q).ok().map(|r| parse_kv(&r))
            })
        } else {
            None
        };

        let win_raw = send_command("windows").unwrap_or_default();
        let win_rows = parse_win_rows(&win_raw);
        if win_sel >= win_rows.len() && !win_rows.is_empty() {
            win_sel = win_rows.len() - 1;
        }

        let mut frame = String::with_capacity(8192);
        frame.push_str("\x1b[H\x1b[2J");

        let cur_name = kv.get("name").map(String::as_str).unwrap_or("(none)");
        let cur_pos = kv.get("pos").map(String::as_str).unwrap_or("0");
        let cur_tot = kv.get("total").map(String::as_str).unwrap_or("0");
        let cur_res = kv.get("res").map(String::as_str).unwrap_or("?");
        let cur_fps = kv.get("vid_fps").map(String::as_str).unwrap_or("0");
        let cur_fav = kv.get("is_fav").map(|s| s == "true").unwrap_or(false);
        let target_fps = kv
            .get("target_fps")
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let reason = kv.get("reason").map(String::as_str).unwrap_or("?");
        let gpu_3d = kv.get("gpu_3d").map(String::as_str).unwrap_or("0.0");
        let gpu_dec = kv.get("gpu_dec").map(String::as_str).unwrap_or("0.0");
        let gpu_vecs = kv.get("gpu_vecs").map(String::as_str).unwrap_or("0.0");
        let rss = kv.get("rss_mb").map(String::as_str).unwrap_or("0");
        let shuf = kv.get("shuffle").map(String::as_str).unwrap_or("off");
        let lmode = kv.get("loop").map(String::as_str).unwrap_or("all");
        let fav_only = kv.get("fav_only").map(String::as_str).unwrap_or("off");
        let ss = kv.get("ss_status").map(String::as_str).unwrap_or("off");
        let wp_dir = kv.get("wallpaper_dir").map(String::as_str).unwrap_or("");
        let g_cfps = kv.get("covered_fps").map(String::as_str).unwrap_or("24");

        let tier_color = match dstate {
            DaemonState::Stopped => "\x1b[1;31m",
            DaemonState::Busy | DaemonState::WaitingForDir => "\x1b[1;33m",
            DaemonState::Online => {
                if target_fps <= 0.0 {
                    "\x1b[1;31m"
                } else if reason.starts_with("translucent") {
                    "\x1b[1;33m"
                } else {
                    "\x1b[1;32m"
                }
            }
        };

        frame.push_str("\x1b[38;5;111m┌─ \x1b[1;38;5;117mva-wall v0.9.0\x1b[0;38;5;111m ");
        frame.push_str(&"─".repeat(inner.saturating_sub(17)));
        frame.push_str("┐\x1b[0m\r\n");

        let star = if cur_fav { " \x1b[33m★\x1b[0m" } else { "" };
        let h1 = match dstate {
            DaemonState::Online => trunc(
                &format!("▶ {cur_name}  [{cur_pos}/{cur_tot}]  {cur_res} @ {cur_fps}fps"),
                inner.saturating_sub(if cur_fav { 5 } else { 3 }),
            ),
            DaemonState::WaitingForDir => trunc(
                &format!("◌ Waiting for wallpapers in {wp_dir}"),
                inner.saturating_sub(3),
            ),
            DaemonState::Busy => trunc(
                "◌ Background daemon is starting / loading video…",
                inner.saturating_sub(3),
            ),
            DaemonState::Stopped => trunc(
                "■ Background daemon is stopped",
                inner.saturating_sub(3),
            ),
        };
        frame.push_str(&format!(
            "\x1b[38;5;111m│\x1b[0m {h1}{star}\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
        ));

        let h2 = match dstate {
            DaemonState::Online => trunc(
                &format!(
                    "● {reason} -> {target_fps:.0} fps   3D:{gpu_3d}%  Dec:{gpu_dec}%  VeBox:{gpu_vecs}%  RAM:{rss}MB"
                ),
                inner.saturating_sub(2),
            ),
            DaemonState::WaitingForDir => trunc(
                "● FOLDER EMPTY/UNMOUNTED — mount drive, press s/S to retry, or D to pick folder",
                inner.saturating_sub(2),
            ),
            DaemonState::Busy => trunc(
                "● DAEMON BUSY (opening video / initializing VA-API) — please wait…",
                inner.saturating_sub(2),
            ),
            DaemonState::Stopped => trunc(
                "● DAEMON STOPPED — press s/S (or Enter) to start in background",
                inner.saturating_sub(2),
            ),
        };
        frame.push_str(&format!(
            "\x1b[38;5;111m│\x1b[0m {tier_color}{h2}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
        ));

        let h3 = trunc(
            &format!("SHUFFLE:{shuf}  │  LOOP:{lmode}  │  FAV-ONLY:{fav_only}  │  SLIDESHOW:{ss}  │  DIR:{wp_dir}"),
            inner.saturating_sub(2),
        );
        frame.push_str(&format!(
            "\x1b[38;5;111m│\x1b[0m \x1b[2m{h3}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
        ));

        let tab_str = |t: Tab, label: &str| {
            if tab == t && browser.is_none() {
                format!("\x1b[1;30;48;5;111m {label} \x1b[0;38;5;111m")
            } else {
                format!("\x1b[0;37m {label} \x1b[38;5;111m")
            }
        };
        let header_tabs = if browser.is_some() {
            "\x1b[1;30;48;5;215m Folder Browser \x1b[0;38;5;111m".to_string()
        } else {
            format!(
                "{}─{}─{}─{}",
                tab_str(Tab::Playlist, "1 Playlist"),
                tab_str(Tab::Windows, "2 Windows & Rules"),
                tab_str(Tab::Settings, "3 Settings & FPS"),
                tab_str(Tab::Color, "4 Color (VeBox)"),
            )
        };
        frame.push_str(&format!(
            "\x1b[38;5;111m├─{header_tabs}─\x1b[K\x1b[{cols}G┤\x1b[0m\r\n"
        ));

        let body_h = rows.saturating_sub(if tab == Tab::Playlist && browser.is_none() {
            10
        } else {
            8
        });
        let mut lines_written = 0usize;

        if let Some(ref mut fb) = browser {
            let cur_vids = count_videos_in_dir(&fb.cwd);
            let path_line = trunc(
                &format!("Folder: {}  ({cur_vids} videos here)", fb.cwd.display()),
                inner.saturating_sub(2),
            );
            frame.push_str(&format!(
                "\x1b[38;5;111m│\x1b[0m \x1b[1;36m{path_line}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
            ));
            lines_written += 1;

            let avail = body_h.saturating_sub(lines_written);
            if fb.sel < fb.scroll {
                fb.scroll = fb.sel;
            } else if fb.sel >= fb.scroll + avail && avail > 0 {
                fb.scroll = fb.sel + 1 - avail;
            }
            for (i, (label, _, cnt)) in fb.entries.iter().enumerate().skip(fb.scroll).take(avail) {
                let badge = if *cnt > 0 {
                    format!(" ({cnt} videos)")
                } else {
                    String::new()
                };
                let text = trunc(&format!("{label}{badge}"), inner.saturating_sub(3));
                if i == fb.sel {
                    frame.push_str(&format!(
                        "\x1b[38;5;111m│\x1b[0m \x1b[1;38;5;232;48;5;215m {text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                    ));
                } else {
                    frame.push_str(&format!(
                        "\x1b[38;5;111m│\x1b[0m  {text}\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                    ));
                }
                lines_written += 1;
            }
        } else {
            match tab {
                Tab::Playlist => {
                    if show_excluded {
                        frame.push_str(&format!(
                            "\x1b[38;5;111m│\x1b[0m \x1b[1;33mEXCLUDED VIDEOS ({excl_count})\x1b[0m  \x1b[2m(press x/Enter to restore, X to return)\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                        ));
                        lines_written += 1;
                    } else if !search.is_empty() {
                        frame.push_str(&format!(
                            "\x1b[38;5;111m│\x1b[0m \x1b[36mFilter:\x1b[0m {search}  \x1b[2m(Esc clears)\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                        ));
                        lines_written += 1;
                    }
                    let avail = body_h.saturating_sub(lines_written);
                    if pl_sel < pl_scroll {
                        pl_scroll = pl_sel;
                    } else if pl_sel >= pl_scroll + avail && avail > 0 {
                        pl_scroll = pl_sel + 1 - avail;
                    }
                    if pl_rows.is_empty() {
                        let empty_msg = if show_excluded {
                            "(no excluded videos — press X to return)"
                        } else {
                            "(no videos found — press D to pick a folder)"
                        };
                        frame.push_str(&format!(
                            "\x1b[38;5;111m│\x1b[0m  \x1b[2m{empty_msg}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                        ));
                        lines_written += 1;
                    } else {
                        for (i, (num, active, is_star, name)) in
                            pl_rows.iter().enumerate().skip(pl_scroll).take(avail)
                        {
                            let mark = if show_excluded {
                                "×"
                            } else if *active {
                                "▶"
                            } else {
                                " "
                            };
                            let st = if *is_star { "★" } else { " " };
                            let badge = if show_excluded {
                                " [EXCLUDED]".to_string()
                            } else {
                                cfps_map
                                    .get(num)
                                    .map(|f| format!(" [{f}fps]"))
                                    .unwrap_or_default()
                            };
                            let text = trunc(
                                &format!("{mark} {st} {num:>2}. {name}{badge}"),
                                inner.saturating_sub(3),
                            );
                            if i == pl_sel {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m \x1b[1;38;5;232;48;5;117m {text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            } else if show_excluded {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m \x1b[2;31m {text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            } else if *active {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m \x1b[1;32m {text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            } else {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m  {text}\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            }
                            lines_written += 1;
                        }
                    }
                }
                Tab::Windows => {
                    let hdr = format!(
                        "Active windows (select row: [a] allow {g_cfps}fps  [b] block 0fps  [t] block title)"
                    );
                    frame.push_str(&format!(
                        "\x1b[38;5;111m│\x1b[0m \x1b[1;36m{}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n",
                        trunc(&hdr, inner.saturating_sub(2))
                    ));
                    lines_written += 1;
                    if win_rows.is_empty() {
                        frame.push_str(&format!(
                            "\x1b[38;5;111m│\x1b[0m  \x1b[32mBlank workspace (0 windows -> blank_fps)\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                        ));
                        lines_written += 1;
                    } else {
                        for (i, w) in win_rows.iter().enumerate() {
                            if lines_written + 4 >= body_h {
                                break;
                            }
                            let col = if w.why.contains("translucent") {
                                "\x1b[33m"
                            } else {
                                "\x1b[31m"
                            };
                            let text = trunc(
                                &format!("[{}] {} — {} ({})", w.tag, w.class, w.title, w.why),
                                inner.saturating_sub(3),
                            );
                            if i == win_sel {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m \x1b[1;38;5;232;48;5;117m {text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            } else {
                                frame.push_str(&format!(
                                    "\x1b[38;5;111m│\x1b[0m  {col}{text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                                ));
                            }
                            lines_written += 1;
                        }
                    }
                    if lines_written + 4 < body_h {
                        frame.push_str(&format!(
                            "\x1b[38;5;111m│\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                        ));
                        lines_written += 1;
                        let tc = kv.get("rules_trans").map(String::as_str).unwrap_or("");
                        let oc = kv.get("rules_opaque").map(String::as_str).unwrap_or("");
                        let ot = kv.get("rules_otitle").map(String::as_str).unwrap_or("");
                        for (lbl, val, clr) in [
                            ("Translucent classes:", tc, "\x1b[33m"),
                            ("Opaque classes:     ", oc, "\x1b[31m"),
                            ("Opaque titles:      ", ot, "\x1b[31m"),
                        ] {
                            if lines_written >= body_h {
                                break;
                            }
                            let txt = trunc(&format!("{lbl} {val}"), inner.saturating_sub(2));
                            frame.push_str(&format!(
                                "\x1b[38;5;111m│\x1b[0m {clr}{txt}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                            ));
                            lines_written += 1;
                        }
                    }
                }
                Tab::Settings => {
                    for (i, item) in SETTINGS.iter().enumerate() {
                        if lines_written >= body_h {
                            break;
                        }
                        let val = kv
                            .get(item.key)
                            .map(String::as_str)
                            .unwrap_or_else(|| item.options.first().copied().unwrap_or(""));
                        let disp = match item.key {
                            "wallpaper_dir" => trunc(val, 28),
                            "blank_fps" if val == "0" => "native (0)".to_string(),
                            "opaque_fps" if val == "0" => "paused (0)".to_string(),
                            "video_covered_fps" if val == "default" => format!("global ({g_cfps})"),
                            "slideshow" if val == "0" => "off".to_string(),
                            _ => val.to_string(),
                        };
                        let line_txt = if item.num == NumKind::Dir {
                            format!("{:<24}  [ {disp} ]   {}", item.label, item.help)
                        } else {
                            format!("{:<24}  < {:<12} >   {}", item.label, disp, item.help)
                        };
                        let t = trunc(&line_txt, inner.saturating_sub(3));
                        if i == set_sel {
                            frame.push_str(&format!(
                                "\x1b[38;5;111m│\x1b[0m \x1b[1;38;5;232;48;5;117m {t}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                            ));
                        } else {
                            frame.push_str(&format!(
                                "\x1b[38;5;111m│\x1b[0m  {t}\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                            ));
                        }
                        lines_written += 1;
                    }
                }
                Tab::Color => {
                    let b = kv.get("brightness").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    let c = kv.get("contrast").and_then(|s| s.parse::<f64>().ok()).unwrap_or(1.0);
                    let s = kv.get("saturation").and_then(|s| s.parse::<f64>().ok()).unwrap_or(1.0);
                    let h = kv.get("hue").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    let items = [
                        ("Brightness", b, -1.0, 1.0),
                        ("Contrast  ", c, 0.0, 2.0),
                        ("Saturation", s, 0.0, 2.0),
                        ("Hue       ", h, -1.0, 1.0),
                    ];
                    frame.push_str(&format!(
                        "\x1b[38;5;111m│\x1b[0m \x1b[1;36mIntel VeBox Hardware Color Balance (0% extra 3D cost!)\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                    ));
                    frame.push_str(&format!("\x1b[38;5;111m│\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"));
                    lines_written += 2;
                    let bw = inner.saturating_sub(28).clamp(10, 40);
                    for (i, (name, val, lo, hi)) in items.iter().enumerate() {
                        let row_str = format!("{name}  [{}]  {:+.2}", bar(*val, *lo, *hi, bw), val);
                        if i == col_sel {
                            frame.push_str(&format!(
                                "\x1b[38;5;111m│\x1b[0m \x1b[1;38;5;232;48;5;117m {row_str}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                            ));
                        } else {
                            frame.push_str(&format!(
                                "\x1b[38;5;111m│\x1b[0m  {row_str}\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                            ));
                        }
                        lines_written += 1;
                    }
                    frame.push_str(&format!("\x1b[38;5;111m│\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"));
                    frame.push_str(&format!(
                        "\x1b[38;5;111m│\x1b[0m  \x1b[2m←/→ (h/l) adjust ±0.05  │  e/Enter/digits type exact value  │  R reset\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
                    ));
                    lines_written += 2;
                }
            }
        }

        while lines_written < body_h {
            frame.push_str(&format!("\x1b[38;5;111m│\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"));
            lines_written += 1;
        }

        // Dedicated Video Info inspector strip on Playlist tab (feature #3: heavy badge included!)
        if tab == Tab::Playlist && browser.is_none() {
            frame.push_str("\x1b[38;5;111m├─ Video Info ");
            frame.push_str(&"─".repeat(inner.saturating_sub(13)));
            frame.push_str("┤\x1b[0m\r\n");
            let (info_text, heavy) = if let Some(ref m) = hover_info {
                let w = m.get("w").and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                let h = m.get("h").and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                let fps = m.get("fps").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                let dur = m.get("dur").map(String::as_str).unwrap_or("0");
                let codec = m.get("codec").map(String::as_str).unwrap_or("?");
                let br_kbps = m.get("bitrate_kbps").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                let bytes = m.get("bytes").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                let cfps = m.get("cfps").map(String::as_str).unwrap_or("default");
                let mb = bytes as f64 / (1024.0 * 1024.0);
                let mbps = br_kbps as f64 / 1000.0;
                let trans_lbl = if cfps == "default" {
                    format!("{g_cfps} (global)")
                } else {
                    format!("{cfps} (custom)")
                };
                let mut badge = "";
                let mut is_heavy = false;
                if w >= 3840 && fps >= 50.0 {
                    badge = "  ⚠ HEAVY 4K60";
                    is_heavy = true;
                } else if mbps >= 35.0 {
                    badge = "  ⚠ HIGH BITRATE";
                    is_heavy = true;
                }
                let txt = format!(
                    "{w}×{h}  •  {fps:.0} fps  •  {codec}  •  {dur}s  •  {mb:.1} MB  •  {mbps:.1} Mbps  •  Trans: {trans_lbl}{badge}"
                );
                (trunc(&txt, inner.saturating_sub(2)), is_heavy)
            } else {
                ("Select a video to inspect native specs".to_string(), false)
            };
            let ic = if heavy { "\x1b[1;33m" } else { "\x1b[36m" };
            frame.push_str(&format!(
                "\x1b[38;5;111m│\x1b[0m {ic}{info_text}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
            ));
        }

        frame.push_str("\x1b[38;5;111m├");
        frame.push_str(&"─".repeat(inner));
        frame.push_str("┤\x1b[0m\r\n");

        if let Some(ref pm) = prompt_mode {
            let label = match pm {
                PromptKind::Search => "Filter playlist".to_string(),
                PromptKind::BlockTitle => "Block title substring".to_string(),
                PromptKind::VideoCfps(idx) => {
                    format!("Video #{idx} translucent FPS (0-120, empty/invalid=global {g_cfps})")
                }
                PromptKind::NumericSetting(idx) => {
                    let it = &SETTINGS[*idx];
                    match it.num {
                        NumKind::Fps { min, max, default } => {
                            format!("{} ({min}-{max}, empty/invalid={default})", it.label)
                        }
                        NumKind::Speed => "Playback speed (0.25-4.0, empty/invalid=1.00)".into(),
                        NumKind::Slideshow => "Slideshow seconds (0=off, empty/invalid=300)".into(),
                        NumKind::TransMs => "Transition duration ms (0-3000, empty/invalid=600)".into(),
                        _ => it.label.to_string(),
                    }
                }
                PromptKind::ColorValue(idx) => match idx {
                    0 => "Brightness (-1.0..1.0, empty/invalid=0.00)".into(),
                    1 => "Contrast (0.0..2.0, empty/invalid=1.00)".into(),
                    2 => "Saturation (0.0..2.0, empty/invalid=1.00)".into(),
                    _ => "Hue (-1.0..1.0, empty/invalid=0.00)".into(),
                },
                PromptKind::DirPath => "Wallpaper folder path (~ allowed)".into(),
            };
            let txt = trunc(&format!("{label}: {prompt_buf}_"), inner.saturating_sub(2));
            frame.push_str(&format!(
                "\x1b[38;5;111m│\x1b[0m \x1b[1;33m{txt}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
            ));
        } else {
            let t = trunc(&toast, inner.saturating_sub(2));
            frame.push_str(&format!(
                "\x1b[38;5;111m│\x1b[0m \x1b[38;5;114m{t}\x1b[0m\x1b[K\x1b[{cols}G\x1b[38;5;111m│\x1b[0m\r\n"
            ));
        }

        let win_hint = format!(
            "1-4 tabs │ a allow({g_cfps}) │ b block(0) │ t block-title │ K stop bg │ Q stop&exit │ q exit"
        );
        let hints = if browser.is_some() {
            "↑↓/jk move │ Enter open subdir │ u/Space USE THIS FOLDER │ / type path │ Esc cancel"
        } else if dstate == DaemonState::Stopped {
            "1-4 tabs │ d/D pick folder │ s/S/Enter start daemon │ q close TUI"
        } else if dstate == DaemonState::Busy {
            "1-4 tabs │ d/D pick folder │ K stop bg │ Q stop&exit │ q close TUI"
        } else if dstate == DaemonState::WaitingForDir {
            "1-4 tabs │ s/S/r retry │ d/D pick folder │ K stop bg │ Q stop&exit │ q exit"
        } else {
            match tab {
                Tab::Playlist => "1-4 tabs │ Enter play │ c FPS │ x/X excl │ d/D dir │ K stop bg │ Q stop&exit │ q exit",
                Tab::Windows => win_hint.as_str(),
                Tab::Settings => "1-4 tabs │ ←→ cycle │ e/Enter/digits edit │ d/D dir │ K stop bg │ Q stop&exit │ q exit",
                Tab::Color => "1-4 tabs │ ←→ adjust │ e/Enter/digits exact │ R reset │ d/D dir │ K stop bg │ Q stop&exit │ q exit",
            }
        };
        frame.push_str("\x1b[38;5;111m└─ \x1b[2;37m");
        frame.push_str(&trunc(hints, inner.saturating_sub(4)));
        frame.push_str("\x1b[0;38;5;111m\x1b[K\x1b[");
        frame.push_str(&cols.to_string());
        frame.push_str("G┘\x1b[0m");

        let mut out = io::stdout();
        let _ = out.write_all(frame.as_bytes());
        let _ = out.flush();

        let key = kr.read_key(1000);

        if let Some(pm) = prompt_mode.clone() {
            match key {
                Key::Esc => {
                    if pm == PromptKind::Search {
                        search.clear();
                    }
                    prompt_mode = None;
                    prompt_buf.clear();
                }
                Key::Enter => {
                    let raw = prompt_buf.trim().to_string();
                    match pm {
                        PromptKind::Search => {
                            search = raw;
                            pl_sel = 0;
                            pl_scroll = 0;
                            toast = if search.is_empty() {
                                "Filter cleared".into()
                            } else {
                                format!("Filtered by '{search}'")
                            };
                        }
                        PromptKind::BlockTitle => {
                            if !raw.is_empty() {
                                toast = send_command(&format!("block-title {raw}"))
                                    .unwrap_or_else(|e| e)
                                    .trim()
                                    .to_string();
                            }
                        }
                        PromptKind::VideoCfps(idx) => {
                            if raw.is_empty() || raw.eq_ignore_ascii_case("default") {
                                toast = send_command(&format!("video-cfps {idx} default"))
                                    .unwrap_or_else(|e| e)
                                    .trim()
                                    .to_string();
                            } else if let Ok(v) = raw.parse::<f64>()
                                && (0.0..=120.0).contains(&v)
                            {
                                toast = send_command(&format!("video-cfps {idx} {v:.0}"))
                                    .unwrap_or_else(|e| e)
                                    .trim()
                                    .to_string();
                            } else {
                                let _ = send_command(&format!("video-cfps {idx} default"));
                                toast = format!("Invalid input '{raw}' — reset to global default ({g_cfps})");
                            }
                        }
                        PromptKind::NumericSetting(idx) => {
                            let it = &SETTINGS[idx];
                            match it.num {
                                NumKind::Fps { min, max, default } => {
                                    if raw.is_empty() {
                                        let _ = send_command(&format!("set {} {default}", it.key));
                                        toast = format!("Reset {} to default ({default})", it.label);
                                    } else if let Ok(v) = raw.parse::<f64>()
                                        && v >= min as f64
                                        && v <= max as f64
                                    {
                                        toast = send_command(&format!("set {} {v:.0}", it.key))
                                            .unwrap_or_else(|e| e)
                                            .trim()
                                            .to_string();
                                    } else {
                                        let _ = send_command(&format!("set {} {default}", it.key));
                                        toast = format!("Invalid input '{raw}' — reset to default ({default})");
                                    }
                                }
                                NumKind::Speed => {
                                    if let Ok(v) = raw.parse::<f64>()
                                        && (0.25..=4.0).contains(&v)
                                    {
                                        toast = send_command(&format!("set speed {v:.2}"))
                                            .unwrap_or_else(|e| e)
                                            .trim()
                                            .to_string();
                                    } else {
                                        let _ = send_command("set speed 1.00");
                                        toast = format!("Invalid input '{raw}' — reset to default (1.00x)");
                                    }
                                }
                                NumKind::Slideshow => {
                                    if let Ok(v) = raw.parse::<u64>() {
                                        toast = send_command(&format!("set slideshow {v}"))
                                            .unwrap_or_else(|e| e)
                                            .trim()
                                            .to_string();
                                    } else {
                                        let _ = send_command("set slideshow 300");
                                        toast = format!("Invalid input '{raw}' — reset to default (300s)");
                                    }
                                }
                                NumKind::TransMs => {
                                    if let Ok(v) = raw.parse::<u32>() && v <= 3000 {
                                        toast = send_command(&format!("set transition_ms {v}"))
                                            .unwrap_or_else(|e| e)
                                            .trim()
                                            .to_string();
                                    } else {
                                        let _ = send_command("set transition_ms 600");
                                        toast = format!("Invalid input '{raw}' — reset to default (600ms)");
                                    }
                                }
                                _ => {}
                            }
                        }
                        PromptKind::ColorValue(idx) => {
                            let (ch, lo, hi, def) = match idx {
                                0 => ("b", -1.0f64, 1.0f64, 0.0f64),
                                1 => ("c", 0.0, 2.0, 1.0),
                                2 => ("s", 0.0, 2.0, 1.0),
                                _ => ("h", -1.0, 1.0, 0.0),
                            };
                            if let Ok(v) = raw.parse::<f64>()
                                && v >= lo
                                && v <= hi
                            {
                                toast = send_command(&format!("color {ch} {v:.2}"))
                                    .unwrap_or_else(|e| e)
                                    .trim()
                                    .to_string();
                            } else {
                                let _ = send_command(&format!("color {ch} {def:.2}"));
                                toast = format!("Invalid input '{raw}' — reset to default ({def:.2})");
                            }
                        }
                        PromptKind::DirPath => {
                            if !raw.is_empty() {
                                let (close, resp) = apply_folder_choice(&raw, dstate);
                                if close {
                                    browser = None;
                                    pl_sel = 0;
                                    pl_scroll = 0;
                                }
                                toast = resp;
                            }
                        }
                    }
                    prompt_mode = None;
                    prompt_buf.clear();
                }
                Key::Backspace => {
                    prompt_buf.pop();
                }
                Key::Char(c) => prompt_buf.push(c),
                _ => {}
            }
            continue;
        }

        // Folder browser keys
        if let Some(ref mut fb) = browser {
            match key {
                Key::Esc | Key::Char('q') => {
                    browser = None;
                }
                Key::Up | Key::Char('k') => fb.sel = fb.sel.saturating_sub(1),
                Key::Down | Key::Char('j') if !fb.entries.is_empty() => {
                    fb.sel = (fb.sel + 1).min(fb.entries.len() - 1)
                }
                Key::Enter => {
                    if let Some((_, p, _)) = fb.entries.get(fb.sel) {
                        fb.cwd = p.clone();
                        fb.sel = 0;
                        fb.refresh();
                    }
                }
                Key::Char('u') | Key::Char('s') | Key::Char(' ') => {
                    let chosen = fb.cwd.display().to_string();
                    let (close, resp) = apply_folder_choice(&chosen, dstate);
                    if close {
                        browser = None;
                        pl_sel = 0;
                        pl_scroll = 0;
                    }
                    toast = resp;
                }
                Key::Char('/') => {
                    prompt_mode = Some(PromptKind::DirPath);
                    prompt_buf = fb.cwd.display().to_string();
                }
                _ => {}
            }
            continue;
        }

        // Always allow tab switching & folder picking regardless of daemon state
        match key {
            Key::Char('1') => { tab = Tab::Playlist; continue; }
            Key::Char('2') => { tab = Tab::Windows; continue; }
            Key::Char('3') => { tab = Tab::Settings; continue; }
            Key::Char('4') => { tab = Tab::Color; continue; }
            Key::Tab => {
                tab = match tab {
                    Tab::Playlist => Tab::Windows,
                    Tab::Windows => Tab::Settings,
                    Tab::Settings => Tab::Color,
                    Tab::Color => Tab::Playlist,
                };
                continue;
            }
            Key::Char('d') | Key::Char('D') => {
                let start = if !wp_dir.is_empty() {
                    PathBuf::from(wp_dir)
                } else {
                    crate::config::load_config().wallpaper_dir
                };
                browser = Some(FolderBrowser::open(&start));
                continue;
            }
            _ => {}
        }

        // When daemon is stopped or busy starting, handle remaining keys cleanly
        if dstate == DaemonState::Stopped {
            match key {
                Key::Eof | Key::Char('q') | Key::Char('Q') | Key::Esc => break,
                Key::Char('s') | Key::Char('S') | Key::Enter | Key::Char(' ') => {
                    toast = start_daemon_and_wait();
                }
                Key::None => {}
                _ => {
                    toast = "Daemon stopped — 1-4 tabs, d/D folder picker, s/S start, q quit".into();
                }
            }
            continue;
        }
        if dstate == DaemonState::Busy {
            match key {
                Key::Eof | Key::Char('q') | Key::Esc => break,
                Key::Char('K') | Key::Char('Q') => {
                    let _ = Command::new("systemctl")
                        .args(["--user", "stop", "va-wall.service"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    if matches!(key, Key::Char('Q')) {
                        break;
                    }
                    toast = "Stopped background daemon — press s/S to start it again".into();
                }
                Key::None => {}
                _ => {
                    toast = "va-wall starting… 1-4 tabs, d/D pick folder, K stop, q quit".into();
                }
            }
            continue;
        }

        // Global & tab keys
        match key {
            Key::Eof | Key::Char('q') => break,
            Key::Char('Q') => {
                let _ = Command::new("systemctl")
                    .args(["--user", "stop", "va-wall.service"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = send_command("quit");
                break;
            }
            Key::Char('K') => {
                let _ = Command::new("systemctl")
                    .args(["--user", "stop", "va-wall.service"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = send_command("quit");
                toast = "Stopped background daemon — press s/S to start it again".into();
            }
            Key::Char(' ') => {
                toast = send_command("toggle").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('n') => {
                toast = send_command("next").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('p') => {
                toast = send_command("prev").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('S') => {
                if dstate == DaemonState::WaitingForDir {
                    toast = send_command("reload").unwrap_or_else(|e| e).trim().to_string();
                } else if reason == "manual pause" {
                    toast = send_command("resume").unwrap_or_else(|e| e).trim().to_string();
                } else {
                    toast = "va-wall is already running in background".into();
                }
            }
            Key::Char('s') => {
                if dstate == DaemonState::WaitingForDir {
                    toast = send_command("reload").unwrap_or_else(|e| e).trim().to_string();
                } else {
                    toast = send_command("shuffle").unwrap_or_else(|e| e).trim().to_string();
                }
            }
            Key::Char('l') if tab == Tab::Playlist => {
                toast = send_command("loop").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('*') | Key::Char('f') if tab == Tab::Playlist => {
                toast = send_command("fav").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('o') if tab == Tab::Playlist => {
                toast = send_command("fav-only").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Char('X') if tab == Tab::Playlist => {
                show_excluded = !show_excluded;
                pl_sel = 0;
                pl_scroll = 0;
                toast = if show_excluded {
                    format!("Showing excluded videos ({excl_count}) — press x/Enter to restore")
                } else {
                    "Showing active playlist".into()
                };
            }
            Key::Char('x') if tab == Tab::Playlist => {
                if let Some((num, _, _, _)) = pl_rows.get(pl_sel) {
                    let cmd = if show_excluded {
                        format!("include {num}")
                    } else {
                        format!("exclude {num}")
                    };
                    toast = send_command(&cmd).unwrap_or_else(|e| e).trim().to_string();
                }
            }
            Key::Char('c') if tab == Tab::Playlist && !show_excluded => {
                if let Some((num, _, _, _)) = pl_rows.get(pl_sel) {
                    prompt_mode = Some(PromptKind::VideoCfps(*num));
                    prompt_buf = cfps_map.get(num).cloned().unwrap_or_default();
                }
            }
            Key::Char('r') => {
                toast = send_command("reload").unwrap_or_else(|e| e).trim().to_string();
            }
            Key::Esc if tab == Tab::Playlist && !search.is_empty() => {
                search.clear();
                pl_sel = 0;
                toast = "Filter cleared".into();
            }
            Key::Char('/') if tab == Tab::Playlist => {
                prompt_mode = Some(PromptKind::Search);
                prompt_buf = search.clone();
            }
            Key::Up | Key::Char('k') => match tab {
                Tab::Playlist => pl_sel = pl_sel.saturating_sub(1),
                Tab::Windows => win_sel = win_sel.saturating_sub(1),
                Tab::Settings => set_sel = set_sel.saturating_sub(1),
                Tab::Color => col_sel = col_sel.saturating_sub(1),
            },
            Key::Down | Key::Char('j') => match tab {
                Tab::Playlist if !pl_rows.is_empty() => {
                    pl_sel = (pl_sel + 1).min(pl_rows.len() - 1)
                }
                Tab::Windows if !win_rows.is_empty() => {
                    win_sel = (win_sel + 1).min(win_rows.len() - 1)
                }
                Tab::Settings => set_sel = (set_sel + 1).min(SETTINGS.len() - 1),
                Tab::Color => col_sel = (col_sel + 1).min(3),
                _ => {}
            },
            Key::Char('e') if tab == Tab::Settings => {
                let it = &SETTINGS[set_sel];
                if it.num == NumKind::Dir {
                    browser = Some(FolderBrowser::open(Path::new(wp_dir)));
                } else if it.num != NumKind::None {
                    prompt_mode = Some(PromptKind::NumericSetting(set_sel));
                    prompt_buf.clear();
                }
            }
            Key::Char('e') if tab == Tab::Color => {
                prompt_mode = Some(PromptKind::ColorValue(col_sel));
                prompt_buf.clear();
            }
            Key::Char(ch)
                if tab == Tab::Settings
                    && SETTINGS[set_sel].num != NumKind::None
                    && SETTINGS[set_sel].num != NumKind::Dir
                    && (ch.is_ascii_digit() || ch == '.') =>
            {
                prompt_mode = Some(PromptKind::NumericSetting(set_sel));
                prompt_buf = ch.to_string();
            }
            Key::Char(ch)
                if tab == Tab::Color && (ch.is_ascii_digit() || ch == '.' || ch == '-') =>
            {
                prompt_mode = Some(PromptKind::ColorValue(col_sel));
                prompt_buf = ch.to_string();
            }
            Key::Enter => match tab {
                Tab::Playlist => {
                    if let Some((num, _, _, _)) = pl_rows.get(pl_sel) {
                        let cmd = if show_excluded {
                            format!("include {num}")
                        } else {
                            format!("jump {num}")
                        };
                        toast = send_command(&cmd)
                            .unwrap_or_else(|e| e)
                            .trim()
                            .to_string();
                    }
                }
                Tab::Settings => {
                    let item = &SETTINGS[set_sel];
                    if item.num == NumKind::Dir {
                        browser = Some(FolderBrowser::open(Path::new(wp_dir)));
                    } else if item.num != NumKind::None {
                        prompt_mode = Some(PromptKind::NumericSetting(set_sel));
                        prompt_buf.clear();
                    } else {
                        let cur = kv.get(item.key).map(String::as_str).unwrap_or(item.options[0]);
                        let next = cycle_option(item.options, cur, 1);
                        toast = send_command(&format!("set {} {next}", item.key))
                            .unwrap_or_else(|e| e)
                            .trim()
                            .to_string();
                    }
                }
                Tab::Color => {
                    prompt_mode = Some(PromptKind::ColorValue(col_sel));
                    prompt_buf.clear();
                }
                _ => {}
            },
            Key::Left | Key::Char('h') => match tab {
                Tab::Settings => {
                    let item = &SETTINGS[set_sel];
                    if !item.options.is_empty() {
                        let cur = kv.get(item.key).map(String::as_str).unwrap_or(item.options[0]);
                        let next = cycle_option(item.options, cur, -1);
                        toast = send_command(&format!("set {} {next}", item.key))
                            .unwrap_or_else(|e| e)
                            .trim()
                            .to_string();
                    }
                }
                Tab::Color => {
                    let (ch, key, lo, hi) = match col_sel {
                        0 => ("b", "brightness", -1.0f64, 1.0f64),
                        1 => ("c", "contrast", 0.0, 2.0),
                        2 => ("s", "saturation", 0.0, 2.0),
                        _ => ("h", "hue", -1.0, 1.0),
                    };
                    let cur = kv
                        .get(key)
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(if ch == "b" || ch == "h" { 0.0 } else { 1.0 });
                    let nv = (cur - 0.05).clamp(lo, hi);
                    toast = send_command(&format!("color {ch} {nv:.2}"))
                        .unwrap_or_else(|e| e)
                        .trim()
                        .to_string();
                }
                _ => {}
            },
            Key::Right | Key::Char('l') => match tab {
                Tab::Settings => {
                    let item = &SETTINGS[set_sel];
                    if !item.options.is_empty() {
                        let cur = kv.get(item.key).map(String::as_str).unwrap_or(item.options[0]);
                        let next = cycle_option(item.options, cur, 1);
                        toast = send_command(&format!("set {} {next}", item.key))
                            .unwrap_or_else(|e| e)
                            .trim()
                            .to_string();
                    }
                }
                Tab::Color => {
                    let (ch, key, lo, hi) = match col_sel {
                        0 => ("b", "brightness", -1.0f64, 1.0f64),
                        1 => ("c", "contrast", 0.0, 2.0),
                        2 => ("s", "saturation", 0.0, 2.0),
                        _ => ("h", "hue", -1.0, 1.0),
                    };
                    let cur = kv
                        .get(key)
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(if ch == "b" || ch == "h" { 0.0 } else { 1.0 });
                    let nv = (cur + 0.05).clamp(lo, hi);
                    toast = send_command(&format!("color {ch} {nv:.2}"))
                        .unwrap_or_else(|e| e)
                        .trim()
                        .to_string();
                }
                _ => {}
            },
            Key::Char('a') if tab == Tab::Windows => {
                if let Some(w) = win_rows.get(win_sel)
                    && !w.class.is_empty()
                {
                    toast = send_command(&format!("allow {}", w.class))
                        .unwrap_or_else(|e| e)
                        .trim()
                        .to_string();
                }
            }
            Key::Char('b') if tab == Tab::Windows => {
                if let Some(w) = win_rows.get(win_sel)
                    && !w.class.is_empty()
                {
                    toast = send_command(&format!("block {}", w.class))
                        .unwrap_or_else(|e| e)
                        .trim()
                        .to_string();
                }
            }
            Key::Char('t') if tab == Tab::Windows => {
                prompt_mode = Some(PromptKind::BlockTitle);
                prompt_buf.clear();
            }
            Key::Char('R') if tab == Tab::Color => {
                toast = send_command("color reset")
                    .unwrap_or_else(|e| e)
                    .trim()
                    .to_string();
            }
            _ => {}
        }
    }
    0
}
