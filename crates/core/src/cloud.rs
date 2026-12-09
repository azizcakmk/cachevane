//! Cloud placeholder detection (OneDrive "Files On-Demand", iCloud-like providers on Windows).
//!
//! An online-only file looks normal but its data lives in the cloud. Reading it,
//! or listing an online-only folder, makes Windows DOWNLOAD it. That would break
//! Cachevane's offline promise and fill the disk, so such files and folders are
//! skipped. Reading their metadata (attributes) is safe and does not download.

use std::fs::Metadata;
use std::path::Path;

/// Is this file/folder an online-only cloud placeholder?
#[cfg(windows)]
pub fn is_placeholder(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    };

    let cloud_flags = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    meta.file_attributes() & cloud_flags != 0
}

/// Other systems: no such placeholders to worry about.
#[cfg(not(windows))]
pub fn is_placeholder(_meta: &Metadata) -> bool {
    false
}

/// Is `path` an online-only cloud placeholder? (Unreadable: no.)
#[cfg(windows)]
pub fn is_placeholder_path(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| is_placeholder(&meta))
}

/// Other systems: always no, without touching the disk.
#[cfg(not(windows))]
pub fn is_placeholder_path(_path: &Path) -> bool {
    false
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn normal_files_are_not_placeholders() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(!is_placeholder_path(&file));
        assert!(!is_placeholder_path(dir.path()));
    }

    /// Marks a file "offline" like a cloud provider would, and checks that it is detected.
    #[cfg(windows)]
    #[test]
    fn offline_files_are_placeholders() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cloud.txt");
        std::fs::write(&file, "x").unwrap();
        set_offline(&file);
        assert!(is_placeholder_path(&file));
    }

    #[cfg(windows)]
    pub(crate) fn set_offline(path: &Path) {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
        // Windows APIs want UTF-16 text that ends with a 0.
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let ok = unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_OFFLINE) };
        assert!(ok != 0, "could not set the offline attribute");
    }
}
