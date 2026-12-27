use crate::config::{AppConfig, MixedPolicy, UnknownPolicy, WindowRules};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum VisibilityState {
    Full { fps_cap: f64, reason: String }, // fps_cap == 0 => native
    Translucent { fps: f64, reason: String },
    Opaque { fps: f64, reason: String },
    Paused { reason: String },
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub class: String,
    pub title: String,
    pub fullscreen: u32,
    pub classification: &'static str, // "translucent" | "opaque"
    pub why: String,
}

pub fn hyprland_socket_path() -> Option<PathBuf> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if sig.is_empty() {
        return None;
    }
    if let Ok(xdg) = env::var("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(xdg).join("hypr").join(&sig).join(".socket.sock");
        if p.exists() {
            return Some(p);
        }
    }
    let p = PathBuf::from("/tmp/hypr").join(&sig).join(".socket.sock");
    if p.exists() {
        return Some(p);
    }
    None
}

fn hypr_query(sock: &Path, cmd: &str) -> Option<String> {
    let mut stream = UnixStream::connect(sock).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(40)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(40)));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out)
}

pub fn is_hyprlock_running() -> bool {
    let Ok(rd) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm"))
            && comm.trim() == "hyprlock"
        {
            return true;
        }
    }
    false
}

pub fn is_on_battery() -> bool {
    let Ok(rd) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    let mut saw_mains = false;
    for entry in rd.flatten() {
        let p = entry.path();
        if let Ok(t) = fs::read_to_string(p.join("type"))
            && t.trim() == "Mains"
            && let Ok(online) = fs::read_to_string(p.join("online"))
        {
            saw_mains = true;
            if online.trim() == "1" {
                return false;
            }
        }
    }
    saw_mains
}

fn split_json_objects(arr: &str) -> Vec<&str> {
    let mut objs = Vec::new();
    let bytes = arr.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut start: Option<usize> = None;

    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0
                    && let Some(s) = start.take()
                {
                    objs.push(&arr[s..=i]);
                }
            }
            _ => {}
        }
    }
    objs
}

