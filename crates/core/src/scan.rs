//! Scanning: finds folders/files that rules say can be cleaned. Never deletes anything.

use crate::cloud;
use crate::git;
use crate::rules::{Kind, Rule};
use crate::size::dir_size;
use crate::vars::Vars;
use crate::wildcard;
use jwalk::WalkDir;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// One piece to delete (a file or a folder). For `files` and `contents_only`
/// rules these are deleted instead of the whole folder.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// A scan result: "this folder matches this rule and takes this much space".
#[derive(Debug, Clone)]
pub struct Item {
    pub rule: Rule,
    /// The folder that was found.
    pub path: PathBuf,
    /// Safety boundary: everything deleted must be inside this folder.
    /// The scan root for project rules, the rule's folder for global rules.
    pub root: PathBuf,
    /// Pieces to delete for partial rules (`files` / `contents_only`).
    /// Empty for other rules: the whole folder is deleted.
    pub entries: Vec<Entry>,
    /// Total size to delete, in bytes.
    pub size: u64,
    /// Project rules: newest file in the project root (when the project was
    /// last touched). Partial rules: newest entry.
    pub modified: Option<SystemTime>,
}

impl Item {
    /// Are only `entries` deleted instead of the whole folder?
    pub fn is_partial(&self) -> bool {
        self.rule.contents_only || !self.rule.files.is_empty()
    }
}

/// Result of a scan.
#[derive(Debug, Default)]
pub struct ScanResult {
    /// Items found, largest first.
    pub items: Vec<Item>,
    /// Number of folders that could not be read (permission errors etc.).
    pub errors: usize,
    /// Number of matches left out because git tracks files in them.
    pub tracked_skipped: usize,
}

impl ScanResult {
    /// Adds the result of another scan to this one.
    pub fn merge(&mut self, other: ScanResult) {
        self.items.extend(other.items);
        self.errors += other.errors;
        self.tracked_skipped += other.tracked_skipped;
        self.sort();
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|item| std::cmp::Reverse(item.size));
    }
}

// ---------------------------------------------------------------------------
// Skipped folders
// ---------------------------------------------------------------------------

/// Skipped everywhere.
/// - .git: no projects inside; skipping it makes scans faster.
/// - AppData: node_modules etc. in here belong to installed apps and deleting
///   them breaks the app. Caches in here are targeted on purpose by global rules.
const SKIP_ANYWHERE: [&str; 4] = [
    ".git",
    "AppData",
    "$Recycle.Bin",
    "System Volume Information",
];

/// System folders skipped only at the root of a disk (C:\Windows, /proc …).
/// A folder with the same name elsewhere (e.g. `dev` in projects) is scanned.
const SKIP_AT_DISK_ROOT: [&str; 25] = [
    // Windows
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "Recovery",
    "PerfLogs",
    // macOS / Linux
    "System",
    "Volumes",
    "private",
    "cores",
    "proc",
    "sys",
    "dev",
    "run",
    "snap",
    "boot",
    "usr",
    "bin",
    "sbin",
    "lib",
    "lib32",
    "lib64",
    "etc",
    "mnt",
    "media",
];

/// Skipped only directly inside the home folder: global caches of tools.
/// node_modules / target etc. inside them belong to tools, not projects.
const SKIP_IN_HOME: [&str; 13] = [
    "Library", // macOS app data
    ".cargo",
    ".rustup",
    ".npm",
    ".bun",
    ".gradle",
    ".m2",
    ".nuget",
    ".cache",
    ".pub-cache",
    ".conda",
    "miniconda3",
    "anaconda3",
];

/// Is `name` in `list`? Windows ignores upper/lower case in file names
/// (`$Recycle.Bin` is `$RECYCLE.BIN` on some disks), so we do too there.
fn in_list(list: &[&str], name: &str) -> bool {
    if cfg!(windows) {
        list.iter().any(|item| item.eq_ignore_ascii_case(name))
    } else {
        list.contains(&name)
    }
}

