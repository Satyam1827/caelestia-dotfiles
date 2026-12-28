use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::config::{
    BrowserChoice, ComponentManifest, GpuMode, PersonalFileMode, ProfileDef, UserPreferences,
    WallpaperAction, expand_tilde,
};
use crate::detect::SystemReport;
use crate::executor::{ExecutionSummary, StepEvent, StepEventKind, execute_plan};
use crate::planner::{InstallPlan, build_plan};
use crate::verify::{VerifyReport, verify_installation};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    SystemInfo,
    Profiles,
    Components,
    Preferences,
    PlanReview,
    Executing,
    Complete,
}

impl Screen {
    pub fn index(self) -> usize {
        match self {
            Screen::Welcome => 0,
            Screen::SystemInfo => 1,
            Screen::Profiles => 2,
            Screen::Components => 3,
            Screen::Preferences => 4,
            Screen::PlanReview => 5,
            Screen::Executing => 6,
            Screen::Complete => 7,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Screen::Welcome => "Welcome",
            Screen::SystemInfo => "System",
            Screen::Profiles => "Profile",
            Screen::Components => "Components",
            Screen::Preferences => "Preferences",
            Screen::PlanReview => "Review Plan",
            Screen::Executing => "Installing",
            Screen::Complete => "Summary",
        }
    }
}

pub enum ExecMsg {
    Event(StepEvent),
    Finished(std::result::Result<ExecutionSummary, String>),
}

pub struct App {
    pub screen: Screen,
    pub should_quit: bool,
    pub repo_root: PathBuf,
    pub target_home: PathBuf,
    pub manifest: ComponentManifest,
    pub profiles: Vec<ProfileDef>,
    pub report: SystemReport,
    pub prefs: UserPreferences,
    pub profile_idx: usize,
    pub selected_components: BTreeSet<String>,
    pub comp_idx: usize,
    pub pref_idx: usize,
    pub editing_text: bool,
    pub edit_buf: String,
    pub plan: Option<InstallPlan>,
    pub plan_scroll: usize,
    pub plan_error: Option<String>,
    pub exec_rx: Option<Receiver<ExecMsg>>,
    pub exec_progress: (usize, usize),
    pub exec_current: String,
    pub exec_logs: Vec<(String, String)>, // (tag, text)
    pub exec_summary: Option<ExecutionSummary>,
    pub verify_report: Option<VerifyReport>,
}

pub const PREF_ITEMS: &[&str] = &[
    "GPU Profile",
    "Upgrade Outdated Packages",
    "Skip Bootloader/Kernel Pkgs",
    "Static Wallpapers Mode",
    "Static Wallpaper Path",
    "Live Video Wallpaper Path",
    "Download Starter Videos (~179M)",
    "va-wall Monitor Output",
    "Default Browser",
    "OpenWhispr AppImage Path",
    "Add User to 'input' Group",
    "GeoClue Weather Timer",
    "Git Identity Mode",
    "Git Name",
    "Git Email",
    "Avatar (.face) Mode",
    "Preserve Local Edits",
    "Dry-Run (Simulate Only)",
];

impl App {
    pub fn new(
        repo_root: PathBuf,
        target_home: PathBuf,
        manifest: ComponentManifest,
        profiles: Vec<ProfileDef>,
        report: SystemReport,
        preselect_profile: Option<&str>,
    ) -> Self {
        let mut prefs = UserPreferences::defaults_for(&target_home);
        prefs.skip_bootloader_pkgs = !report.environment.has_grub;
        prefs.wallpaper_action = if report.environment.existing_wallpaper_count > 0 {
            WallpaperAction::Existing
        } else {
            WallpaperAction::Clone
        };
        if let Some(first_out) = report.hardware.connected_outputs.first() {
            prefs.va_wall_output = first_out.clone();
        }
        prefs.openwhispr_appimage = report.environment.existing_openwhispr_appimage.clone();

        let target_pid = preselect_profile.unwrap_or_else(|| report.recommended_profile_id());
        let profile_idx = profiles
            .iter()
            .position(|p| p.id == target_pid)
            .unwrap_or(0);
        let selected_components: BTreeSet<String> = profiles
            .get(profile_idx)
            .map(|p| p.components.iter().cloned().collect())
            .unwrap_or_default();
        if let Some(p) = profiles.get(profile_idx) {
            prefs.upgrade_outdated_packages = p.upgrade_outdated_packages;
        }

        Self {
            screen: Screen::Welcome,
            should_quit: false,
            repo_root,
            target_home,
            manifest,
            profiles,
            report,
            prefs,
            profile_idx,
            selected_components,
            comp_idx: 0,
            pref_idx: 0,
            editing_text: false,
            edit_buf: String::new(),
            plan: None,
            plan_scroll: 0,
            plan_error: None,
            exec_rx: None,
            exec_progress: (0, 1),
            exec_current: String::new(),
            exec_logs: Vec::new(),
            exec_summary: None,
            verify_report: None,
        }
    }

