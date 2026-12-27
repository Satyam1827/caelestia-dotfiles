use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};

use crate::config::Privilege;
use crate::tui::app::{App, PREF_ITEMS, Screen};
use crate::verify::CheckStatus;

// Caelestia rose-plum dark palette matching the reference setup
const BG: Color = Color::Rgb(19, 12, 13);
const SURFACE: Color = Color::Rgb(33, 23, 24);
const BORDER: Color = Color::Rgb(131, 113, 114);
const ACCENT: Color = Color::Rgb(246, 182, 189);
const TEXT: Color = Color::Rgb(248, 224, 225);
const MUTED: Color = Color::Rgb(187, 166, 167);
const OK: Color = Color::Rgb(181, 204, 186);
const WARN: Color = Color::Rgb(255, 219, 148);
const ERR: Color = Color::Rgb(250, 116, 111);

pub fn render(f: &mut Frame, app: &App) {
    let area = f.area();
    f.render_widget(Block::default().style(Style::default().bg(BG).fg(TEXT)), area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(2),
        ])
        .split(area);

    render_header(f, app, chunks[0]);
    match app.screen {
        Screen::Welcome => render_welcome(f, app, chunks[1]),
        Screen::SystemInfo => render_system_info(f, app, chunks[1]),
        Screen::Profiles => render_profiles(f, app, chunks[1]),
        Screen::Components => render_components(f, app, chunks[1]),
        Screen::Preferences => render_preferences(f, app, chunks[1]),
        Screen::PlanReview => render_plan_review(f, app, chunks[1]),
        Screen::Executing => render_executing(f, app, chunks[1]),
        Screen::Complete => render_complete(f, app, chunks[1]),
    }
    render_footer(f, app, chunks[2]);
}

