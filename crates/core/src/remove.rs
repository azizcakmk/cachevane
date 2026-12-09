//! Fast permanent deletion of big folders.
//!
//! `std::fs::remove_dir_all` deletes one file after another. Folders like
//! `node_modules` hold hundreds of thousands of small files, and on Windows
//! each delete waits for the file system (and often the virus scanner), so
//! deleting them one by one is slow. Here the files are deleted on all CPU
//! cores at once, then the empty folders from the deepest up.

use rayon::prelude::*;
use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Deletes a file or a whole folder, like `remove_dir_all`, but in parallel.
///
/// Links and junctions inside the folder are removed themselves; what they
/// point to is never touched.
pub fn remove_tree(root: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() {
        return remove_entry(root);
    }

    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<(usize, PathBuf)> = Vec::new();
    // follow_links(false): a link to a folder is listed as a link, never entered.
    for entry in jwalk::WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.depth() == 0 {
            continue;
        }
        if entry.file_type().is_dir() {
            dirs.push((entry.depth(), entry.path()));
        } else {
            files.push(entry.path());
        }
    }

    // Errors are ignored here: whatever is left is retried below, and that
    // step reports the real error.
    files.par_iter().for_each(|path| {
        let _ = remove_entry(path);
    });

    // Deepest folders first, each depth level in parallel.
    dirs.sort_by_key(|(depth, _)| Reverse(*depth));
    for level in dirs.chunk_by(|a, b| a.0 == b.0) {
        level.par_iter().for_each(|(_, path)| {
            let _ = fs::remove_dir(path);
        });
    }

    match fs::remove_dir(root) {
        Ok(()) => Ok(()),
        // Something was left (a file in use, a file created meanwhile …).
        Err(_) => fs::remove_dir_all(root),
    }
}

/// Removes one file, or a link (to a file or a folder).
fn remove_entry(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let meta = fs::symlink_metadata(path)?;
            if meta.file_type().is_symlink() {
                // On Windows, links to folders and junctions are removed as folders.
                return fs::remove_dir(path);
            }
            if e.kind() == io::ErrorKind::PermissionDenied && meta.permissions().readonly() {
                let mut permissions = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                fs::set_permissions(path, permissions)?;
                return fs::remove_file(path);
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_nested_tree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("node_modules");
        for i in 0..50 {
            let pkg = root.join(format!("pkg{i}/lib/deep"));
            fs::create_dir_all(&pkg).unwrap();
            fs::write(pkg.join("index.js"), "x").unwrap();
            fs::write(root.join(format!("pkg{i}/package.json")), "{}").unwrap();
        }
        fs::create_dir_all(root.join("empty/dir")).unwrap();
        remove_tree(&root).unwrap();
        assert!(!root.exists());
        assert!(dir.path().exists());
    }

    #[test]
    fn removes_read_only_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("target");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("locked.bin");
        fs::write(&file, "x").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        remove_tree(&root).unwrap();
        assert!(!root.exists());
    }

    #[test]
    fn removes_single_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.log");
        fs::write(&file, "x").unwrap();
        remove_tree(&file).unwrap();
        assert!(!file.exists());
    }

    #[cfg(windows)]
    #[test]
    fn does_not_follow_junctions_inside() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("my-project-src");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("main.rs"), "keep me").unwrap();
        let root = dir.path().join("node_modules");
        fs::create_dir_all(&root).unwrap();
        let link = root.join("linked-package");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap()
            .status;
        assert!(status.success());

        remove_tree(&root).unwrap();
        assert!(!root.exists());
        assert!(
            outside.join("main.rs").exists(),
            "junction target was touched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_symlinks_inside() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("my-project-src");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("main.rs"), "keep me").unwrap();
        let root = dir.path().join("node_modules");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("linked-package")).unwrap();

        remove_tree(&root).unwrap();
        assert!(!root.exists());
        assert!(
            outside.join("main.rs").exists(),
            "symlink target was touched"
        );
    }
}
