use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum LoopMode {
    All,
    One,
}

impl LoopMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LoopMode::All => "all",
            LoopMode::One => "one",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "playlist" => Some(LoopMode::All),
            "one" | "single" => Some(LoopMode::One),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum UnknownPolicy {
    Opaque,
    Translucent,
}

impl UnknownPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            UnknownPolicy::Opaque => "opaque",
            UnknownPolicy::Translucent => "translucent",
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum MixedPolicy {
    AnyOpaque,
    Majority,
}

impl MixedPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            MixedPolicy::AnyOpaque => "any_opaque",
            MixedPolicy::Majority => "majority",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "any_opaque" | "any" => Some(MixedPolicy::AnyOpaque),
            "majority" | "area" => Some(MixedPolicy::Majority),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PaceMode {
    Drop,
    Slow,
}

impl PaceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PaceMode::Drop => "drop",
            PaceMode::Slow => "slow",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "drop" | "skip" => Some(PaceMode::Drop),
            "slow" => Some(PaceMode::Slow),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum BatteryMode {
    Rules,
    Cap24,
    Pause,
}

impl BatteryMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BatteryMode::Rules => "rules",
            BatteryMode::Cap24 => "cap_24",
            BatteryMode::Pause => "pause",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rules" | "ignore" | "off" => Some(BatteryMode::Rules),
            "cap_24" | "cap24" | "24" => Some(BatteryMode::Cap24),
            "pause" | "0" => Some(BatteryMode::Pause),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum TransitionMode {
    None,
    Crossfade,
    Fade,
    FadeIn,
    WipeLeft,
    WipeRight,
    Random,
}

