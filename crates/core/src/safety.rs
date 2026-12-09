//! The last line of defence: every path is checked here right before it is deleted.
//!
//! Even if a rule or the scanner has a bug, these checks stop Cachevane from
//! deleting anything outside the place a rule allows, or any important folder.

use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};

/// Checks that `target` may be deleted. `root` is the item's safety boundary.
///
/// Refused when:
/// - the path is relative, missing, or a symlink / junction / other reparse point,
/// - it is not inside `root` (after resolving `..` and links),
/// - it is a protected folder (disk root, home, system folders …),
/// - it is an AI tool's home folder, or its memory, instructions or login files,
/// - it holds the running Cachevane program itself.
pub fn check_deletable(target: &Path, root: &Path) -> Result<()> {
    if !target.is_absolute() {
        bail!("refusing relative path {}", target.display());
    }

    // symlink_metadata looks at the link itself instead of following it.
    let meta = std::fs::symlink_metadata(target)
        .with_context(|| format!("cannot read {}", target.display()))?;
    if meta.file_type().is_symlink() || is_reparse_point(&meta) {
        bail!("refusing link or junction {}", target.display());
    }

    // canonicalize: the real, absolute path with `..` and links resolved.
    let real_target = std::fs::canonicalize(target)
        .with_context(|| format!("cannot resolve {}", target.display()))?;
    let real_root = std::fs::canonicalize(root)
        .with_context(|| format!("cannot resolve {}", root.display()))?;
    if !real_target.starts_with(&real_root) {
        bail!(
            "refusing {}: it is outside {}",
            target.display(),
            root.display()
        );
    }

    if is_protected(&real_target) {
        bail!("refusing protected folder {}", target.display());
    }
    if is_ai_tool_data(&real_target) {
        bail!(
            "refusing {}: AI tool memory, instructions or login",
            target.display()
        );
    }
    if contains_this_program(&real_target) {
        bail!(
            "refusing {}: Cachevane itself runs from it",
            target.display()
        );
    }
    Ok(())
}

/// Home folders of AI coding tools. They mix caches with settings, logins and
/// memory, so only rules for specific subfolders may clean inside them.
pub(crate) const AI_TOOL_HOMES: &[&str] = &[
    ".claude",
    ".gemini",
    ".codex",
    ".cursor",
    ".windsurf",
    ".codeium",
    ".continue",
    ".copilot",
    ".aider",
    ".ollama",
    ".lmstudio",
];

/// Same, for app folders under the config dir (AppData\Roaming on Windows).
pub(crate) const AI_APP_FOLDERS: &[&str] = &[
    "Claude",
    "Cursor",
    "Cursor/User",
    "Code",
    "Code/User",
    "Windsurf",
    "Windsurf/User",
    "Antigravity",
    "Antigravity/User",
];

/// Files and folders that hold what a user wrote or their login.
/// Never deleted, wherever they are found.
pub(crate) const PERSONAL_NAMES: &[&str] = &[
    "memory",
    "CLAUDE.md",
    "CLAUDE.local.md",
    "GEMINI.md",
    "AGENTS.md",
    ".credentials.json",
    "credentials.json",
    "auth.json",
    "oauth_creds.json",
    "settings.json",
    "settings.local.json",
];

/// True for AI tool home folders, and for memory / instruction / login files.
fn is_ai_tool_data(real_path: &Path) -> bool {
    let name_is_personal = real_path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy();
        PERSONAL_NAMES.iter().any(|p| p.eq_ignore_ascii_case(&name))
    });
    if name_is_personal {
        return true;
    }

    // Anything inside a `memory` folder of an AI tool home (~/.claude/projects/x/memory/…).
    let names: Vec<String> = real_path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let in_ai_home = names.iter().any(|n| AI_TOOL_HOMES.contains(&n.as_str()));
    if in_ai_home && names.iter().any(|n| n == "memory") {
        return true;
    }

    let mut homes: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        homes.extend(AI_TOOL_HOMES.iter().map(|d| home.join(d)));
    }
    if let Some(config) = dirs::config_dir() {
        homes.extend(AI_APP_FOLDERS.iter().map(|d| config.join(d)));
    }
    canonical_list(homes).iter().any(|p| real_path == p)
}

/// True if the running Cachevane program lives inside `path`, so deleting it
/// would delete Cachevane itself (for example a `target` folder while developing).
pub fn contains_this_program(path: &Path) -> bool {
    let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        return false;
    };
    let Ok(path) = std::fs::canonicalize(path) else {
        return false;
    };
    exe.starts_with(path)
}

/// Folders that are never deleted, whatever a rule says.
fn is_protected(real_path: &Path) -> bool {
    // A disk root or a folder directly in it: C:\, C:\Users, /home, /Users …
    let depth = real_path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth < 2 {
        return true;
    }

    // Important folders themselves (their contents may be cleaned by rules).
    if protected_exact().iter().any(|p| real_path == p) {
        return true;
    }
    // System trees: nothing inside them is ever deleted.
    protected_trees().iter().any(|p| real_path.starts_with(p))
}