fn render_header(f: &mut Frame, app: &App, area: Rect) {
    let steps = [
        Screen::Welcome,
        Screen::SystemInfo,
        Screen::Profiles,
        Screen::Components,
        Screen::Preferences,
        Screen::PlanReview,
        Screen::Executing,
        Screen::Complete,
    ];
    let cur = app.screen.index();
    let mut spans = vec![Span::styled(
        "  CAELESTIA SETUP  ",
        Style::default().fg(BG).bg(ACCENT).add_modifier(Modifier::BOLD),
    )];
    spans.push(Span::raw("  "));
    for (i, s) in steps.iter().enumerate() {
        let style = if i == cur {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else if i < cur {
            Style::default().fg(OK)
        } else {
            Style::default().fg(MUTED)
        };
        if i > 0 {
            spans.push(Span::styled(" › ", Style::default().fg(BORDER)));
        }
        spans.push(Span::styled(s.title(), style));
    }
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(SURFACE));
    f.render_widget(Paragraph::new(Line::from(spans)).block(block), area);
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    let help = match app.screen {
        Screen::Welcome => "Enter: Start   q: Quit",
        Screen::SystemInfo => "Enter / →: Next   Esc / ←: Back   q: Quit",
        Screen::Profiles => "↑↓/jk: Choose profile   Enter: Next   Esc: Back   q: Quit",
        Screen::Components => "↑↓/jk: Navigate   Space: Toggle   Enter: Next   Esc: Back   q: Quit",
        Screen::Preferences => {
            if app.editing_text {
                "Type value   Enter: Save   Esc: Cancel"
            } else {
                "↑↓/jk: Select   ←→/hl/Space/Enter: Change/Edit   n: Review Plan   Esc: Back"
            }
        }
        Screen::PlanReview => "↑↓/jk: Scroll   Enter: Execute Plan   Esc: Back   q: Quit",
        Screen::Executing => "Running installation steps... please wait",
        Screen::Complete => "Enter / q: Exit",
    };
    let line = Line::from(vec![
        Span::styled(format!(" {help}"), Style::default().fg(MUTED)),
        Span::styled(
            if app.prefs.dry_run {
                "   [DRY-RUN]"
            } else {
                ""
            },
            Style::default().fg(WARN).add_modifier(Modifier::BOLD),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(BORDER));
    f.render_widget(Paragraph::new(line).block(block), area);
}

fn render_welcome(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BG));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let text = vec![
        Line::raw(""),
        Line::styled(
            "   ____           _           _   _         ____       _               ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            "  / ___|__ _  ___| | ___  ___| |_(_) __ _  / ___|  ___| |_ _   _ _ __  ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            " | |   / _` |/ _ \\ |/ _ \\/ __| __| |/ _` | \\___ \\ / _ \\ __| | | | '_ \\ ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            " | |__| (_| |  __/ |  __/\\__ \\ |_| | (_| |  ___) |  __/ |_| |_| | |_) |",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            "  \\____\\__,_|\\___|_|\\___||___/\\__|_|\\__,_| |____/ \\___|\\__|\\__,_| .__/ ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            "                                                                |_|    ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::raw(""),
        Line::styled(
            "Interactive, Hardware-Adaptive Arch Linux Setup & Configuration Manager",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Line::raw(""),
        Line::styled(
            "Reproduces your Hyprland/Caelestia + GNOME environment safely on any PC.",
            Style::default().fg(MUTED),
        ),
        Line::styled(
            "Skips already-installed packages, backs up changes, and adapts to your GPU.",
            Style::default().fg(MUTED),
        ),
        Line::raw(""),
        Line::from(vec![
            Span::styled("OS: ", Style::default().fg(MUTED)),
            Span::styled(&app.report.environment.os_pretty_name, Style::default().fg(OK)),
            Span::styled("   GPU: ", Style::default().fg(MUTED)),
            Span::styled(
                app.report.hardware.recommended_gpu_mode.as_str(),
                Style::default().fg(ACCENT),
            ),
            Span::styled("   Target: ", Style::default().fg(MUTED)),
            Span::styled(app.target_home.display().to_string(), Style::default().fg(TEXT)),
        ]),
        Line::from(vec![
            Span::styled("Repository: ", Style::default().fg(MUTED)),
            Span::styled(app.repo_root.display().to_string(), Style::default().fg(TEXT)),
        ]),
        Line::raw(""),
        Line::styled(
            "Press Enter to inspect your system →",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
    ];
    f.render_widget(
        Paragraph::new(text).alignment(Alignment::Center).wrap(Wrap { trim: false }),
        inner,
    );
}

fn render_system_info(f: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .margin(1)
        .split(area);

    let hw = &app.report.hardware;
    let hw_lines = vec![
        kv("Device", hw.product_name.as_deref().unwrap_or("Unknown")),
        kv("Form factor", if hw.is_vm { "Virtual Machine" } else if hw.is_laptop { "Laptop" } else { "Desktop" }),
        kv("Battery", if hw.has_battery { "Present" } else { "None" }),
        kv("GPU profile", hw.recommended_gpu_mode.as_str()),
        kv("Monitors", &if hw.connected_outputs.is_empty() { "none detected".into() } else { hw.connected_outputs.join(", ") }),
        kv("Touchpad", if hw.has_touchpad { "Yes" } else { "No" }),
        kv("Wi-Fi / BT", &format!("{} / {}", yn(hw.has_wifi), yn(hw.has_bluetooth))),
        kv("Audio", if hw.has_pipewire { "PipeWire" } else { "Other / Not detected" }),
        kv("Power mgr", hw.power_manager.as_deref().unwrap_or("none")),
        Line::raw(""),
        Line::styled("Detected GPUs:", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
    ];
    let mut all_hw = hw_lines;
    for g in &hw.gpu_descriptions {
        all_hw.push(Line::styled(format!("  • {g}"), Style::default().fg(TEXT)));
    }
    f.render_widget(
        Paragraph::new(all_hw)
            .block(panel("Hardware Detection"))
            .wrap(Wrap { trim: true }),
        cols[0],
    );

    let env = &app.report.environment;
    let env_lines = vec![
        kv("OS", &env.os_pretty_name),
        kv("Kernel", &env.kernel),
        kv("User", &env.username),
        kv("Bootloader", if env.has_grub { "GRUB (/boot/grub)" } else if env.has_systemd_boot { "systemd-boot" } else { "Other / Unknown" }),
        kv("Display mgr", env.display_manager.as_deref().unwrap_or("none enabled")),
        kv("Installed pkgs", &env.installed_packages.len().to_string()),
        kv("Native updates", &env.outdated_packages.len().to_string()),
        kv("AUR updates", &env.aur_outdated_packages.len().to_string()),
        kv("Tools", &format!("pacman={} yay={} cargo={} dconf={}", yn(env.has_pacman), yn(env.has_yay), yn(env.has_cargo), yn(env.has_dconf))),
        kv("Existing walls", &format!("{} image(s)", env.existing_wallpaper_count)),
        kv("OpenWhispr", env.existing_openwhispr_appimage.as_ref().map(|p| p.display().to_string()).as_deref().unwrap_or("not found")),
        kv("Isle / OpenCode", &format!("{} / {}", yn(env.has_isle_extension), yn(env.has_opencode))),
        kv("FDM / input grp", &format!("{} / {}", yn(env.has_fdm), yn(env.in_input_group))),
    ];
    f.render_widget(
        Paragraph::new(env_lines)
            .block(panel("OS, Packages & Existing Setup"))
            .wrap(Wrap { trim: true }),
        cols[1],
    );
}

fn render_profiles(f: &mut Frame, app: &App, area: Rect) {
    let rec_id = app.report.recommended_profile_id();
    let items: Vec<ListItem> = app
        .profiles
        .iter()
        .map(|p| {
            let rec = if p.id == rec_id { "  (Recommended)" } else { "" };
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(format!("{} ", p.name), Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
                    Span::styled(format!("[{}]", p.id), Style::default().fg(MUTED)),
                    Span::styled(rec, Style::default().fg(OK).add_modifier(Modifier::BOLD)),
                ]),
                Line::styled(format!("  {}", p.description), Style::default().fg(MUTED)),
                Line::styled(
                    format!("  {} components  •  upgrade outdated: {}  •  skip bootloader pkgs: {}",
                        p.components.len(),
                        yn(p.upgrade_outdated_packages),
                        yn(p.skip_bootloader_pkgs)
                    ),
                    Style::default().fg(BORDER),
                ),
                Line::raw(""),
            ])
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.profile_idx));
    let list = List::new(items)
        .block(panel("Select Installation Profile (declarative TOML in profiles/)"))
        .highlight_style(Style::default().bg(SURFACE).fg(ACCENT))
        .highlight_symbol("▸ ");
    f.render_stateful_widget(list, area, &mut state);
}

fn render_components(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(5)])
        .split(area);

    let items: Vec<ListItem> = app
        .manifest
        .components
        .iter()
        .map(|c| {
            let enabled = c.required || app.selected_components.contains(&c.id);
            let check = if c.required {
                "[REQ]"
            } else if enabled {
                "[ x ]"
            } else {
                "[   ]"
            };
            let priv_tag = match c.privilege {
                Privilege::User => "user",
                Privilege::Elevated => "sudo",
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{check} "),
                    Style::default().fg(if c.required { WARN } else if enabled { OK } else { MUTED }),
                ),
                Span::styled(format!("[{:13}] ", c.category), Style::default().fg(BORDER)),
                Span::styled(format!("{} ", c.name), Style::default().fg(TEXT)),
                Span::styled(format!("({priv_tag})"), Style::default().fg(if c.privilege == Privilege::Elevated { WARN } else { MUTED })),
            ]))
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.comp_idx));
    let list = List::new(items)
        .block(panel("Components (Space to toggle, Enter to continue)"))
        .highlight_style(Style::default().bg(SURFACE).add_modifier(Modifier::BOLD))
        .highlight_symbol("▸ ");
    f.render_stateful_widget(list, chunks[0], &mut state);

    let detail_lines = if let Some(c) = app.manifest.components.get(app.comp_idx) {
        vec![
            Line::styled(&c.description, Style::default().fg(TEXT)),
            Line::from(vec![
                Span::styled("Depends on: ", Style::default().fg(MUTED)),
                Span::styled(
                    if c.depends_on.is_empty() { "none".into() } else { c.depends_on.join(", ") },
                    Style::default().fg(ACCENT),
                ),
                Span::styled("   Gate: ", Style::default().fg(MUTED)),
                Span::styled(format!("{:?}", c.hardware_gate), Style::default().fg(OK)),
            ]),
        ]
    } else {
        vec![]
    };
    f.render_widget(
        Paragraph::new(detail_lines)
            .block(panel("Component Details"))
            .wrap(Wrap { trim: true }),
        chunks[1],
    );
}