impl TransitionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            TransitionMode::None => "none",
            TransitionMode::Crossfade => "crossfade",
            TransitionMode::Fade => "fade",
            TransitionMode::FadeIn => "fade-in",
            TransitionMode::WipeLeft => "wipe-left",
            TransitionMode::WipeRight => "wipe-right",
            TransitionMode::Random => "random",
        }
    }
    pub fn as_i32(self) -> i32 {
        match self {
            TransitionMode::None => 0,
            TransitionMode::Crossfade => 1,
            TransitionMode::Fade => 2,
            TransitionMode::FadeIn => 3,
            TransitionMode::WipeLeft => 4,
            TransitionMode::WipeRight => 5,
            TransitionMode::Random => 1, // resolved dynamically at switch time
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(TransitionMode::None),
            "crossfade" | "cross" => Some(TransitionMode::Crossfade),
            "fade" | "fade-black" => Some(TransitionMode::Fade),
            "fade-in" | "fadein" => Some(TransitionMode::FadeIn),
            "wipe-left" | "wipeleft" => Some(TransitionMode::WipeLeft),
            "wipe-right" | "wiperight" => Some(TransitionMode::WipeRight),
            "random" | "rand" => Some(TransitionMode::Random),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ThemeMode {
    Keep,
    Auto,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::Keep => "keep",
            ThemeMode::Auto => "auto",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "keep" | "fixed" => Some(ThemeMode::Keep),
            "auto" | "smart" => Some(ThemeMode::Auto),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub wallpaper_dir: PathBuf,
    pub output: String,
    pub fit_mode: i32,   // 0=cover, 1=fit, 2=stretch
    pub scale_mode: i32, // 0=fast, 1=default(VeBox/SFC), 2=hq
    pub slideshow_secs: u64,
    pub blank_fps: f64,   // 0 = native video fps
    pub covered_fps: f64, // default 24
    pub opaque_fps: f64,  // default 0 (paused)
    pub mixed_policy: MixedPolicy,
    pub pace_mode: PaceMode,
    pub battery_mode: BatteryMode,
    pub lock_pause: bool,
    pub notifications: bool,
    pub caelestia_actions: bool,
    pub transition: TransitionMode,
    pub transition_ms: u32,
    pub dynamic_theme: bool,
    pub theme_mode: ThemeMode,
    pub playlist_paused: bool,
    pub shuffle: bool,
    pub loop_mode: LoopMode,
    pub fav_only: bool,
    pub speed: f64,
    pub brightness: f32, // -1.0 .. 1.0 (default 0.0)
    pub contrast: f32,   //  0.0 .. 2.0 (default 1.0)
    pub saturation: f32, //  0.0 .. 2.0 (default 1.0)
    pub hue: f32,        // -1.0 .. 1.0 (default 0.0)
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            wallpaper_dir: expand_tilde("~/backgrounds/wallpaper"),
            output: "eDP-1".into(),
            fit_mode: 0,
            scale_mode: 1, // VA_FILTER_SCALING_DEFAULT = VeBox/SFC (0% 3D)
            slideshow_secs: 300,
            blank_fps: 0.0,   // 0 = native video fps
            covered_fps: 24.0,
            opaque_fps: 0.0,  // 0 = paused
            mixed_policy: MixedPolicy::AnyOpaque,
            pace_mode: PaceMode::Drop,
            battery_mode: BatteryMode::Rules,
            lock_pause: true,
            notifications: true,
            caelestia_actions: true,
            transition: TransitionMode::Crossfade,
            transition_ms: 600,
            dynamic_theme: true,
            theme_mode: ThemeMode::Keep,
            playlist_paused: false,
            shuffle: false,
            loop_mode: LoopMode::All,
            fav_only: false,
            speed: 1.0,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            hue: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowRules {
    pub translucent_classes: Vec<String>,
    pub opaque_classes: Vec<String>,
    pub opaque_titles: Vec<String>,
    pub translucent_titles: Vec<String>,
    pub unknown_policy: UnknownPolicy,
}

impl Default for WindowRules {
    fn default() -> Self {
        let v = |items: &[&str]| items.iter().map(|s| s.to_string()).collect();
        Self {
            translucent_classes: v(&[
                "foot",
                "alacritty",
                "kitty",
                "ghostty",
                "wezterm",
                "org.wezfurlong.wezterm",
            ]),
            opaque_classes: v(&[
                "zen",
                "zen-browser",
                "firefox",
                "brave-browser",
                "chromium",
                "google-chrome",
                "ytm-rs",
                "code",
                "codium",
                "libreoffice",
                "discord",
                "mpv",
                "vlc",
                "obsidian",
                "telegram",
                "org.telegram.desktop",
            ]),
            opaque_titles: v(&["btop", "nvtop", "htop"]),
            translucent_titles: v(&["va-wall"]),
            unknown_policy: UnknownPolicy::Opaque,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PersistState {
    pub current_path: Option<PathBuf>,
    pub favorites: HashSet<PathBuf>,
    pub excluded: HashSet<PathBuf>,
    pub video_covered_fps: HashMap<PathBuf, f64>,
}

pub fn expand_tilde(s: &str) -> PathBuf {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("~/")
        && let Ok(home) = env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if t == "~"
        && let Ok(home) = env::var("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(t)
}

pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("va-wall");
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/va-wall")
}

pub fn state_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("va-wall");
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/state/va-wall")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.conf")
}

pub fn rules_path() -> PathBuf {
    config_dir().join("rules.conf")
}

pub fn state_path() -> PathBuf {
    state_dir().join("state")
}

pub fn fit_str(mode: i32) -> &'static str {
    match mode {
        1 => "fit",
        2 => "stretch",
        _ => "cover",
    }
}

pub fn parse_fit(s: &str) -> Option<i32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "cover" | "fill" => Some(0),
        "fit" | "contain" => Some(1),
        "stretch" => Some(2),
        _ => None,
    }
}

pub fn scale_str(mode: i32) -> &'static str {
    match mode {
        0 => "fast",
        2 => "hq",
        _ => "default",
    }
}

pub fn parse_scale(s: &str) -> Option<i32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "fast" => Some(0),
        "default" | "vebox" | "sfc" => Some(1),
        "hq" => Some(2),
        _ => None,
    }
}

