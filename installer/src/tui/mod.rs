pub mod app;
pub mod ui;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::config::{ComponentManifest, ProfileDef};
use crate::detect::SystemReport;
use crate::error::Result;
use app::{App, PREF_ITEMS, Screen};

pub fn run_tui(
    repo_root: PathBuf,
    target_home: PathBuf,
    manifest: ComponentManifest,
    profiles: Vec<ProfileDef>,
    report: SystemReport,
    preselect_profile: Option<&str>,
) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Always restore terminal even on panic
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        orig_hook(info);
    }));

    let mut app = App::new(
        repo_root,
        target_home,
        manifest,
        profiles,
        report,
        preselect_profile,
    );

    let loop_res = (|| -> Result<()> {
        loop {
            app.poll_execution();
            terminal.draw(|f| ui::render(f, &app))?;

            if app.should_quit {
                break;
            }

            if event::poll(Duration::from_millis(80))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                if app.editing_text {
                    match key.code {
                        KeyCode::Enter => app.commit_edit(),
                        KeyCode::Esc => {
                            app.editing_text = false;
                            app.edit_buf.clear();
                        }
                        KeyCode::Backspace => {
                            app.edit_buf.pop();
                        }
                        KeyCode::Char(c) => app.edit_buf.push(c),
                        _ => {}
                    }
                    continue;
                }

                match key.code {
                    KeyCode::Char('q') if app.screen != Screen::Executing => {
                        app.should_quit = true;
                    }
                    KeyCode::Enter => {
                        if app.screen == Screen::Preferences {
                            app.activate_pref(1);
                        } else {
                            app.next_screen();
                        }
                    }
                    KeyCode::Char('n') if app.screen == Screen::Preferences => {
                        app.next_screen();
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        if app.screen == Screen::Preferences {
                            app.activate_pref(1);
                        } else if app.screen != Screen::Executing && app.screen != Screen::Complete {
                            app.next_screen();
                        }
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        if app.screen == Screen::Preferences {
                            app.activate_pref(-1);
                        } else {
                            app.prev_screen();
                        }
                    }
                    KeyCode::Esc => app.prev_screen(),
                    KeyCode::Up | KeyCode::Char('k') => match app.screen {
                        Screen::Profiles => {
                            app.profile_idx = app.profile_idx.saturating_sub(1);
                        }
                        Screen::Components => {
                            app.comp_idx = app.comp_idx.saturating_sub(1);
                        }
                        Screen::Preferences => {
                            app.pref_idx = app.pref_idx.saturating_sub(1);
                        }
                        Screen::PlanReview => {
                            app.plan_scroll = app.plan_scroll.saturating_sub(1);
                        }
                        _ => {}
                    },
                    KeyCode::Down | KeyCode::Char('j') => match app.screen {
                        Screen::Profiles => {
                            let max = app.profiles.len().saturating_sub(1);
                            app.profile_idx = (app.profile_idx + 1).min(max);
                        }
                        Screen::Components => {
                            let max = app.manifest.components.len().saturating_sub(1);
                            app.comp_idx = (app.comp_idx + 1).min(max);
                        }
                        Screen::Preferences => {
                            let max = PREF_ITEMS.len().saturating_sub(1);
                            app.pref_idx = (app.pref_idx + 1).min(max);
                        }
                        Screen::PlanReview => {
                            app.plan_scroll = app.plan_scroll.saturating_add(1);
                        }
                        _ => {}
                    },
                    KeyCode::Char(' ') => match app.screen {
                        Screen::Components => app.toggle_current_component(),
                        Screen::Preferences => app.activate_pref(1),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        Ok(())
    })();

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();
    let _ = std::panic::take_hook();
    loop_res
}