    pub fn current_profile_id(&self) -> String {
        self.profiles
            .get(self.profile_idx)
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "custom".into())
    }

    pub fn select_profile(&mut self, idx: usize) {
        if let Some(p) = self.profiles.get(idx) {
            self.profile_idx = idx;
            self.selected_components = p.components.iter().cloned().collect();
            self.prefs.upgrade_outdated_packages = p.upgrade_outdated_packages;
            self.prefs.skip_bootloader_pkgs = p.skip_bootloader_pkgs || !self.report.environment.has_grub;
        }
    }

    pub fn next_screen(&mut self) {
        match self.screen {
            Screen::Welcome => self.screen = Screen::SystemInfo,
            Screen::SystemInfo => self.screen = Screen::Profiles,
            Screen::Profiles => {
                self.select_profile(self.profile_idx);
                self.screen = Screen::Components;
            }
            Screen::Components => self.screen = Screen::Preferences,
            Screen::Preferences => {
                self.rebuild_plan();
                self.plan_scroll = 0;
                self.screen = Screen::PlanReview;
            }
            Screen::PlanReview => {
                if self.plan.is_some() {
                    self.start_execution();
                    self.screen = Screen::Executing;
                }
            }
            Screen::Executing => {}
            Screen::Complete => self.should_quit = true,
        }
    }

    pub fn prev_screen(&mut self) {
        match self.screen {
            Screen::Welcome => {}
            Screen::SystemInfo => self.screen = Screen::Welcome,
            Screen::Profiles => self.screen = Screen::SystemInfo,
            Screen::Components => self.screen = Screen::Profiles,
            Screen::Preferences => self.screen = Screen::Components,
            Screen::PlanReview => self.screen = Screen::Preferences,
            Screen::Executing | Screen::Complete => {}
        }
    }

    pub fn toggle_current_component(&mut self) {
        if let Some(c) = self.manifest.components.get(self.comp_idx) {
            if c.required {
                return;
            }
            if !self.selected_components.remove(&c.id) {
                self.selected_components.insert(c.id.clone());
            }
        }
    }

    pub fn pref_value_display(&self, idx: usize) -> String {
        match idx {
            0 => self.report.effective_gpu_mode(self.prefs.gpu_mode).as_str().to_string(),
            1 => bool_label(self.prefs.upgrade_outdated_packages),
            2 => bool_label(self.prefs.skip_bootloader_pkgs),
            3 => self.prefs.wallpaper_action.as_str().to_string(),
            4 => self.prefs.wallpaper_dir.display().to_string(),
            5 => self.prefs.live_wallpaper_dir.display().to_string(),
            6 => {
                let n = crate::detect::environment::count_media_files(&self.prefs.live_wallpaper_dir, false);
                if n > 0 {
                    format!("skip ({n} video(s) present)")
                } else {
                    bool_label(self.prefs.download_starter_videos)
                }
            }
            7 => if self.prefs.va_wall_output.is_empty() {
                "(auto)".into()
            } else {
                self.prefs.va_wall_output.clone()
            },
            8 => self.prefs.browser.as_str().to_string(),
            9 => self
                .prefs
                .openwhispr_appimage
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(auto / not set)".into()),
            10 => bool_label(self.prefs.add_input_group),
            11 => bool_label(self.prefs.enable_location_timer),
            12 => self.prefs.git_mode.as_str().to_string(),
            13 => if self.prefs.git_name.is_empty() { "(unset)".into() } else { self.prefs.git_name.clone() },
            14 => if self.prefs.git_email.is_empty() { "(unset)".into() } else { self.prefs.git_email.clone() },
            15 => self.prefs.face_mode.as_str().to_string(),
            16 => bool_label(self.prefs.preserve_local_changes),
            17 => bool_label(self.prefs.dry_run),
            _ => String::new(),
        }
    }

    pub fn activate_pref(&mut self, dir: i32) {
        match self.pref_idx {
            0 => {
                let order = GpuMode::cycle_order();
                let cur = self.report.effective_gpu_mode(self.prefs.gpu_mode);
                let pos = order.iter().position(|g| *g == cur).unwrap_or(0) as i32;
                let next = (pos + dir).rem_euclid(order.len() as i32) as usize;
                self.prefs.gpu_mode = order[next];
            }
            1 => self.prefs.upgrade_outdated_packages = !self.prefs.upgrade_outdated_packages,
            2 => self.prefs.skip_bootloader_pkgs = !self.prefs.skip_bootloader_pkgs,
            3 => {
                let order = [
                    WallpaperAction::Clone,
                    WallpaperAction::Existing,
                    WallpaperAction::Skip,
                ];
                let pos = order.iter().position(|w| *w == self.prefs.wallpaper_action).unwrap_or(0) as i32;
                self.prefs.wallpaper_action = order[(pos + dir).rem_euclid(order.len() as i32) as usize];
            }
            4 | 5 | 7 | 9 | 13 | 14 => {
                self.edit_buf = match self.pref_idx {
                    4 => self.prefs.wallpaper_dir.display().to_string(),
                    5 => self.prefs.live_wallpaper_dir.display().to_string(),
                    7 => self.prefs.va_wall_output.clone(),
                    9 => self
                        .prefs
                        .openwhispr_appimage
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    13 => self.prefs.git_name.clone(),
                    14 => self.prefs.git_email.clone(),
                    _ => String::new(),
                };
                self.editing_text = true;
            }
            6 => self.prefs.download_starter_videos = !self.prefs.download_starter_videos,
            8 => {
                let order = [
                    BrowserChoice::Keep,
                    BrowserChoice::Zen,
                    BrowserChoice::Brave,
                    BrowserChoice::Firefox,
                ];
                let pos = order.iter().position(|b| *b == self.prefs.browser).unwrap_or(0) as i32;
                self.prefs.browser = order[(pos + dir).rem_euclid(order.len() as i32) as usize];
            }
            10 => self.prefs.add_input_group = !self.prefs.add_input_group,
            11 => self.prefs.enable_location_timer = !self.prefs.enable_location_timer,
            12 => {
                let order = [
                    PersonalFileMode::Skip,
                    PersonalFileMode::Custom,
                    PersonalFileMode::Repo,
                ];
                let pos = order.iter().position(|m| *m == self.prefs.git_mode).unwrap_or(0) as i32;
                self.prefs.git_mode = order[(pos + dir).rem_euclid(order.len() as i32) as usize];
            }
            15 => {
                let order = [
                    PersonalFileMode::Skip,
                    PersonalFileMode::Repo,
                ];
                let pos = order.iter().position(|m| *m == self.prefs.face_mode).unwrap_or(0) as i32;
                self.prefs.face_mode = order[(pos + dir).rem_euclid(order.len() as i32) as usize];
            }
            16 => self.prefs.preserve_local_changes = !self.prefs.preserve_local_changes,
            17 => self.prefs.dry_run = !self.prefs.dry_run,
            _ => {}
        }
    }

    pub fn commit_edit(&mut self) {
        let val = self.edit_buf.trim().to_string();
        match self.pref_idx {
            4 => {
                if !val.is_empty() {
                    self.prefs.wallpaper_dir = expand_tilde(&val, &self.target_home);
                }
            }
            5 => {
                if !val.is_empty() {
                    self.prefs.live_wallpaper_dir = expand_tilde(&val, &self.target_home);
                }
            }
            7 => self.prefs.va_wall_output = val,
            9 => {
                self.prefs.openwhispr_appimage = if val.is_empty() {
                    None
                } else {
                    Some(expand_tilde(&val, &self.target_home))
                };
            }
            13 => self.prefs.git_name = val,
            14 => self.prefs.git_email = val,
            _ => {}
        }
        self.editing_text = false;
        self.edit_buf.clear();
    }

    pub fn rebuild_plan(&mut self) {
        match build_plan(
            &self.repo_root,
            &self.manifest,
            &self.current_profile_id(),
            &self.selected_components,
            &self.report,
            &self.prefs,
        ) {
            Ok(p) => {
                self.plan = Some(p);
                self.plan_error = None;
            }
            Err(e) => {
                self.plan = None;
                self.plan_error = Some(e.to_string());
            }
        }
    }

    pub fn start_execution(&mut self) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.exec_rx = Some(rx);
        self.exec_logs.clear();
        self.exec_progress = (0, plan.steps.len().max(1));
        self.exec_current = "Starting installation...".into();

        let repo = self.repo_root.clone();
        let home = self.target_home.clone();
        let manifest = self.manifest.clone();
        let report = self.report.clone();
        let prefs = self.prefs.clone();

        thread::spawn(move || {
            let res = execute_plan(&repo, &home, &manifest, &plan, &report, &prefs, |ev| {
                let _ = tx.send(ExecMsg::Event(ev));
            });
            let _ = tx.send(ExecMsg::Finished(res.map_err(|e| e.to_string())));
        });
    }

    pub fn poll_execution(&mut self) {
        let Some(rx) = self.exec_rx.take() else {
            return;
        };
        let mut finished = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ExecMsg::Event(ev) => {
                    self.exec_progress = (ev.index, ev.total.max(1));
                    self.exec_current = ev.label.clone();
                    match ev.kind {
                        StepEventKind::Started => {}
                        StepEventKind::Completed(detail) => {
                            self.exec_logs.push(("OK".into(), format!("{} — {}", ev.label, detail)));
                        }
                        StepEventKind::Skipped(reason) => {
                            self.exec_logs.push(("SKIP".into(), format!("{} ({})", ev.label, reason)));
                        }
                        StepEventKind::Failed(err) => {
                            self.exec_logs.push(("FAIL".into(), format!("{} — {}", ev.label, err)));
                        }
                    }
                }
                ExecMsg::Finished(Ok(summary)) => {
                    self.exec_summary = Some(summary);
                    self.verify_report = Some(verify_installation(&self.target_home));
                    self.screen = Screen::Complete;
                    finished = true;
                }
                ExecMsg::Finished(Err(err)) => {
                    self.exec_logs.push(("FAIL".into(), err));
                    self.screen = Screen::Complete;
                    finished = true;
                }
            }
        }
        if !finished {
            self.exec_rx = Some(rx);
        }
    }
}

fn bool_label(v: bool) -> String {
    if v { "yes".into() } else { "no".into() }
}