fn split_list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub fn load_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    let Ok(txt) = fs::read_to_string(config_path()) else {
        return cfg;
    };
    for raw in txt.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "wallpaper_dir" if !v.is_empty() => cfg.wallpaper_dir = PathBuf::from(v),
            "output" => cfg.output = v.to_string(),
            "fit" => {
                if let Some(m) = parse_fit(v) {
                    cfg.fit_mode = m;
                }
            }
            "scale" => {
                if let Some(m) = parse_scale(v) {
                    cfg.scale_mode = m;
                }
            }
            "slideshow_secs" => {
                if let Ok(n) = v.parse::<u64>() {
                    cfg.slideshow_secs = n;
                }
            }
            "blank_fps" => {
                if let Ok(n) = v.parse::<f64>()
                    && n >= 0.0
                {
                    cfg.blank_fps = n;
                }
            }
            "covered_fps" => {
                if let Ok(n) = v.parse::<f64>()
                    && n >= 0.0
                {
                    cfg.covered_fps = n;
                }
            }
            "opaque_fps" => {
                if let Ok(n) = v.parse::<f64>()
                    && n >= 0.0
                {
                    cfg.opaque_fps = n;
                }
            }
            "mixed_policy" => {
                if let Some(m) = MixedPolicy::parse(v) {
                    cfg.mixed_policy = m;
                }
            }
            "pace_mode" => {
                if let Some(m) = PaceMode::parse(v) {
                    cfg.pace_mode = m;
                }
            }
            "battery_mode" => {
                if let Some(m) = BatteryMode::parse(v) {
                    cfg.battery_mode = m;
                }
            }
            "lock_pause" => {
                if let Some(b) = parse_bool(v) {
                    cfg.lock_pause = b;
                }
            }
            "notifications" => {
                if let Some(b) = parse_bool(v) {
                    cfg.notifications = b;
                }
            }
            "caelestia_actions" => {
                if let Some(b) = parse_bool(v) {
                    cfg.caelestia_actions = b;
                }
            }
            "transition" => {
                if let Some(m) = TransitionMode::parse(v) {
                    cfg.transition = m;
                }
            }
            "transition_ms" => {
                if let Ok(n) = v.parse::<u32>() {
                    cfg.transition_ms = n.min(3000);
                }
            }
            "dynamic_theme" => {
                if let Some(b) = parse_bool(v) {
                    cfg.dynamic_theme = b;
                }
            }
            "theme_mode" => {
                if let Some(m) = ThemeMode::parse(v) {
                    cfg.theme_mode = m;
                }
            }
            "playlist_paused" => {
                if let Some(b) = parse_bool(v) {
                    cfg.playlist_paused = b;
                }
            }
            "shuffle" => {
                if let Some(b) = parse_bool(v) {
                    cfg.shuffle = b;
                }
            }
            "loop_mode" => {
                if let Some(m) = LoopMode::parse(v) {
                    cfg.loop_mode = m;
                }
            }
            "fav_only" => {
                if let Some(b) = parse_bool(v) {
                    cfg.fav_only = b;
                }
            }
            "speed" => {
                if let Ok(n) = v.parse::<f64>()
                    && (0.25..=4.0).contains(&n)
                {
                    cfg.speed = n;
                }
            }
            "brightness" => {
                if let Ok(n) = v.parse::<f32>() {
                    cfg.brightness = n.clamp(-1.0, 1.0);
                }
            }
            "contrast" => {
                if let Ok(n) = v.parse::<f32>() {
                    cfg.contrast = n.clamp(0.0, 2.0);
                }
            }
            "saturation" => {
                if let Ok(n) = v.parse::<f32>() {
                    cfg.saturation = n.clamp(0.0, 2.0);
                }
            }
            "hue" => {
                if let Ok(n) = v.parse::<f32>() {
                    cfg.hue = n.clamp(-1.0, 1.0);
                }
            }
            _ => {}
        }
    }
    cfg
}

fn write_atomic(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, body).is_ok() {
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
            let _ = fs::write(path, body);
        }
    }
}

pub fn save_config(cfg: &AppConfig) {
    let body = format!(
        "# va-wall configuration (auto-saved by va-wall cli/ctl)\n\
wallpaper_dir = {}\n\
output = {}\n\
fit = {}\n\
scale = {}\n\
slideshow_secs = {}\n\
blank_fps = {:.0}\n\
covered_fps = {:.0}\n\
opaque_fps = {:.0}\n\
mixed_policy = {}\n\
pace_mode = {}\n\
battery_mode = {}\n\
lock_pause = {}\n\
notifications = {}\n\
caelestia_actions = {}\n\
transition = {}\n\
transition_ms = {}\n\
dynamic_theme = {}\n\
theme_mode = {}\n\
playlist_paused = {}\n\
shuffle = {}\n\
loop_mode = {}\n\
fav_only = {}\n\
speed = {:.2}\n\
brightness = {:.2}\n\
contrast = {:.2}\n\
saturation = {:.2}\n\
hue = {:.2}\n",
        cfg.wallpaper_dir.display(),
        cfg.output,
        fit_str(cfg.fit_mode),
        scale_str(cfg.scale_mode),
        cfg.slideshow_secs,
        cfg.blank_fps,
        cfg.covered_fps,
        cfg.opaque_fps,
        cfg.mixed_policy.as_str(),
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
        cfg.shuffle,
        cfg.loop_mode.as_str(),
        cfg.fav_only,
        cfg.speed,
        cfg.brightness,
        cfg.contrast,
        cfg.saturation,
        cfg.hue
    );
    write_atomic(&config_path(), &body);
}