fn find_key_value<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\":");
    let bytes = obj.as_bytes();
    let mut in_str = false;
    let mut esc = false;
    let mut depth = 0i32;
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
            }
            b'"' if depth == 1 => {
                if obj[i..].starts_with(&needle) {
                    return Some(obj[i + needle.len()..].trim_start());
                }
                in_str = true;
                i += 1;
            }
            b'"' => {
                in_str = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn parse_hex4(chars: &mut std::str::Chars<'_>) -> Option<u16> {
    let mut v = 0u16;
    for _ in 0..4 {
        let d = chars.next()?.to_digit(16)? as u16;
        v = (v << 4) | d;
    }
    Some(v)
}

fn json_string_val(tail: &str) -> Option<String> {
    let rest = tail.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    if let Some(u1) = parse_hex4(&mut chars) {
                        if (0xD800..=0xDBFF).contains(&u1) {
                            let mut look = chars.clone();
                            if look.next() == Some('\\')
                                && look.next() == Some('u')
                                && let Some(u2) = parse_hex4(&mut look)
                                && (0xDC00..=0xDFFF).contains(&u2)
                            {
                                chars = look;
                                let cp = 0x10000
                                    + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            }
                        } else if let Some(ch) = char::from_u32(u1 as u32) {
                            out.push(ch);
                        }
                    }
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    Some(out)
}

fn json_get_string(obj: &str, key: &str) -> Option<String> {
    find_key_value(obj, key).and_then(json_string_val)
}

fn json_get_bool(obj: &str, key: &str) -> Option<bool> {
    let tail = find_key_value(obj, key)?;
    if tail.starts_with("true") {
        Some(true)
    } else if tail.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_get_i64(obj: &str, key: &str) -> Option<i64> {
    let tail = find_key_value(obj, key)?;
    let num: String = tail
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    num.parse::<i64>().ok()
}

fn json_get_size_area(obj: &str) -> u64 {
    let Some(tail) = find_key_value(obj, "size") else {
        return 0;
    };
    let Some(rest) = tail.strip_prefix('[') else {
        return 0;
    };
    let Some(end) = rest.find(']') else {
        return 0;
    };
    let mut nums = rest[..end].split(',').filter_map(|s| s.trim().parse::<u64>().ok());
    let w = nums.next().unwrap_or(0);
    let h = nums.next().unwrap_or(0);
    w.saturating_mul(h)
}

fn json_get_workspace_id(obj: &str) -> Option<i64> {
    let tail = find_key_value(obj, "workspace")?;
    let end = tail.find('}')?;
    json_get_i64(&tail[..=end], "id")
}

fn classify_window(
    class: &str,
    initial_class: &str,
    title: &str,
    fullscreen: u32,
    rules: &WindowRules,
) -> (&'static str, String) {
    if fullscreen >= 1 {
        return ("opaque", "fullscreen/maximized".into());
    }
    let cl = class.to_ascii_lowercase();
    let icl = initial_class.to_ascii_lowercase();
    let tl = title.to_ascii_lowercase();

    for pat in &rules.opaque_titles {
        if !pat.is_empty() && tl.contains(pat.as_str()) {
            return ("opaque", format!("title match '{pat}'"));
        }
    }
    for pat in &rules.opaque_classes {
        if !pat.is_empty() && (cl == *pat || icl == *pat) {
            return ("opaque", format!("opaque class '{pat}'"));
        }
    }
    for pat in &rules.translucent_titles {
        if !pat.is_empty() && tl.contains(pat.as_str()) {
            return ("translucent", format!("title match '{pat}'"));
        }
    }
    for pat in &rules.translucent_classes {
        if !pat.is_empty() && (cl == *pat || icl == *pat) {
            return ("translucent", format!("translucent class '{pat}'"));
        }
    }
    match rules.unknown_policy {
        UnknownPolicy::Opaque => ("opaque", "unlisted app (default opaque)".into()),
        UnknownPolicy::Translucent => ("translucent", "unlisted app (default translucent)".into()),
    }
}

pub fn evaluate_workspace(
    sock: &Path,
    rules: &WindowRules,
    cfg: &AppConfig,
    covered_fps_override: Option<f64>,
) -> (VisibilityState, Vec<WindowInfo>) {
    let Some(ws_json) = hypr_query(sock, "j/activeworkspace") else {
        return (
            VisibilityState::Full {
                fps_cap: cfg.blank_fps,
                reason: "hypr ipc unavailable".into(),
            },
            Vec::new(),
        );
    };

    let active_ws_id = json_get_i64(&ws_json, "id").unwrap_or(-9999);
    let has_fs = json_get_bool(&ws_json, "hasfullscreen").unwrap_or(false);

    let clients_json = hypr_query(sock, "j/clients").unwrap_or_default();
    let mut active_windows = Vec::new();
    let mut first_opaque: Option<String> = None;
    let mut first_translucent: Option<String> = None;
    let mut opaque_area: u64 = 0;
    let mut trans_area: u64 = 0;

    for obj in split_json_objects(&clients_json) {
        let Some(ws_id) = json_get_workspace_id(obj) else {
            continue;
        };
        if ws_id != active_ws_id {
            continue;
        }
        let mapped = json_get_bool(obj, "mapped").unwrap_or(true);
        let hidden = json_get_bool(obj, "hidden").unwrap_or(false);
        if !mapped || hidden {
            continue;
        }
        let class = json_get_string(obj, "class").unwrap_or_default();
        let initial_class = json_get_string(obj, "initialClass").unwrap_or_default();
        let title = json_get_string(obj, "title").unwrap_or_default();
        let fullscreen = json_get_i64(obj, "fullscreen").unwrap_or(0).max(0) as u32;
        let area = json_get_size_area(obj);

        let (classification, why) =
            classify_window(&class, &initial_class, &title, fullscreen, rules);

        if classification == "opaque" {
            opaque_area = opaque_area.saturating_add(area);
            if first_opaque.is_none() {
                let label = if !class.is_empty() {
                    if why.starts_with("title match") {
                        format!("{class} ({title})")
                    } else {
                        class.clone()
                    }
                } else {
                    title.clone()
                };
                first_opaque = Some(label);
            }
        } else {
            trans_area = trans_area.saturating_add(area);
            if first_translucent.is_none() {
                first_translucent = Some(class.clone());
            }
        }

        active_windows.push(WindowInfo {
            class,
            title,
            fullscreen,
            classification,
            why,
        });
    }

    let state = if has_fs {
        VisibilityState::Paused {
            reason: "fullscreen".into(),
        }
    } else if active_windows.is_empty() {
        VisibilityState::Full {
            fps_cap: cfg.blank_fps,
            reason: "blank workspace".into(),
        }
    } else {
        let treat_opaque = match cfg.mixed_policy {
            MixedPolicy::AnyOpaque => first_opaque.is_some(),
            MixedPolicy::Majority => {
                first_opaque.is_some() && opaque_area >= trans_area
            }
        };
        if treat_opaque {
            VisibilityState::Opaque {
                fps: cfg.opaque_fps,
                reason: format!(
                    "opaque: {}",
                    first_opaque.unwrap_or_else(|| "window".into())
                ),
            }
        } else {
            VisibilityState::Translucent {
                fps: covered_fps_override.unwrap_or(cfg.covered_fps),
                reason: format!(
                    "translucent: {}",
                    first_translucent.unwrap_or_else(|| "window".into())
                ),
            }
        }
    };

    (state, active_windows)
}
