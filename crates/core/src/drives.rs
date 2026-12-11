//! Lists the places `--all` scans: every fixed local disk.
//!
//! USB / removable disks, network drives, CD drives and RAM disks are left out:
//! they are slow, may disappear mid-scan, and are not where projects usually live.

use std::path::PathBuf;

/// Size and free space of one or more disks, in bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub total: u64,
    pub free: u64,
}

/// One disk: where it is mounted (`C:\`, `/`) and its space in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub mount: PathBuf,
    pub space: Space,
}

/// The disks that hold `paths`, each listed once, in the order first seen.
pub fn disks_of(paths: &[PathBuf]) -> Vec<Disk> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let mut found: Vec<Disk> = Vec::new();
    for path in paths {
        // The disk whose mount point is the longest prefix of the path.
        let disk = disks
            .iter()
            .filter(|d| path.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len());
        if let Some(disk) = disk
            && !found.iter().any(|f| f.mount == disk.mount_point())
        {
            found.push(Disk {
                mount: disk.mount_point().to_path_buf(),
                space: Space {
                    total: disk.total_space(),
                    free: disk.available_space(),
                },
            });
        }
    }
    found
}

/// Free space on one disk before and after cleaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskChange {
    pub mount: PathBuf,
    pub total: u64,
    pub free_before: u64,
    pub free_after: u64,
}

impl DiskChange {
    /// Bytes the disk gained (0 if it lost space, e.g. another program wrote files).
    pub fn gained(&self) -> u64 {
        self.free_after.saturating_sub(self.free_before)
    }
}

/// Pairs up the same disks from a "before" and an "after" list.
/// Disks missing from either list are left out.
pub fn compare(before: &[Disk], after: &[Disk]) -> Vec<DiskChange> {
    before
        .iter()
        .filter_map(|b| {
            let a = after.iter().find(|a| a.mount == b.mount)?;
            Some(DiskChange {
                mount: b.mount.clone(),
                total: a.space.total,
                free_before: b.space.free,
                free_after: a.space.free,
            })
        })
        .collect()
}

/// Total and free space of the disks that hold `paths` (each disk counted once).
/// `None` if no disk could be found.
pub fn space_of(paths: &[PathBuf]) -> Option<Space> {
    let mut space = Space::default();
    for disk in disks_of(paths) {
        space.total += disk.space.total;
        space.free += disk.space.free;
    }
    (space.total > 0).then_some(space)
}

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

    #[test]
    fn space_counts_each_disk_once() {
        let home = dirs::home_dir().unwrap();
        let one = space_of(std::slice::from_ref(&home)).expect("home is on a disk");
        assert!(one.total > 0 && one.free <= one.total);
        let twice = space_of(&[home.clone(), home.join("Documents")]).unwrap();
        assert_eq!(one.total, twice.total);
    }

    fn disk(mount: &str, free: u64) -> Disk {
        Disk {
            mount: PathBuf::from(mount),
            space: Space { total: 1000, free },
        }
    }

    #[test]
    fn compare_pairs_disks_by_mount() {
        let before = [disk("C:\\", 100), disk("D:\\", 500), disk("E:\\", 10)];
        let after = [disk("D:\\", 450), disk("C:\\", 300)]; // E: disappeared

        let changes = compare(&before, &after);

        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].mount, PathBuf::from("C:\\"));
        assert_eq!((changes[0].free_before, changes[0].free_after), (100, 300));
        assert_eq!(changes[0].gained(), 200);
        assert_eq!(changes[1].gained(), 0); // D: lost space: no negative gain
    }

    #[test]
    fn disks_of_lists_each_disk_once() {
        let home = dirs::home_dir().unwrap();
        let disks = disks_of(&[home.clone(), home.join("Documents")]);
        assert_eq!(disks.len(), 1);
        assert!(home.starts_with(&disks[0].mount));
        assert!(disks[0].space.free <= disks[0].space.total);
    }
}