pub fn load_rules() -> WindowRules {
    let mut rules = WindowRules::default();
    let Ok(txt) = fs::read_to_string(rules_path()) else {
        return rules;
    };
    for raw in txt.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "translucent_classes" => rules.translucent_classes = split_list(v),
            "opaque_classes" => rules.opaque_classes = split_list(v),
            "opaque_titles" => rules.opaque_titles = split_list(v),
            "translucent_titles" => rules.translucent_titles = split_list(v),
            "unknown_policy" => {
                rules.unknown_policy = if v.trim().eq_ignore_ascii_case("translucent") {
                    UnknownPolicy::Translucent
                } else {
                    UnknownPolicy::Opaque
                };
            }
            _ => {}
        }
    }
    rules
}

pub fn save_rules(rules: &WindowRules) {
    let body = format!(
        "# va-wall window visibility rules (case-insensitive)\n\
translucent_classes = {}\n\
opaque_classes = {}\n\
opaque_titles = {}\n\
translucent_titles = {}\n\
unknown_policy = {}\n",
        rules.translucent_classes.join(", "),
        rules.opaque_classes.join(", "),
        rules.opaque_titles.join(", "),
        rules.translucent_titles.join(", "),
        rules.unknown_policy.as_str()
    );
    write_atomic(&rules_path(), &body);
}

pub fn ensure_default_files(cfg: &AppConfig, rules: &WindowRules) {
    if !Path::new(&config_path()).exists() {
        save_config(cfg);
    }
    if !Path::new(&rules_path()).exists() {
        save_rules(rules);
    }
}

pub fn load_state() -> PersistState {
    let mut st = PersistState::default();
    let Ok(txt) = fs::read_to_string(state_path()) else {
        return st;
    };
    for raw in txt.lines() {
        let line = raw.trim();
        if let Some(p) = line.strip_prefix("current=") {
            if !p.is_empty() {
                st.current_path = Some(PathBuf::from(p));
            }
        } else if let Some(p) = line.strip_prefix("fav=") {
            if !p.is_empty() {
                st.favorites.insert(PathBuf::from(p));
            }
        } else if let Some(p) = line.strip_prefix("exclude=") {
            if !p.is_empty() {
                st.excluded.insert(PathBuf::from(p));
            }
        } else if let Some(rest) = line.strip_prefix("cfps=")
            && let Some((fps_s, path_s)) = rest.split_once('|')
            && let Ok(fps) = fps_s.parse::<f64>()
            && fps >= 0.0
            && !path_s.is_empty()
        {
            st.video_covered_fps.insert(PathBuf::from(path_s), fps);
        }
    }
    st
}

pub fn save_state(st: &PersistState) {
    let mut out = String::new();
    if let Some(ref cur) = st.current_path {
        out.push_str(&format!("current={}\n", cur.display()));
    }
    let mut favs: Vec<&PathBuf> = st.favorites.iter().collect();
    favs.sort();
    for f in favs {
        out.push_str(&format!("fav={}\n", f.display()));
    }
    let mut excl: Vec<&PathBuf> = st.excluded.iter().collect();
    excl.sort();
    for e in excl {
        out.push_str(&format!("exclude={}\n", e.display()));
    }
    let mut cfps: Vec<(&PathBuf, &f64)> = st.video_covered_fps.iter().collect();
    cfps.sort_by_key(|(p, _)| *p);
    for (p, fps) in cfps {
        out.push_str(&format!("cfps={fps:.0}|{}\n", p.display()));
    }
    write_atomic(&state_path(), &out);
}