/// Should we stay out of folder `name` inside `parent`?
fn should_skip(parent: &Path, name: &str, home: Option<&Path>) -> bool {
    if in_list(&SKIP_ANYWHERE, name) {
        return true;
    }
    let parent_is_disk_root = parent.parent().is_none();
    if parent_is_disk_root && in_list(&SKIP_AT_DISK_ROOT, name) {
        return true;
    }
    if home == Some(parent) && in_list(&SKIP_IN_HOME, name) {
        return true;
    }
    // Editor extensions: ~/.vscode/extensions, ~/.cursor/extensions etc.
    // Extensions need their own node_modules to work.
    let parent_is_dot_folder = parent
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    name == "extensions" && parent_is_dot_folder
}

// ---------------------------------------------------------------------------
// Project scan
// ---------------------------------------------------------------------------

/// Finds folders under `root` that match project rules.
///
/// - Matched folders are not entered (nested node_modules are not counted twice).
/// - Symlinks / junctions are not followed.
/// - Online-only cloud folders (OneDrive) are not entered (that would download them).
/// - If several rules match a folder, the first one in the list wins.
pub fn scan_projects(root: &Path, rules: &[Rule]) -> ScanResult {
    let project_rules: Vec<Rule> = rules
        .iter()
        .filter(|r| r.kind == Kind::Project)
        .cloned()
        .collect();

    let home = dirs::home_dir();
    let found = walk_projects(root, &project_rules, home.as_deref());

    // Sizes of the matches are measured in parallel too.
    // (into_par_iter keeps the original order when collecting.)
    let items: Vec<Item> = found
        .candidates
        .into_par_iter()
        .map(|(index, path)| project_item(project_rules[index].clone(), path, root))
        .filter(|item| item.size > 0)
        // Never suggest the folder Cachevane itself runs from.
        .filter(|item| !crate::safety::contains_this_program(&item.path))
        .collect();
    let (items, tracked_skipped) = drop_git_tracked(items);

    let mut result = ScanResult {
        items,
        errors: found.errors,
        tracked_skipped,
    };
    result.sort();
    result
}

/// What walking a folder tree found.
#[derive(Default)]
struct Walked {
    /// (index of the matching rule, folder path)
    candidates: Vec<(usize, PathBuf)>,
    /// Folders that could not be read.
    errors: usize,
}

impl Walked {
    /// Puts two results together (used to combine the subfolders' results).
    fn join(mut self, other: Walked) -> Walked {
        self.candidates.extend(other.candidates);
        self.errors += other.errors;
        self
    }
}

/// Walks `dir` and its subfolders looking for folders that match a project rule.
///
/// Speed: the folder listing already tells, for each child, whether it is a
/// folder, a link or an online-only cloud placeholder (`DirEntry::metadata()`
/// reuses it on Windows), so no folder has to be opened just to ask.
/// Subfolders are walked in parallel on rayon's thread pool.
fn walk_projects(dir: &Path, rules: &[Rule], home: Option<&Path>) -> Walked {
    let Ok(children) = std::fs::read_dir(dir) else {
        return Walked {
            candidates: Vec::new(),
            errors: 1,
        };
    };

    let mut walked = Walked::default();
    let mut subfolders: Vec<PathBuf> = Vec::new();
    for child in children.flatten() {
        let Ok(meta) = child.metadata() else { continue };
        // is_dir() is false for symlinks / junctions: they are never followed.
        if !meta.is_dir() || cloud::is_placeholder(&meta) {
            continue;
        }
        let name = child.file_name();
        let name = name.to_string_lossy();
        if should_skip(dir, &name, home) {
            continue;
        }
        match find_rule(rules, dir, &name) {
            // A match is not entered: nested node_modules are not counted twice.
            Some(index) => walked.candidates.push((index, child.path())),
            None => subfolders.push(child.path()),
        }
    }

    subfolders
        .par_iter()
        .map(|folder| walk_projects(folder, rules, home))
        .reduce(Walked::default, Walked::join)
        .join(walked)
}