fn render_preferences(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(3)])
        .split(area);

    let items: Vec<ListItem> = PREF_ITEMS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let val = if app.editing_text && i == app.pref_idx {
                format!("{}_", app.edit_buf)
            } else {
                app.pref_value_display(i)
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("{label:<30}"), Style::default().fg(TEXT)),
                Span::styled(val, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            ]))
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.pref_idx));
    let list = List::new(items)
        .block(panel("Preferences & Paths (Enter/←→ to adjust, n to review plan)"))
        .highlight_style(Style::default().bg(SURFACE))
        .highlight_symbol("▸ ");
    f.render_stateful_widget(list, chunks[0], &mut state);

    let hint = if app.editing_text {
        "Editing field — press Enter to save or Esc to cancel"
    } else {
        "Tip: Press 'n' anytime here to jump to Plan Review, or adjust paths/toggles first."
    };
    f.render_widget(
        Paragraph::new(Line::styled(hint, Style::default().fg(MUTED))).block(panel("Hint")),
        chunks[1],
    );
}

fn render_plan_review(f: &mut Frame, app: &App, area: Rect) {
    if let Some(err) = &app.plan_error {
        f.render_widget(
            Paragraph::new(Line::styled(err, Style::default().fg(ERR)))
                .block(panel("Plan Error")),
            area,
        );
        return;
    }
    let Some(plan) = &app.plan else {
        return;
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(6)])
        .split(area);

    let p = &plan.package_plan;
    let summary_lines = vec![
        Line::from(vec![
            Span::styled("Profile: ", Style::default().fg(MUTED)),
            Span::styled(&plan.profile_id, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled("   GPU: ", Style::default().fg(MUTED)),
            Span::styled(plan.gpu_mode.as_str(), Style::default().fg(ACCENT)),
            Span::styled("   Steps: ", Style::default().fg(MUTED)),
            Span::styled(
                format!("{} user, {} sudo", plan.user_step_count(), plan.elevated_step_count()),
                Style::default().fg(OK),
            ),
        ]),
        Line::from(vec![
            Span::styled("Packages: ", Style::default().fg(MUTED)),
            Span::styled(
                format!(
                    "+{} native, ↑{} native upd, +{} AUR, ↑{} AUR upd, ○{} already installed",
                    p.to_install_native.len(),
                    p.to_upgrade_native.len(),
                    p.to_install_aur.len(),
                    p.to_upgrade_aur.len(),
                    p.already_installed.len()
                ),
                Style::default().fg(TEXT),
            ),
        ]),
        Line::styled(
            if plan.warnings.is_empty() {
                "No conflicts or warnings.".into()
            } else {
                format!("Warnings: {}", plan.warnings.join(" | "))
            },
            Style::default().fg(if plan.warnings.is_empty() { OK } else { WARN }),
        ),
    ];
    f.render_widget(Paragraph::new(summary_lines).block(panel("Plan Summary")), chunks[0]);

    let mut lines: Vec<Line> = Vec::new();
    for (i, step) in plan.steps.iter().enumerate() {
        let priv_tag = match step.privilege {
            Privilege::User => Span::styled("[USER]", Style::default().fg(OK)),
            Privilege::Elevated => Span::styled("[SUDO]", Style::default().fg(WARN)),
        };
        let status = if let Some(reason) = &step.skip_reason {
            Span::styled(format!("  (skip: {reason})"), Style::default().fg(MUTED))
        } else {
            Span::raw("")
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{:>2}. ", i + 1), Style::default().fg(BORDER)),
            priv_tag,
            Span::raw(" "),
            Span::styled(
                &step.label,
                Style::default().fg(if step.skip_reason.is_some() { MUTED } else { TEXT }),
            ),
            status,
        ]));
    }
    let visible: Vec<Line> = lines.into_iter().skip(app.plan_scroll).collect();
    f.render_widget(
        Paragraph::new(visible)
            .block(panel("Execution Order (Enter to start, ↑↓ to scroll)"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn render_executing(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(6)])
        .split(area);

    let (done, total) = app.exec_progress;
    let ratio = (done as f64 / total.max(1) as f64).clamp(0.0, 1.0);
    let gauge = Gauge::default()
        .block(panel(&app.exec_current))
        .gauge_style(Style::default().fg(ACCENT).bg(SURFACE))
        .ratio(ratio)
        .label(format!("{done}/{total}"));
    f.render_widget(gauge, chunks[0]);

    let items: Vec<ListItem> = app
        .exec_logs
        .iter()
        .rev()
        .take(40)
        .map(|(tag, text)| {
            let color = match tag.as_str() {
                "OK" => OK,
                "SKIP" => MUTED,
                "FAIL" => ERR,
                _ => TEXT,
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("[{tag:<4}] "), Style::default().fg(color).add_modifier(Modifier::BOLD)),
                Span::styled(text, Style::default().fg(TEXT)),
            ]))
        })
        .collect();
    f.render_widget(List::new(items).block(panel("Activity Log")), chunks[1]);
}