/// Folders that must not be deleted themselves.
fn protected_exact() -> Vec<PathBuf> {
    let folders = [
        dirs::home_dir(),
        dirs::config_dir(),
        dirs::data_dir(),
        dirs::data_local_dir(),
        dirs::cache_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
        Some(std::env::temp_dir()),
    ];
    canonical_list(folders.into_iter().flatten())
}

/// Folders whose whole tree is off limits.
fn protected_trees() -> Vec<PathBuf> {
    let mut trees: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
        ] {
            if let Some(value) = std::env::var_os(var) {
                trees.push(PathBuf::from(value));
            }
        }
    } else {
        for dir in [
            "/System",
            "/Library",
            "/Applications",
            "/usr",
            "/bin",
            "/sbin",
            "/etc",
            "/lib",
            "/lib64",
            "/boot",
            "/opt",
            // Not all of /var or /private: on macOS the user's temp folder lives
            // in /private/var/folders. Only their system parts are protected.
            "/private/etc",
            "/private/var/db",
            "/var/lib",
            "/var/log",
        ] {
            trees.push(PathBuf::from(dir));
        }
    }
    canonical_list(trees)
}

/// Canonical forms of the paths that exist (so they compare with canonical targets).
fn canonical_list(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect()
}

/// Windows "reparse points" cover junctions, symlinks and similar redirects.
#[cfg(windows)]
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn allows_path_inside_root() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("project/node_modules");
        fs::create_dir_all(&target).unwrap();
        assert!(check_deletable(&target, dir.path()).is_ok());
        // A global item's boundary is the folder itself.
        assert!(check_deletable(&target, &target).is_ok());
    }

    #[test]
    fn refuses_path_outside_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a");
        let other = dir.path().join("b/node_modules");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&other).unwrap();
        assert!(check_deletable(&other, &root).is_err());
    }

    #[test]
    fn refuses_dot_dot_escape() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(dir.path().join("b")).unwrap();
        let sneaky = root.join("..").join("b");
        assert!(check_deletable(&sneaky, &root).is_err());
    }

    #[test]
    fn refuses_relative_and_missing_paths() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check_deletable(Path::new("node_modules"), dir.path()).is_err());
        assert!(check_deletable(&dir.path().join("missing"), dir.path()).is_err());
    }

    #[test]
    fn protects_important_folders() {
        let home = std::fs::canonicalize(dirs::home_dir().unwrap()).unwrap();
        assert!(is_protected(&home));
        assert!(is_protected(home.parent().unwrap())); // C:\Users or /home
        let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(is_protected(&temp));
        if cfg!(windows) {
            let windows = std::fs::canonicalize(r"C:\Windows\Temp");
            if let Ok(windows) = windows {
                assert!(is_protected(&windows));
            }
        }
    }

    #[test]
    fn refuses_ai_memory_instructions_and_logins() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join(".claude/projects/my-app");
        fs::create_dir_all(project.join("memory")).unwrap();
        fs::write(project.join("memory/notes.md"), "keep").unwrap();
        fs::write(project.join("session.jsonl"), "{}").unwrap();
        for name in [
            "CLAUDE.md",
            "GEMINI.md",
            "AGENTS.md",
            "auth.json",
            "settings.json",
        ] {
            fs::write(dir.path().join(name), "keep").unwrap();
            assert!(
                check_deletable(&dir.path().join(name), dir.path()).is_err(),
                "{name}"
            );
        }
        assert!(check_deletable(&project.join("memory"), dir.path()).is_err());
        assert!(check_deletable(&project.join("memory/notes.md"), dir.path()).is_err());
        // Session logs next to the memory folder are still allowed.
        assert!(check_deletable(&project.join("session.jsonl"), dir.path()).is_ok());
    }

    #[test]
    fn protects_ai_tool_home_folders() {
        let home = dirs::home_dir().unwrap();
        for tool in [".claude", ".gemini", ".codex", ".cursor"] {
            let path = home.join(tool);
            if let Ok(real) = std::fs::canonicalize(&path) {
                assert!(is_ai_tool_data(&real), "{tool}");
            }
        }
    }

    #[test]
    fn refuses_folder_holding_this_program() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        assert!(contains_this_program(folder));
        assert!(check_deletable(folder, folder).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(!contains_this_program(dir.path()));
    }

    #[test]
    fn refuses_whole_home_even_as_its_own_root() {
        let home = dirs::home_dir().unwrap();
        assert!(check_deletable(&home, &home).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn refuses_junctions() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let link = dir.path().join("link");
        fs::create_dir_all(&real).unwrap();
        // Junctions need no admin rights, unlike symlinks.
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .unwrap()
            .status;
        assert!(status.success());
        assert!(check_deletable(&link, dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let link = dir.path().join("link");
        fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(check_deletable(&link, dir.path()).is_err());
    }
}
