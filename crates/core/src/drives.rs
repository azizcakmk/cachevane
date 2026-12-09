//! Lists the places `--all` scans: every fixed local disk.
//!
//! USB / removable disks, network drives, CD drives and RAM disks are left out:
//! they are slow, may disappear mid-scan, and are not where projects usually live.

use std::path::PathBuf;

/// Roots of all fixed local disks: `C:\`, `D:\` … on Windows, `/` elsewhere.
#[cfg(windows)]
pub fn local_disk_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    // GetDriveTypeW's "fixed disk" value (DRIVE_FIXED in the Windows headers).
    const DRIVE_FIXED: u32 = 3;

    // GetLogicalDrives returns a bit mask: bit 0 = A:, bit 1 = B:, bit 2 = C: …
    let mask = unsafe { GetLogicalDrives() };
    let mut roots = Vec::new();
    for (index, letter) in ('A'..='Z').enumerate() {
        if mask & (1 << index) == 0 {
            continue;
        }
        let root = format!("{letter}:\\");
        // Windows APIs want UTF-16 text that ends with a 0.
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        let drive_type = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if drive_type == DRIVE_FIXED {
            roots.push(PathBuf::from(root));
        }
    }
    roots
}

/// macOS / Linux: one file system tree. External disks under /Volumes, /mnt
/// and /media are skipped by the scanner's disk root skip list.
#[cfg(not(windows))]
pub fn local_disk_roots() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_at_least_one_disk() {
        let roots = local_disk_roots();
        assert!(!roots.is_empty());
        assert!(roots.iter().all(|r| r.is_dir()));
    }

    #[cfg(windows)]
    #[test]
    fn system_drive_is_listed() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let expected = PathBuf::from(format!("{system}\\"));
        assert!(local_disk_roots().contains(&expected));
    }
}