/// Leaves out anything git tracks: whole items, or single entries of partial
/// items (e.g. a committed log file inside Laravel's storage/logs).
/// Returns the remaining items and how many items were dropped.
fn drop_git_tracked(items: Vec<Item>) -> (Vec<Item>, usize) {
    let mut to_check = Vec::new();
    for item in &items {
        if item.is_partial() {
            to_check.extend(item.entries.iter().map(|e| e.path.clone()));
        } else {
            to_check.push(item.path.clone());
        }
    }
    let tracked = git::tracked_paths(&to_check);
    if tracked.is_empty() {
        return (items, 0);
    }

    let mut kept = Vec::new();
    let mut dropped = 0;
    for mut item in items {
        if item.is_partial() {
            item.entries.retain(|e| !tracked.contains(&e.path));
            item.size = item.entries.iter().map(|e| e.size).sum();
            if item.entries.is_empty() {
                dropped += 1;
                continue;
            }
        } else if tracked.contains(&item.path) {
            dropped += 1;
            continue;
        }
        kept.push(item);
    }
    (kept, dropped)
}

/// Index of the first rule that matches folder `parent/name`.
fn find_rule(rules: &[Rule], parent: &Path, name: &str) -> Option<usize> {
    rules
        .iter()
        .position(|rule| matches_project_rule(rule, parent, name))
}

/// Does folder `parent/name` match this project rule?
fn matches_project_rule(rule: &Rule, parent: &Path, name: &str) -> bool {
    let segments = rule.dir_name_segments();
    let Some((last, before)) = segments.split_last() else {
        return false;
    };
    if !wildcard::matches(last, name) {
        return false;
    }

    // For multi-segment names like "storage/framework/cache" the parent
    // folders must match too.
    let mut dir = parent;
    for segment in before.iter().rev() {
        let dir_name = dir.file_name().unwrap_or_default().to_string_lossy();
        if !wildcard::matches(segment, &dir_name) {
            return false;
        }
        match dir.parent() {
            Some(up) => dir = up,
            None => return false,
        }
    }
    // `dir` is now the project root.
    has_any_marker(dir, &rule.marker) && contains_all(&parent.join(name), &rule.contains)
}

/// Is at least one marker file in `dir`? (Empty list: yes.)
fn has_any_marker(dir: &Path, markers: &[String]) -> bool {
    if markers.is_empty() {
        return true;
    }
    markers.iter().any(|marker| {
        if wildcard::has_wildcard(marker) {
            // "*.csproj" → list the folder and look for a matching file.
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries.flatten().any(|e| {
                    e.file_type().is_ok_and(|t| t.is_file())
                        && wildcard::matches(marker, &e.file_name().to_string_lossy())
                })
            })
        } else {
            dir.join(marker).is_file()
        }
    })
}

/// Do all `names` exist inside `dir`?
fn contains_all(dir: &Path, names: &[String]) -> bool {
    names.iter().all(|name| dir.join(name).exists())
}

fn project_item(rule: Rule, path: PathBuf, scan_root: &Path) -> Item {
    // Project root: as many levels up as dir_name has segments.
    let levels_up = rule.dir_name_segments().len();
    let project_dir = path.ancestors().nth(levels_up).unwrap_or(&path);
    let modified = newest_file_in(project_dir);

    let (entries, size) = if rule.contents_only {
        let entries = list_contents(&path, &rule);
        let size = entries.iter().map(|e| e.size).sum();
        (entries, size)
    } else {
        (Vec::new(), dir_size(&path))
    };

    Item {
        rule,
        path,
        root: scan_root.to_path_buf(),
        entries,
        size,
        modified,
    }
}

/// Date of the newest file directly inside `dir` (subfolders not included).
fn newest_file_in(dir: &Path) -> Option<SystemTime> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
}

// ---------------------------------------------------------------------------
// Global scan
// ---------------------------------------------------------------------------

