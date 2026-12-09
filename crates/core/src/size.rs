use crate::cloud;
use jwalk::WalkDir;
use std::path::Path;

/// Total size in bytes of all files inside a folder.
///
/// - Symlinks and junctions are not followed (jwalk's default), so files
///   that live somewhere else are never counted.
/// - Online-only cloud files/folders (OneDrive) are skipped: they take no
///   local space, and reading them would download them.
/// - Unreadable files (permission errors etc.) are skipped silently.
pub fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;

    // skip_hidden(false): jwalk skips names starting with "." by default,
    // but we want to count everything.
    // process_read_dir: called for every folder jwalk reads; setting
    // `read_children = None` tells it not to enter that subfolder.
    let walker = WalkDir::new(path).skip_hidden(false).process_read_dir(
        |_depth, parent, _state, children| {
            for entry in children.iter_mut().flatten() {
                if entry.file_type.is_dir()
                    && cloud::is_placeholder_path(&parent.join(&entry.file_name))
                {
                    entry.read_children = None;
                }
            }
        },
    );

    for entry in walker {
        // `let Ok(x) = ... else { continue }` → on error, skip this entry.
        let Ok(entry) = entry else { continue };

        // "is a file AND its size could be read AND it is stored locally" → add it.
        if entry.file_type().is_file()
            && let Ok(meta) = entry.metadata()
            && !cloud::is_placeholder(&meta)
        {
            total += meta.len();
        }
    }

    total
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
