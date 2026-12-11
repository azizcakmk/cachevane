//! Git protection: folders that contain files tracked by git are never suggested
//! (e.g. a project that commits its `vendor` folder).
//!
//! Uses the `git` command if it is installed. Without git, or outside a
//! repository, nothing is reported as tracked.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// How many paths to pass to one `git ls-files` call (keeps the command line short).
const PATHS_PER_CALL: usize = 100;

/// Returns the paths from `paths` that are, or contain, files tracked by git.
pub fn tracked_paths(paths: &[PathBuf]) -> HashSet<PathBuf> {
    // Group the paths by repository so git runs once per repository.
    let mut by_repo: HashMap<PathBuf, Vec<&PathBuf>> = HashMap::new();
    for path in paths {
        if let Some(repo) = repo_root(path) {
            by_repo.entry(repo).or_default().push(path);
        }
    }

    // One job per git call. Starting git takes a while (especially on
    // Windows), so the calls run in parallel.
    let mut jobs: Vec<(&PathBuf, &[&PathBuf])> = Vec::new();
    for (repo, repo_paths) in &by_repo {
        for chunk in repo_paths.chunks(PATHS_PER_CALL) {
            jobs.push((repo, chunk));
        }
    }
    jobs.into_par_iter()
        .flat_map_iter(|(repo, chunk)| tracked_in_chunk(repo, chunk))
        .collect()
}

/// The paths of `chunk` (all inside `repo`) that git tracks, with one git call.
fn tracked_in_chunk(repo: &Path, chunk: &[&PathBuf]) -> Vec<PathBuf> {
    let relative: Vec<String> = chunk
        .iter()
        .filter_map(|p| relative_git_path(repo, p))
        .collect();
    let files = git_ls_files(repo, &relative);

    let mut tracked = Vec::new();
    for path in chunk {
        let Some(rel) = relative_git_path(repo, path) else {
            continue;
        };
        let prefix = format!("{rel}/");
        if files.iter().any(|f| *f == rel || f.starts_with(&prefix)) {
            tracked.push((*path).clone());
        }
    }
    tracked
}

/// The repository folder that contains `path`: the closest parent with a `.git` entry.
fn repo_root(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1) // `path` itself is the folder we want to delete, not a repo root
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// `path` relative to `repo`, with `/` separators like git prints them.
fn relative_git_path(repo: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(repo).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    Some(parts.join("/"))
}

/// Runs `git ls-files -z -- <paths>` and returns the tracked files it prints.
/// Any problem (git missing, not a repo) → empty list.
fn git_ls_files(repo: &Path, relative_paths: &[String]) -> Vec<String> {
    if relative_paths.is_empty() {
        return Vec::new();
    }
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(["ls-files", "-z", "--"])
        .args(relative_paths);
    hide_console_window(&mut command);

    match command.output() {
        // -z: names are separated by a 0 byte, so unusual file names are safe.
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// On Windows, stop a console window from flashing up when the desktop app
/// runs a command (git, clean commands).
#[cfg(windows)]
pub(crate) fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console_window(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git_available() -> bool {
        Command::new("git").arg("--version").output().is_ok()
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?} failed");
    }

    #[test]
    fn finds_tracked_folders() {
        if !git_available() {
            eprintln!("git not installed, skipping");
            return;
        }
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"]);

        let committed = repo.path().join("app/vendor");
        let ignored = repo.path().join("other/vendor");
        fs::create_dir_all(&committed).unwrap();
        fs::create_dir_all(&ignored).unwrap();
        fs::write(committed.join("lib.php"), "x").unwrap();
        fs::write(ignored.join("lib.php"), "x").unwrap();
        git(repo.path(), &["add", "app/vendor/lib.php"]);

        let tracked = tracked_paths(&[committed.clone(), ignored.clone()]);

        assert!(tracked.contains(&committed));
        assert!(!tracked.contains(&ignored));
    }

    #[test]
    fn outside_a_repo_nothing_is_tracked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vendor");
        fs::create_dir_all(&path).unwrap();
        // tempdir might be inside a repo on some machines; only check no panic
        // and that a path with no .git above it is not tracked.
        if repo_root(&path).is_none() {
            assert!(tracked_paths(&[path]).is_empty());
        }
    }
}