/// Looks at the fixed locations of global rules (npm cache, VS Code cache …).
/// Missing folders are skipped. A rule with several paths can give several items.
pub fn scan_global(rules: &[Rule], vars: &Vars) -> ScanResult {
    // First the quick part: which rule folders exist on this machine.
    let mut found: Vec<(&Rule, PathBuf)> = Vec::new();
    for rule in rules.iter().filter(|r| r.kind == Kind::Global) {
        for template in rule.paths.current() {
            for path in vars.resolve(template) {
                if is_real_dir(&path) {
                    found.push((rule, path));
                }
            }
        }
    }

    // Then the slow part, measuring them, in parallel.
    let items: Vec<Item> = found
        .into_par_iter()
        .map(|(rule, path)| global_item(rule.clone(), path))
        .filter(|item| item.size > 0 && !crate::safety::contains_this_program(&item.path))
        .collect();

    let mut result = ScanResult {
        items,
        ..Default::default()
    };
    result.sort();
    result
}

/// Is `path` a real folder? (Not a symlink / junction, which would point elsewhere.)
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

fn global_item(rule: Rule, path: PathBuf) -> Item {
    let (entries, size, modified) = if !rule.files.is_empty() || rule.contents_only {
        let entries = if rule.contents_only {
            list_contents(&path, &rule)
        } else {
            find_files(&path, &rule)
        };
        let size = entries.iter().map(|e| e.size).sum();
        let modified = entries.iter().filter_map(|e| e.modified).max();
        (entries, size, modified)
    } else {
        (Vec::new(), dir_size(&path), None)
    };

    Item {
        rule,
        // For global rules the safety boundary is the rule's own folder.
        root: path.clone(),
        path,
        entries,
        size,
        modified,
    }
}

// ---------------------------------------------------------------------------
// Partial deletion helpers
// ---------------------------------------------------------------------------

/// `files`: files under `dir` matching the rule's patterns, without entering
/// `exclude_dirs` (e.g. Claude Code's memory/ folder).
fn find_files(dir: &Path, rule: &Rule) -> Vec<Entry> {
    let exclude = rule.exclude_dirs.clone();
    let walker = WalkDir::new(dir).skip_hidden(false).process_read_dir(
        move |_depth, parent, _state, children| {
            for entry in children.iter_mut().flatten() {
                let name = entry.file_name.to_string_lossy();
                let excluded = exclude.iter().any(|p| wildcard::matches(p, &name));
                if entry.file_type.is_dir()
                    && (excluded || cloud::is_placeholder_path(&parent.join(&entry.file_name)))
                {
                    entry.read_children = None;
                }
            }
        },
    );

    let mut entries = Vec::new();
    for entry in walker.into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if !rule.files.iter().any(|p| wildcard::matches(p, &name)) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if cloud::is_placeholder(&meta) {
            continue;
        }
        let modified = meta.modified().ok();
        if is_too_new(modified, rule.min_age_days) {
            continue;
        }
        entries.push(Entry {
            path: entry.path(),
            size: meta.len(),
            modified,
        });
    }
    entries
}