fn render_complete(f: &mut Frame, app: &App, area: Rect) {
    let mut lines = Vec::new();
    if let Some(sum) = &app.exec_summary {
        lines.push(Line::styled(
            format!(
                "Completed: {}   Skipped: {}   Failed: {}",
                sum.completed, sum.skipped, sum.failed
            ),
            Style::default()
                .fg(if sum.failed == 0 { OK } else { WARN })
                .add_modifier(Modifier::BOLD),
        ));
        if let Some(bp) = &sum.backup_path {
            lines.push(kv("Backup saved", &bp.display().to_string()));
            lines.push(kv("Rollback cmd", &format!("caelestia-setup rollback --id {}", sum.backup_id)));
        }
        for e in &sum.errors {
            lines.push(Line::styled(format!("  ! {e}"), Style::default().fg(ERR)));
        }
        lines.push(Line::raw(""));
    }

    if let Some(ver) = &app.verify_report {
        lines.push(Line::styled(
            format!(
                "Verification: {} pass, {} warn, {} fail",
                ver.passed(),
                ver.warned(),
                ver.failed()
            ),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        for c in &ver.checks {
            let (sym, col) = match c.status {
                CheckStatus::Pass => ("✓", OK),
                CheckStatus::Warn => ("!", WARN),
                CheckStatus::Fail => ("✗", ERR),
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {sym} "), Style::default().fg(col)),
                Span::styled(format!("{:<24}", c.name), Style::default().fg(TEXT)),
                Span::styled(&c.detail, Style::default().fg(MUTED)),
            ]));
        }
    }

    f.render_widget(
        Paragraph::new(lines)
            .block(panel("Installation Complete"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BG))
}

fn kv(k: &str, v: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{k:<16}"), Style::default().fg(MUTED)),
        Span::styled(v.to_string(), Style::default().fg(TEXT)),
    ])
}

fn yn(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}
