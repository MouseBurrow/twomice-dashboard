use std::path::PathBuf;
use std::time::Instant;

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::ci::CiRun;
use crate::git::{self, CommitInfo, DiffLine, FileEntry, RepoInfo};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Focus {
    Repos,
    Files,
    Diff,
}

#[derive(Debug, Clone)]
pub struct RepoState {
    pub name: String,
    pub path: PathBuf,
    pub info: Option<RepoInfo>,
    pub files: Option<(Vec<FileEntry>, Vec<FileEntry>)>,
    pub commits: Vec<CommitInfo>,
    pub ci_runs: Vec<CiRun>,
    pub error: Option<String>,
    pub diff_lines: Vec<DiffLine>,
    pub diff_file: Option<String>,
}

impl RepoState {
    fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        RepoState {
            name,
            path,
            info: None,
            files: None,
            commits: Vec::new(),
            ci_runs: Vec::new(),
            error: None,
            diff_lines: Vec::new(),
            diff_file: None,
        }
    }
}

pub struct App {
    pub repos: Vec<RepoState>,
    pub selected_repo: usize,
    pub focus: Focus,
    pub selected_file: usize,
    pub show_staged: bool,
    pub diff_scroll: usize,
    pub quit: bool,
    pub show_help: bool,
    pub message: Option<String>,
    pub message_time: Instant,
    pub initial_load_done: bool,
    pub loading_ci: bool,
}

impl App {
    pub fn new(repo_paths: Vec<PathBuf>) -> Self {
        let repos: Vec<RepoState> = repo_paths.into_iter().map(RepoState::new).collect();
        App {
            repos,
            selected_repo: 0,
            focus: Focus::Repos,
            selected_file: 0,
            show_staged: false,
            diff_scroll: 0,
            quit: false,
            show_help: false,
            message: None,
            message_time: Instant::now(),
            initial_load_done: false,
            loading_ci: false,
        }
    }

    pub fn load_initial_data(&mut self) {
        for repo in &mut self.repos {
            let r = match git::open(&repo.path) {
                Ok(r) => r,
                Err(e) => {
                    repo.error = Some(format!("{}", e));
                    continue;
                }
            };
            repo.info = git::get_info(&r).ok();
            if repo.info.is_none() {
                repo.error = Some("failed to read repo".to_string());
            }
        }
        if !self.repos.is_empty() {
            self.load_repo_details(0);
        }
        self.initial_load_done = true;
    }

    pub fn load_repo_details(&mut self, index: usize) {
        let path = self.repos[index].path.clone();
        let r = match git::open(&path) {
            Ok(r) => r,
            Err(_) => return,
        };
        let files = git::get_files(&r).ok();
        let commits = git::get_commits(&r, 10).ok().unwrap_or_default();

        let repo = &mut self.repos[index];
        repo.files = files;
        repo.commits = commits;
        repo.diff_lines = Vec::new();
        repo.diff_file = None;
    }

    pub fn load_diff(&mut self, repo_idx: usize, file_idx: usize) {
        let (file_path, staged) = {
            let repo = &self.repos[repo_idx];
            let files = match &repo.files {
                Some((s, u)) => {
                    let source = if self.show_staged && !s.is_empty() {
                        s
                    } else if !self.show_staged && !u.is_empty() {
                        u
                    } else if !s.is_empty() {
                        s
                    } else {
                        u
                    };
                    if file_idx < source.len() {
                        Some((source[file_idx].path.clone(), source[file_idx].staged))
                    } else {
                        None
                    }
                }
                None => None,
            };
            match files {
                Some(f) => f,
                None => return,
            }
        };

        let path = self.repos[repo_idx].path.clone();
        let r = match git::open(&path) {
            Ok(r) => r,
            Err(_) => return,
        };

        let lines = git::get_diff(&r, &file_path, staged).ok().unwrap_or_default();
        let repo = &mut self.repos[repo_idx];
        repo.diff_lines = lines;
        repo.diff_file = Some(file_path);
        self.diff_scroll = 0;
    }

    pub fn refresh_files(&mut self) {
        let idx = self.selected_repo;
        let path = self.repos[idx].path.clone();
        self.repos[idx].files = None;
        self.repos[idx].diff_lines = Vec::new();
        self.repos[idx].diff_file = None;
        let r = match git::open(&path) {
            Ok(r) => r,
            Err(_) => return,
        };
        self.repos[idx].info = git::get_info(&r).ok();
        self.load_repo_details(idx);
    }

