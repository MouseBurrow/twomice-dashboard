use crate::app::{App, Focus};
use crate::git::FileEntry;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

pub fn draw(frame: &mut Frame, app: &mut App) {
    if app.show_help {
        draw_help(frame);
        return;
    }

    let [top, status_bar] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());

    let name_width = app.repos.iter().map(|r| r.name.len()).max().unwrap_or(9);
    let [repos_area, files_area, diff_area] = Layout::horizontal([
        Constraint::Length(name_width as u16 + 18),
        Constraint::Length(36),
        Constraint::Min(20),
    ])
    .areas(top);

    draw_repo_list(frame, repos_area, app, name_width);
    draw_files(frame, files_area, app);
    draw_diff(frame, diff_area, app);
    draw_status_bar(frame, status_bar, app);
    draw_message(frame, app);
}

fn focus_border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

fn draw_repo_list(frame: &mut Frame, area: Rect, app: &App, name_width: usize) {
    let border = focus_border_style(app.focus == Focus::Repos);
    let block = Block::default()
        .title(format!(" Repos ({}) ", app.repos.len()))
        .borders(Borders::ALL)
        .border_style(border)
        .border_type(BorderType::Rounded);

    let inner = block.inner(area);

    let items: Vec<ListItem> = app
        .repos
        .iter()
        .map(|repo| {
            let dirty = repo.info.as_ref().map(|i| i.is_dirty).unwrap_or(false);
            let branch = repo.info.as_ref().map(|i| i.branch.as_str()).unwrap_or("?");
            let has_error = repo.error.is_some();

            let indicator = if has_error {
                "!".to_string()
            } else if dirty {
                "●".to_string()
            } else {
                "○".to_string()
            };
            let indicator_color = if has_error {
                Color::Red
            } else if dirty {
                Color::Yellow
            } else {
                Color::Green
            };

            let ci = repo.ci_runs.first();
            let ci_color = match ci.and_then(|c| c.conclusion.as_deref()) {
                Some("success") => Color::Green,
                Some("failure") => Color::Red,
                Some(_) => Color::Yellow,
                None => Color::DarkGray,
            };

            let line = Line::from(vec![
                Span::styled(
                    format!(" {} ", indicator),
                    Style::default().fg(indicator_color),
                ),
                Span::styled(
                    format!("{:<width$}", repo.name, width = name_width),
                    if dirty {
                        Style::default().fg(Color::Yellow)
                    } else if has_error {
                        Style::default().fg(Color::Red)
                    } else {
                        Style::default().fg(Color::White)
                    },
                ),
                Span::raw(" "),
                Span::styled(branch, Style::default().fg(Color::Cyan)),
                Span::styled(
                    format!(" {}", ci.map(|_| "●").unwrap_or("○")),
                    Style::default().fg(ci_color),
                ),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items)
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(60, 60, 80))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸");

    let mut state = ListState::default().with_selected(Some(app.selected_repo));
    frame.render_widget(block, area);
    frame.render_stateful_widget(list, inner, &mut state);
}

fn draw_files(frame: &mut Frame, area: Rect, app: &App) {
    if app.repos.is_empty() {
        return;
    }

    let border = focus_border_style(app.focus == Focus::Files || app.focus == Focus::Diff);
    let block = Block::default()
        .title(format!(
            " Files — {} ",
            if app.show_staged {
                "staged"
            } else {
                "unstaged"
            }
        ))
        .borders(Borders::ALL)
        .border_style(border)
        .border_type(BorderType::Rounded);

    let inner = block.inner(area);
    let repo = &app.repos[app.selected_repo];

    let (staged, unstaged) = match &repo.files {
        Some(s) => s.clone(),
        None => {
            frame.render_widget(block, area);
            let p = Paragraph::new("loading…").style(Style::default().fg(Color::DarkGray));
            frame.render_widget(p, inner);
            return;
        }
    };

    let source = if app.show_staged && !staged.is_empty() {
        &staged
    } else if !app.show_staged && !unstaged.is_empty() {
        &unstaged
    } else if !staged.is_empty() {
        &staged
    } else {
        &unstaged
    };

    if source.is_empty() {
        frame.render_widget(block, area);
        let p = Paragraph::new("no changes").style(Style::default().fg(Color::DarkGray));
        frame.render_widget(p, inner);
        return;
    }

    let items: Vec<ListItem> = source
        .iter()
        .map(|f: &FileEntry| {
            let s = format!(" {:<3} {}", f.status, f.path);
            let color = if f.staged {
                Color::Green
            } else {
                Color::Yellow
            };
            ListItem::new(Line::from(Span::styled(s, Style::default().fg(color))))
        })
        .collect();

    let list = List::new(items)
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(60, 60, 80))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸");

    let mut state = ListState::default().with_selected(Some(app.selected_file));
    frame.render_widget(block, area);
    frame.render_stateful_widget(list, inner, &mut state);
}

fn draw_diff(frame: &mut Frame, area: Rect, app: &mut App) {
    if app.repos.is_empty() {
        return;
    }

    let border = focus_border_style(app.focus == Focus::Diff);
    let block = Block::default()
        .title(match &app.repos[app.selected_repo].diff_file {
            Some(ref f) => format!(" Diff — {} ", f),
            None => " Diff ".to_string(),
        })
        .borders(Borders::ALL)
        .border_style(border)
        .border_type(BorderType::Rounded);
    let inner = block.inner(area);

    let repo = &app.repos[app.selected_repo];

    // ── Build commits text ──
    let n_commits = repo.commits.len().min(5);
    let commits_height = if repo.commits.is_empty() {
        2
    } else {
        1 + n_commits * 2
    };

    let mut commits_lines: Vec<Line> = Vec::new();
    commits_lines.push(Line::from(Span::styled(
        "  Recent Commits",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));
    if !repo.commits.is_empty() {
        for c in repo.commits.iter().take(5) {
            let dt = chrono_style(c.timestamp, c.time_offset);
            commits_lines.push(Line::from(vec![
                Span::styled(format!("  {} ", c.hash), Style::default().fg(Color::Yellow)),
                Span::styled(&c.message, Style::default().fg(Color::White)),
            ]));
            commits_lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(&c.author, Style::default().fg(Color::DarkGray)),
                Span::raw(" "),
                Span::styled(dt, Style::default().fg(Color::DarkGray)),
            ]));
        }
    } else {
        commits_lines.push(Line::from(Span::styled(
            "  (no commits yet)",
            Style::default().fg(Color::DarkGray),
        )));
    }

    // ── Build diff text ──
    let mut diff_lines: Vec<Line> = Vec::new();
    let has_diff = repo.diff_file.is_some();

    if has_diff {
        diff_lines.push(Line::from(Span::styled(
            "  ─────────────────────",
            Style::default().fg(Color::DarkGray),
        )));
        if !repo.diff_lines.is_empty() {
            for dl in &repo.diff_lines {
                let style = match dl.origin {
                    '+' => Style::default().fg(Color::Green),
                    '-' => Style::default().fg(Color::Red),
                    'F' | 'H' => Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                    _ => Style::default().fg(Color::White),
                };
                diff_lines.push(Line::from(Span::styled(
                    dl.content.trim_end_matches('\n').to_string(),
                    style,
                )));
            }
        } else {
            diff_lines.push(Line::from(Span::styled(
                "  (empty file — no diff content)",
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    // ── Split panel into commits (fixed) + diff (scrollable) ──
    let commits_h = (commits_height as u16).min(inner.height.saturating_sub(1));
    let diff_area_h = inner.height.saturating_sub(commits_h);
    app.diff_viewport_height = diff_area_h as usize;

    let [commits_area, diff_area] =
        Layout::vertical([Constraint::Length(commits_h), Constraint::Fill(1)]).areas(inner);

    frame.render_widget(block, area);

    let commits_para = Paragraph::new(Text::from(commits_lines));
    frame.render_widget(commits_para, commits_area);

    if has_diff && diff_area_h > 0 {
        let diff_para = Paragraph::new(Text::from(diff_lines)).scroll((app.diff_scroll as u16, 0));
        frame.render_widget(diff_para, diff_area);
    }
}

fn chrono_style(ts: i64, offset_min: i32) -> String {
    let offset_secs = (offset_min as i64) * 60;
    let local_secs = ts + offset_secs;
    let naive = chrono::DateTime::from_timestamp(local_secs, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "?".to_string());
    naive
}

fn draw_status_bar(frame: &mut Frame, area: Rect, app: &App) {
    let dirty_count = app
        .repos
        .iter()
        .filter(|r| r.info.as_ref().map(|i| i.is_dirty).unwrap_or(false))
        .count();

    let ci_ok = app
        .repos
        .iter()
        .filter(|r| r.ci_runs.first().and_then(|c| c.conclusion.as_deref()) == Some("success"))
        .count();

    let panel = match app.focus {
        Focus::Repos => "repos",
        Focus::Files => "files",
        Focus::Diff => "diff",
    };

    let text = format!(
        " {} dirty  |  CI: {}/{}  |  panel: {}  |  [Tab] panels  [s] staged  [r] CI  [R] refresh  [q] quit  [?] help ",
        dirty_count, ci_ok, app.repos.len(), panel
    );

    let style = Style::default().fg(Color::White).bg(Color::Rgb(40, 40, 40));

    let bar = Paragraph::new(Line::from(Span::styled(text, style)));
    frame.render_widget(bar, area);
}

fn draw_message(frame: &mut Frame, app: &App) {
    if let Some(ref msg) = app.message {
        let area = frame.area();
        let text = Line::from(Span::styled(
            msg.clone(),
            Style::default()
                .fg(Color::White)
                .bg(Color::Rgb(0, 80, 0))
                .add_modifier(Modifier::BOLD),
        ));
        let p = Paragraph::new(text);
        let rect = Rect {
            x: area.width.saturating_sub(msg.len() as u16 + 4),
            y: area.height.saturating_sub(1),
            width: msg.len() as u16 + 4,
            height: 1,
        };
        frame.render_widget(p, rect);
    }
}

fn draw_help(frame: &mut Frame) {
    let area = frame.area();
    let w = 50.min(area.width);
    let h = 20.min(area.height);
    let x = (area.width - w) / 2;
    let y = (area.height - h) / 2;

    let content = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  Navigation",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::raw(
            "  Tab / Shift+Tab  — cycle panels (repos / files / diff)",
        )),
        Line::from(Span::raw("  ↑ / ↓  or  j / k — navigate list")),
        Line::from(Span::raw("  Enter / →       — drill in")),
        Line::from(Span::raw("  ← / Esc          — go back")),
        Line::from(""),
        Line::from(Span::styled(
            "  Actions",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::raw("  s                — toggle staged / unstaged")),
        Line::from(Span::raw("  r                — refresh CI status")),
        Line::from(Span::raw("  R                — refresh file list + diff")),
        Line::from(Span::raw("  q                — quit")),
        Line::from(Span::raw("  ? / h            — close this help")),
        Line::from(""),
        Line::from(Span::styled(
            "  Legend",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::raw("  ● yellow  — dirty repo    ○ green — clean")),
        Line::from(Span::raw("  M yellow  — modified      A green — added")),
        Line::from(Span::raw("  D red     — deleted       ? blue  — untracked")),
        Line::from(Span::raw(
            "  CI: ● green=pass  ● red=fail  ● yellow=in-prog",
        )),
        Line::from(""),
    ];

    let p = Paragraph::new(Text::from(content))
        .style(Style::default().fg(Color::White).bg(Color::Rgb(20, 20, 40)))
        .block(
            Block::default()
                .title(" Help ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .border_type(BorderType::Double),
        );

    let inner = Rect {
        x,
        y,
        width: w,
        height: h,
    };
    frame.render_widget(p, inner);
}
