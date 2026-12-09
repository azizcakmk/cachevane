use jwalk::WalkDir;
use std::path::Path;

/// Bir klasördeki tüm dosyaların toplam boyutunu (byte) hesaplar.
///
/// - Symlink ve junction'lar takip edilmez (jwalk'ın varsayılanı), böylece
///   başka bir yerdeki dosyalar yanlışlıkla sayılmaz.
/// - Okunamayan dosyalar (yetki hatası vb.) sessizce atlanır.
pub fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;

    // skip_hidden(false): jwalk varsayılan olarak "." ile başlayan dosyaları atlıyor,
    // biz hepsini saymak istiyoruz.
    for entry in WalkDir::new(path).skip_hidden(false) {
        // `let Ok(x) = ... else { continue }` → hata varsa bu öğeyi geç.
        let Ok(entry) = entry else { continue };

        // "dosyaysa VE boyutu okunabildiyse" → topla.
        if entry.file_type().is_file()
            && let Ok(meta) = entry.metadata()
        {
            total += meta.len();
        }
    }

    total
}

/// Byte sayısını okunabilir hale getirir: 1536 → "1.5 KB", 1288490188 → "1.2 GB".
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

// Testler: `cargo test` ile çalışır. Sadece test sırasında derlenir.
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
}
