use std::path::Path;
use git2::{Repository, Status, StatusOptions, DiffOptions, DiffFormat};

#[derive(Debug, Clone)]
pub struct RepoInfo {
    pub branch: String,
    pub is_dirty: bool,
    #[allow(dead_code)]
    pub staged_count: usize,
    #[allow(dead_code)]
    pub unstaged_count: usize,
    #[allow(dead_code)]
    pub ahead: usize,
    #[allow(dead_code)]
    pub behind: usize,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: String,
    pub status: char,
    pub staged: bool,
}

#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub hash: String,
    pub author: String,
    #[allow(dead_code)]
    pub message: String,
    pub timestamp: i64,
    pub time_offset: i32,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub origin: char,
    pub content: String,
}

pub fn open(path: &Path) -> anyhow::Result<Repository> {
    Ok(Repository::open(path)?)
}

pub fn get_info(repo: &Repository) -> anyhow::Result<RepoInfo> {
    let head = repo.head()?;
    let branch = if head.is_branch() {
        head.shorthand().unwrap_or("HEAD").to_string()
    } else {
        "HEAD (detached)".to_string()
    };

    let mut sopts = StatusOptions::new();
    sopts.include_untracked(true);
    sopts.recurse_untracked_dirs(true);
    let statuses = repo.statuses(Some(&mut sopts))?;
    let mut staged_count = 0;
    let mut unstaged_count = 0;

    let index_flags = Status::INDEX_NEW | Status::INDEX_MODIFIED
        | Status::INDEX_DELETED | Status::INDEX_RENAMED
        | Status::INDEX_TYPECHANGE;
    let wt_flags = Status::WT_NEW | Status::WT_MODIFIED
        | Status::WT_DELETED | Status::WT_RENAMED
        | Status::WT_TYPECHANGE;

    for entry in statuses.iter() {
        let s = entry.status();
        if s.intersects(index_flags) {
            staged_count += 1;
        }
        if s.intersects(wt_flags) {
            unstaged_count += 1;
        }
    }

    let is_dirty = staged_count > 0 || unstaged_count > 0;

    let (ahead, behind) = get_ahead_behind(repo);

    Ok(RepoInfo { branch, is_dirty, staged_count, unstaged_count, ahead, behind })
}

fn get_ahead_behind(repo: &Repository) -> (usize, usize) {
    let Ok(head) = repo.head() else { return (0, 0) };
    let head_oid = match head.peel_to_commit() {
        Ok(c) => c.id(),
        Err(_) => return (0, 0),
    };
    let branch = match head.shorthand() {
        Some(b) => b.to_string(),
        None => return (0, 0),
    };
    let refname = format!("refs/remotes/origin/{}", branch);
    let Ok(remote_ref) = repo.find_reference(&refname) else { return (0, 0) };
    let remote_oid = match remote_ref.peel_to_commit() {
        Ok(c) => c.id(),
        Err(_) => return (0, 0),
    };
    match repo.graph_ahead_behind(head_oid, remote_oid) {
        Ok((a, b)) => (a as usize, b as usize),
        Err(_) => (0, 0),
    }
}

pub fn get_files(repo: &Repository) -> anyhow::Result<(Vec<FileEntry>, Vec<FileEntry>)> {
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();

    let index_flags = Status::INDEX_NEW | Status::INDEX_MODIFIED
        | Status::INDEX_DELETED | Status::INDEX_RENAMED
        | Status::INDEX_TYPECHANGE;
    let wt_flags = Status::WT_NEW | Status::WT_MODIFIED
        | Status::WT_DELETED | Status::WT_RENAMED
        | Status::WT_TYPECHANGE;

    let mut opts = StatusOptions::new();
    opts.include_untracked(true);
    opts.recurse_untracked_dirs(true);
    let statuses = repo.statuses(Some(&mut opts))?;
    for entry in statuses.iter() {
        let s = entry.status();
        let path = entry.path().unwrap_or("?").to_string();

        if s.intersects(index_flags) {
            staged.push(FileEntry {
                status: status_char(s, true),
                path: path.clone(),
                staged: true,
            });
        }
        if s.intersects(wt_flags) {
            unstaged.push(FileEntry {
                status: status_char(s, false),
                path,
                staged: false,
            });
        }
    }

    Ok((staged, unstaged))
}

fn status_char(status: Status, index: bool) -> char {
    use git2::Status;
    if index {
        if status.contains(Status::INDEX_NEW) { 'A' }
        else if status.contains(Status::INDEX_MODIFIED) { 'M' }
        else if status.contains(Status::INDEX_DELETED) { 'D' }
        else if status.contains(Status::INDEX_RENAMED) { 'R' }
        else if status.contains(Status::INDEX_TYPECHANGE) { 'T' }
        else { ' ' }
    } else {
        if status.contains(Status::WT_NEW) { '?' }
        else if status.contains(Status::WT_MODIFIED) { 'M' }
        else if status.contains(Status::WT_DELETED) { 'D' }
        else if status.contains(Status::WT_RENAMED) { 'R' }
        else if status.contains(Status::WT_TYPECHANGE) { 'T' }
        else { ' ' }
    }
}

pub fn get_commits(repo: &Repository, count: usize) -> anyhow::Result<Vec<CommitInfo>> {
    let mut revwalk = repo.revwalk()?;
    revwalk.push_head()?;
    revwalk.set_sorting(git2::Sort::TIME)?;

    let mut commits = Vec::new();
    for oid in revwalk.take(count) {
        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        let author = commit.author();
        let msg = commit.message().unwrap_or("").to_string();
        let first_line = msg.lines().next().unwrap_or(&msg).to_string();
        commits.push(CommitInfo {
            hash: oid.to_string()[..7].to_string(),
            author: author.name().unwrap_or("unknown").to_string(),
            message: first_line,
            timestamp: commit.time().seconds(),
            time_offset: commit.time().offset_minutes(),
        });
    }
    Ok(commits)
}

pub fn get_diff(repo: &Repository, file: &str, staged: bool) -> anyhow::Result<Vec<DiffLine>> {
    let mut opts = DiffOptions::new();
    opts.pathspec(file);

    let diff = if staged {
        let tree = repo.head()?.peel_to_tree()?;
        let index = repo.index()?;
        let diff = repo.diff_tree_to_index(Some(&tree), Some(&index), Some(&mut opts))?;
        diff
    } else {
        let index = repo.index()?;
        repo.diff_index_to_workdir(Some(&index), Some(&mut opts))?
    };

    let mut lines = Vec::new();
    diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
        let content = String::from_utf8_lossy(line.content()).to_string();
        lines.push(DiffLine {
            origin: line.origin(),
            content,
        });
        true
    })?;

    // Untracked files don't exist in the index so diff_index_to_workdir
    // produces nothing. Read the file from disk and show as full add.
    if lines.is_empty() && !staged {
        if let Some(wd) = repo.workdir() {
            let full = wd.join(file);
            if let Ok(content) = std::fs::read_to_string(&full) {
                if content.is_empty() {
                    lines.push(DiffLine {
                        origin: 'H',
                        content: " (empty file)\n".to_string(),
                    });
                } else {
                    for line in content.lines() {
                        lines.push(DiffLine {
                            origin: '+',
                            content: format!("{}\n", line),
                        });
                    }
                }
            }
        }
    }

    Ok(lines)
}