/// `contents_only`: what is directly inside the folder (minus keep / min_age_days).
fn list_contents(dir: &Path, rule: &Rule) -> Vec<Entry> {
    let Ok(children) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child in children.flatten() {
        let name = child.file_name().to_string_lossy().to_string();
        if rule
            .keep
            .iter()
            .any(|pattern| wildcard::matches(pattern, &name))
        {
            continue;
        }
        // symlink_metadata: look at the link itself, not where it points.
        let Ok(meta) = std::fs::symlink_metadata(child.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() || cloud::is_placeholder(&meta) {
            continue; // never touch links or online-only cloud files
        }
        let modified = meta.modified().ok();
        if is_too_new(modified, rule.min_age_days) {
            continue;
        }
        let size = if meta.is_dir() {
            dir_size(&child.path())
        } else {
            meta.len()
        };
        entries.push(Entry {
            path: child.path(),
            size,
            modified,
        });
    }
    entries
}

/// Was it changed in the last `min_age_days` days? (Unknown date: yes, leave it.)
fn is_too_new(modified: Option<SystemTime>, min_age_days: Option<u64>) -> bool {
    let Some(days) = min_age_days else {
        return false;
    };
    let Some(modified) = modified else {
        return true;
    };
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    age < Duration::from_secs(days * 24 * 60 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use std::fs;

    const RULES: &str = r#"
[[rule]]
id = "node-modules"
name = "node_modules"
category = "Node.js"
kind = "project"
safety = "safe"
dir_name = "node_modules"
marker = ["package.json"]
description = "x"

[[rule]]
id = "dotnet-bin"
name = "bin"
category = ".NET"
kind = "project"
safety = "safe"
dir_name = "bin"
marker = ["*.csproj"]
description = "x"

[[rule]]
id = "venv"
name = ".venv"
category = "Python"
kind = "project"
safety = "caution"
dir_name = ".venv"
contains = ["pyvenv.cfg"]
description = "x"

[[rule]]
id = "laravel-logs"
name = "logs"
category = "PHP"
kind = "project"
safety = "caution"
dir_name = "storage/logs"
marker = ["artisan"]
contents_only = true
keep = [".gitignore"]
description = "x"
"#;

    fn rules() -> Vec<Rule> {
        parse_rules(RULES, "test").unwrap()
    }

    fn write(path: PathBuf, size: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; size]).unwrap();
    }

    /// Fake Node project; returns the node_modules path.
    fn node_project(base: &Path, name: &str, size: usize) -> PathBuf {
        let project = base.join(name);
        write(project.join("package.json"), 2);
        write(project.join("node_modules/lodash/index.js"), size);
        project.join("node_modules")
    }

    #[test]
    fn finds_projects_sorted_by_size() {
        let dir = tempfile::tempdir().unwrap();
        let small = node_project(dir.path(), "small", 10);
        let big = node_project(dir.path(), "deep/nested/big", 1000);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 2);
        assert_eq!(result.items[0].path, big);
        assert_eq!(result.items[0].size, 1000);
        assert_eq!(result.items[0].rule.id, "node-modules");
        assert_eq!(result.items[1].path, small);
        assert!(result.items[0].modified.is_some());
    }

    #[test]
    fn requires_marker() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("random/node_modules/a.js"), 10);

        assert!(scan_projects(dir.path(), &rules()).items.is_empty());
    }

    #[test]
    fn does_not_count_nested_matches_twice() {
        let dir = tempfile::tempdir().unwrap();
        let outer = node_project(dir.path(), "app", 100);
        write(outer.join("lodash/package.json"), 2);
        write(outer.join("lodash/node_modules/x/a.js"), 50);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, outer);
        assert_eq!(result.items[0].size, 152); // 100 + 2 + 50
    }

    #[test]
    fn skips_appdata_and_editor_extensions() {
        let dir = tempfile::tempdir().unwrap();
        node_project(dir.path(), "AppData/Local/Programs/SomeIDE", 10);
        node_project(dir.path(), ".vscode/extensions/some-ext", 10);
        // An "extensions" folder inside a normal project must still be scanned.
        let real = node_project(dir.path(), "myapp/extensions/plugin", 10);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, real);
    }

    #[cfg(windows)]
    #[test]
    fn skip_list_ignores_case_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        node_project(dir.path(), "$RECYCLE.BIN/S-1-5-21/old", 10);
        node_project(dir.path(), "appdata/Local/SomeApp", 10);

        assert!(scan_projects(dir.path(), &rules()).items.is_empty());
    }

    #[test]
    fn leaves_out_git_tracked_folders() {
        let git_ok = std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok();
        if !git_ok {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let tracked = node_project(dir.path(), "committed", 10);
        let normal = node_project(dir.path(), "normal", 10);
        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .output()
                .unwrap()
        };
        run(&["init", "-q"]);
        run(&["add", "committed/node_modules/lodash/index.js"]);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, normal);
        assert_eq!(result.tracked_skipped, 1);
        assert!(result.items.iter().all(|i| i.path != tracked));
    }

    #[test]
    fn wildcard_marker() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("api/Api.csproj"), 1);
        write(dir.path().join("api/bin/Debug/api.dll"), 30);
        write(dir.path().join("scripts/bin/tool.sh"), 5); // no csproj

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].rule.id, "dotnet-bin");
    }

    #[test]
    fn contains_check() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("a/.venv/pyvenv.cfg"), 10);
        write(dir.path().join("b/.venv/something.txt"), 10); // no pyvenv.cfg

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert!(result.items[0].path.starts_with(dir.path().join("a")));
    }

    #[test]
    fn multi_segment_dir_name_with_contents_only_and_keep() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("shop");
        write(app.join("artisan"), 1);
        write(app.join("storage/logs/.gitignore"), 3);
        write(app.join("storage/logs/laravel.log"), 400);
        // storage/logs without artisan must not match
        write(dir.path().join("other/storage/logs/x.log"), 50);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        let item = &result.items[0];
        assert_eq!(item.path, app.join("storage/logs"));
        assert!(item.is_partial());
        assert_eq!(item.entries.len(), 1); // .gitignore is kept
        assert_eq!(item.size, 400);
    }

    const GLOBAL_RULES: &str = r#"
