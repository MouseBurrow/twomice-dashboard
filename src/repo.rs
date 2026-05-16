use std::path::{Path, PathBuf};

pub fn discover_repos(root: &Path) -> Vec<PathBuf> {
    let mut repos = Vec::new();
    if root.join(".git").exists() {
        repos.push(root.to_path_buf());
    }
    discover_subrepos(root, &mut repos);
    repos.sort();
    repos
}

fn discover_subrepos(dir: &Path, repos: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if name == ".git" || name == "target" || name == "node_modules" {
                continue;
            }
            if path.join(".git").exists() {
                repos.push(path);
            } else {
                discover_subrepos(&path, repos);
            }
        }
    }
}
