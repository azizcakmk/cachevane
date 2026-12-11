use crate::cloud;
use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// Total size in bytes of all files inside a folder.
///
/// - Symlinks and junctions are not followed, so files that live somewhere
///   else are never counted.
/// - Online-only cloud files/folders (OneDrive) are skipped: they take no
///   local space, and reading them would download them.
/// - Unreadable files and folders (permission errors etc.) are skipped silently.
///
/// Speed: on Windows, listing a folder already returns the size and
/// attributes of every file in it, and `DirEntry::metadata()` reuses that.
/// Asking with the file's path instead opens every single file, which is
/// many times slower in a big node_modules. Subfolders are summed in
/// parallel on rayon's thread pool.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(children) = std::fs::read_dir(path) else {
        return 0;
    };

    let mut total: u64 = 0;
    let mut subfolders: Vec<PathBuf> = Vec::new();
    for child in children.flatten() {
        // Does not follow links: a symlink / junction reports itself.
        let Ok(meta) = child.metadata() else { continue };
        if cloud::is_placeholder(&meta) {
            continue;
        }
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            subfolders.push(child.path());
        } else if file_type.is_file() {
            total += meta.len();
        }
    }

    // par_iter: like iter(), but rayon spreads the work over all CPU cores.
    total
        + subfolders
            .par_iter()
            .map(|folder| dir_size(folder))
            .sum::<u64>()
}

/// Human readable size: 1536 → "1.5 KB", 1288490188 → "1.2 GB".
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

// Tests run with `cargo test` and are only compiled for testing.
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_size(1_288_490_189), "1.2 GB");
    }

    #[test]
    fn sums_nested_files_including_hidden() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), vec![0u8; 100]).unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/b.txt"), vec![0u8; 50]).unwrap();
        fs::write(dir.path().join("sub/.hidden"), vec![0u8; 25]).unwrap();

        assert_eq!(dir_size(dir.path()), 175);
    }

    /// Makes `link` point to folder `target` (a junction on Windows).
    fn link_folder(target: &std::path::Path, link: &std::path::Path) {
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap()
                .status;
            assert!(status.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    #[test]
    fn does_not_follow_links() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("store");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("big.bin"), vec![0u8; 1000]).unwrap();
        let root = dir.path().join("node_modules");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("own.js"), vec![0u8; 10]).unwrap();
        link_folder(&outside, &root.join("linked"));

        assert_eq!(dir_size(&root), 10);
    }

    #[test]
    fn missing_folder_is_zero() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(dir_size(&dir.path().join("nope")), 0);
    }

    #[cfg(windows)]
    #[test]
    fn skips_cloud_placeholder_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("local.txt"), vec![0u8; 10]).unwrap();
        let cloud_file = dir.path().join("cloud.txt");
        fs::write(&cloud_file, vec![0u8; 500]).unwrap();
        crate::cloud::tests::set_offline(&cloud_file);

        assert_eq!(dir_size(dir.path()), 10);
    }
}