[[rule]]
id = "tool-cache"
name = "Tool cache"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/.tool/cache", "{home}/.missing"]
paths.unix = ["{home}/.tool/cache", "{home}/.missing"]
description = "x"

[[rule]]
id = "sessions"
name = "Sessions"
category = "Test"
kind = "global"
safety = "danger"
paths.windows = ["{home}/.agent/projects"]
paths.unix = ["{home}/.agent/projects"]
files = ["*.jsonl"]
exclude_dirs = ["memory"]
description = "x"

[[rule]]
id = "temp"
name = "Temp"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/tmp"]
paths.unix = ["{home}/tmp"]
contents_only = true
description = "x"
"#;

    fn global_scan(home: &Path) -> ScanResult {
        let rules = parse_rules(GLOBAL_RULES, "test").unwrap();
        let vars = Vars {
            home: Some(home.to_path_buf()),
            ..Default::default()
        };
        scan_global(&rules, &vars)
    }

    #[test]
    fn global_whole_folder() {
        let home = tempfile::tempdir().unwrap();
        write(home.path().join(".tool/cache/a/b.bin"), 300);

        let result = global_scan(home.path());

        let item = result
            .items
            .iter()
            .find(|i| i.rule.id == "tool-cache")
            .unwrap();
        assert_eq!(item.size, 300);
        assert!(!item.is_partial());
        assert_eq!(item.root, item.path); // boundary is the folder itself
    }

    #[test]
    fn global_files_rule_skips_excluded_dirs() {
        let home = tempfile::tempdir().unwrap();
        let projects = home.path().join(".agent/projects");
        write(projects.join("p1/session-1.jsonl"), 100);
        write(projects.join("p1/sub/session-2.jsonl"), 50);
        write(projects.join("p1/memory/notes.jsonl"), 999); // must be excluded
        write(projects.join("p1/memory/MEMORY.md"), 999);
        write(projects.join("p1/settings.json"), 999); // pattern does not match

        let result = global_scan(home.path());

        let item = result
            .items
            .iter()
            .find(|i| i.rule.id == "sessions")
            .unwrap();
        assert_eq!(item.entries.len(), 2);
        assert_eq!(item.size, 150);
        assert!(
            item.entries
                .iter()
                .all(|e| !e.path.to_string_lossy().contains("memory"))
        );
    }

    #[test]
    fn global_contents_only() {
        let home = tempfile::tempdir().unwrap();
        write(home.path().join("tmp/a.tmp"), 10);
        write(home.path().join("tmp/dir/b.tmp"), 20);

        let result = global_scan(home.path());

        let item = result.items.iter().find(|i| i.rule.id == "temp").unwrap();
        assert_eq!(item.entries.len(), 2); // a.tmp and dir/
        assert_eq!(item.size, 30);
    }

    #[test]
    fn global_missing_paths_are_ignored() {
        let home = tempfile::tempdir().unwrap();
        assert!(global_scan(home.path()).items.is_empty());
    }

    #[test]
    fn too_new_check() {
        let now = Some(SystemTime::now());
        let old = Some(SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60));
        assert!(!is_too_new(now, None));
        assert!(is_too_new(now, Some(1)));
        assert!(!is_too_new(old, Some(1)));
        assert!(is_too_new(None, Some(1)));
    }
}
