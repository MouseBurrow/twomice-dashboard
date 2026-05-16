use std::io;
use std::path::PathBuf;
use std::time::Duration;

use ratatui::{
    backend::CrosstermBackend,
    crossterm::{
        event::{self, Event},
        execute,
        terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    },
    Terminal,
};

mod app;
mod ci;
mod git;
mod repo;
mod ui;

fn main() -> anyhow::Result<()> {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    let repo_paths = repo::discover_repos(&root);
    if repo_paths.is_empty() {
        eprintln!("No git repositories found under {}", root.display());
        std::process::exit(1);
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = app::App::new(repo_paths);

    app.load_initial_data();

    let mut needs_refresh = true;

    while !app.quit {
        if needs_refresh {
            terminal.draw(|f| ui::draw(f, &mut app))?;
            needs_refresh = false;
        }

        if event::poll(Duration::from_millis(100))? {
            let event = event::read()?;
            if let Event::Key(key) = event {
                let consumed = app::handle_key(&mut app, key);
                if consumed {
                    needs_refresh = true;
                    app.clamp_selection();
                }
            }
        }

        // Clear stale messages after 3 seconds
        if app.message.is_some() && app.message_time.elapsed() > Duration::from_secs(3) {
            app.message = None;
        }

        // Auto-refresh file list every ~500ms
        app.poll_counter = app.poll_counter.wrapping_add(1);
        if app.poll_counter % 5 == 0 {
            if app.auto_refresh_current() {
                needs_refresh = true;
            }
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}
