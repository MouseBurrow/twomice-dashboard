use serde::Deserialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct CiRun {
    #[allow(dead_code)]
    pub display_title: String,
    #[allow(dead_code)]
    pub head_branch: String,
    #[allow(dead_code)]
    pub status: String,
    pub conclusion: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRun {
    #[serde(default)]
    display_title: String,
    #[serde(default)]
    head_branch: String,
    #[serde(default)]
    status: String,
    conclusion: Option<String>,
}

/// Compute the GitHub slug (owner/repo) from a local repo path.
/// Cached in RepoState so we don't shell out to git every CI poll.
pub fn detect_slug(repo_path: &Path) -> Option<String> {
    let url = get_remote_url(repo_path)?;
    parse_github_slug(&url)
}

/// Fetch CI runs using a pre-computed slug (no git subprocess).
pub fn fetch_ci_runs_for_slug(slug: &str) -> Vec<CiRun> {
    let output = Command::new("gh")
        .args([
            "run",
            "list",
            "-R",
            slug,
            "--limit",
            "3",
            "--json",
            "displayTitle,headBranch,status,conclusion",
        ])
        .output();

    let output = match output {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };

    let out_str = String::from_utf8_lossy(&output.stdout);
    let runs: Vec<GhRun> = match serde_json::from_str(&out_str) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };

    runs.into_iter()
        .map(|r| CiRun {
            display_title: r.display_title,
            head_branch: r.head_branch,
            status: r.status,
            conclusion: r.conclusion,
        })
        .collect()
}

fn get_remote_url(repo_path: &Path) -> Option<String> {
    let output = Command::new("git")
        .args([
            "-C",
            &repo_path.to_string_lossy(),
            "remote",
            "get-url",
            "origin",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn parse_github_slug(url: &str) -> Option<String> {
    if url.starts_with("https://github.com/") {
        let rest = url.strip_prefix("https://github.com/")?;
        let slug = rest.strip_suffix(".git").unwrap_or(rest);
        Some(slug.to_string())
    } else if url.starts_with("git@github.com:") {
        let rest = url.strip_prefix("git@github.com:")?;
        let slug = rest.strip_suffix(".git").unwrap_or(rest);
        Some(slug.to_string())
    } else {
        None
    }
}