    pub fn refresh_ci(&mut self) {
        self.loading_ci = true;
        for i in 0..self.repos.len() {
            let path = self.repos[i].path.clone();
            let runs = crate::ci::fetch_ci_runs(&path);
            self.repos[i].ci_runs = runs;
        }
        self.loading_ci = false;
    }

    pub fn active_file_count(&self) -> usize {
        let repo = &self.repos[self.selected_repo];
        match &repo.files {
            Some((s, u)) => {
                if self.show_staged && !s.is_empty() {
                    s.len()
                } else if !self.show_staged && !u.is_empty() {
                    u.len()
                } else if !s.is_empty() {
                    s.len()
                } else {
                    u.len()
                }
            }
            None => 0,
        }
    }

    pub fn clamp_selection(&mut self) {
        if self.repos.is_empty() {
            return;
        }
        self.selected_repo = self.selected_repo.min(self.repos.len().saturating_sub(1));

        let count = self.active_file_count();
        if count == 0 {
            self.selected_file = 0;
        } else {
            self.selected_file = self.selected_file.min(count.saturating_sub(1));
        }
    }

    pub fn set_message(&mut self, msg: String) {
        self.message = Some(msg);
        self.message_time = Instant::now();
    }
}

pub fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    if app.show_help {
        if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc | KeyCode::Char('?')) {
            app.show_help = false;
            return true;
        }
        return false;
    }

    match key.code {
        KeyCode::Char('q') => {
            app.quit = true;
            true
        }
        KeyCode::Char('?') | KeyCode::Char('h') => {
            app.show_help = !app.show_help;
            true
        }
        KeyCode::Char('s') => {
            app.show_staged = !app.show_staged;
            app.selected_file = 0;
            true
        }
        KeyCode::Char('r') => {
            app.refresh_ci();
            app.set_message("CI refreshed".to_string());
            true
        }
        KeyCode::Char('R') => {
            app.refresh_files();
            app.set_message("files refreshed".to_string());
            true
        }
        KeyCode::Tab => {
            app.focus = match app.focus {
                Focus::Repos => Focus::Files,
                Focus::Files => Focus::Diff,
                Focus::Diff => Focus::Repos,
            };
            true
        }
        KeyCode::BackTab => {
            app.focus = match app.focus {
                Focus::Repos => Focus::Diff,
                Focus::Files => Focus::Repos,
                Focus::Diff => Focus::Files,
            };
            true
        }
        KeyCode::Up | KeyCode::Char('k') => {
            match app.focus {
                Focus::Repos => {
                    if app.selected_repo > 0 {
                        app.selected_repo -= 1;
                        if app.repos[app.selected_repo].files.is_none() {
                            let idx = app.selected_repo;
                            app.load_repo_details(idx);
                        }
                    }
                }
                Focus::Files | Focus::Diff => {
                    if app.selected_file > 0 {
                        app.selected_file -= 1;
                    }
                    if app.focus == Focus::Diff {
                        let sc = app.diff_scroll.saturating_sub(1);
                        app.diff_scroll = sc;
                    }
                }
            }
            true
        }
        KeyCode::Down | KeyCode::Char('j') => {
            match app.focus {
                Focus::Repos => {
                    if app.selected_repo + 1 < app.repos.len() {
                        app.selected_repo += 1;
                        if app.repos[app.selected_repo].files.is_none() {
                            let idx = app.selected_repo;
                            app.load_repo_details(idx);
                        }
                    }
                }
                Focus::Files | Focus::Diff => {
                    let max = app.active_file_count();
                    if app.selected_file + 1 < max {
                        app.selected_file += 1;
                    }
                    if app.focus == Focus::Diff {
                        app.diff_scroll = app.diff_scroll.saturating_add(1);
                    }
                }
            }
            true
        }
        KeyCode::Enter | KeyCode::Right => {
            match app.focus {
                Focus::Repos => {
                    let idx = app.selected_repo;
                    if app.repos[idx].files.is_none() {
                        app.load_repo_details(idx);
                    }
                    let count = app.active_file_count();
                    if count > 0 {
                        app.focus = Focus::Files;
                        app.selected_file = 0;
                    }
                }
                Focus::Files => {
                    let idx = app.selected_repo;
                    let file_idx = app.selected_file;
                    app.load_diff(idx, file_idx);
                    app.focus = Focus::Diff;
                }
                Focus::Diff => {}
            }
            true
        }
        KeyCode::Left | KeyCode::Esc => {
            match app.focus {
                Focus::Files => {
                    app.focus = Focus::Repos;
                }
                Focus::Diff => {
                    app.focus = Focus::Files;
                }
                Focus::Repos => {}
            }
            true
        }
        _ => false,
    }
}
