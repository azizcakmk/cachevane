use crate::size::dir_size;
use jwalk::WalkDir;
use std::path::{Path, PathBuf};

/// Taramada bulunan bir klasör.
#[derive(Debug)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
}

/// Taramanın sonucu.
#[derive(Debug)]
pub struct ScanResult {
    /// Bulunan klasörler, büyükten küçüğe sıralı.
    pub found: Vec<Found>,
    /// Okunamayan (yetki hatası vb.) klasör sayısı.
    pub errors: usize,
}

/// İçine hiç girilmeyecek klasör adları.
/// - node_modules: eşleşmeyi bulduk, içindeki iç içe node_modules'leri tekrar saymayalım.
/// - .git: proje kodu değil, içinde aranacak bir şey yok; taramayı hızlandırır.
/// - AppData ve sistem klasörleri: buradaki node_modules'ler kurulu uygulamalara
///   (VS Code, IDE'ler, npx cache) ait; silinirse uygulama bozulur. Buradaki
///   cache'ler ileride `global` kurallarla, bilerek hedeflenecek.
const DONT_DESCEND: [&str; 9] = [
    "node_modules",
    ".git",
    "AppData",
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "$Recycle.Bin",
    "System Volume Information",
];

/// Bu klasör atlanmalı mı?
/// `parent` = klasörün içinde bulunduğu üst klasör.
fn should_skip(parent: &Path, name: &str) -> bool {
    if DONT_DESCEND.contains(&name) {
        return true;
    }
    // Editör eklentileri: ~/.vscode/extensions, ~/.cursor/extensions vb.
    // Eklentiler çalışmak için kendi node_modules'lerine ihtiyaç duyar.
    let parent_is_dot_folder = parent
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    name == "extensions" && parent_is_dot_folder
}

/// `root` altındaki tüm `node_modules` klasörlerini bulur.
///
/// Bir `node_modules` ancak yanında `package.json` varsa sayılır (marker kontrolü).
/// Böylece rastgele bir klasör yanlışlıkla "silinebilir" diye önerilmez.
pub fn find_node_modules(root: &Path) -> ScanResult {
    // process_read_dir: jwalk her klasörün içeriğini okuduğunda bu fonksiyonu çağırır.
    // Burada "bu alt klasörün içine girme" diyebiliyoruz (read_children = None).
    let walker = WalkDir::new(root).skip_hidden(false).process_read_dir(
        |_depth, parent, _state, children| {
            for entry in children.iter_mut().flatten() {
                let name = entry.file_name.to_string_lossy();
                if should_skip(parent, &name) {
                    entry.read_children = None;
                }
            }
        },
    );

    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut errors = 0;

    for entry in walker {
        match entry {
            Ok(entry) => {
                // is_dir() junction/symlink için false döner, onları zaten atlamış oluyoruz.
                if entry.file_type().is_dir() && entry.file_name() == "node_modules" {
                    let path = entry.path();
                    if has_marker(&path, "package.json") {
                        candidates.push(path);
                    }
                }
            }
            Err(_) => errors += 1,
        }
    }

    // Her aday için boyut hesapla.
    let mut found: Vec<Found> = candidates
        .into_iter()
        .map(|path| {
            let size = dir_size(&path);
            Found { path, size }
        })
        .collect();

    // Büyükten küçüğe sırala (b ile a'yı karşılaştırınca ters sıra olur).
    found.sort_by_key(|item| std::cmp::Reverse(item.size));

    ScanResult { found, errors }
}

/// `dir` klasörünün yanında (yani üst klasörde) `marker` dosyası var mı?
fn has_marker(dir: &Path, marker: &str) -> bool {
    match dir.parent() {
        Some(parent) => parent.join(marker).is_file(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Test için sahte bir proje oluşturur: package.json + içinde `size` byte'lık dosya olan node_modules.
    fn make_project(base: &Path, name: &str, size: usize) -> PathBuf {
        let project = base.join(name);
        fs::create_dir_all(project.join("node_modules/lodash")).unwrap();
        fs::write(project.join("package.json"), "{}").unwrap();
        fs::write(
            project.join("node_modules/lodash/index.js"),
            vec![0u8; size],
        )
        .unwrap();
        project.join("node_modules")
    }

    #[test]
    fn finds_projects_sorted_by_size() {
        let dir = tempfile::tempdir().unwrap();
        let small = make_project(dir.path(), "small", 10);
        let big = make_project(dir.path(), "deep/nested/big", 1000);

        let result = find_node_modules(dir.path());

        assert_eq!(result.found.len(), 2);
        assert_eq!(result.found[0].path, big);
        assert_eq!(result.found[0].size, 1000);
        assert_eq!(result.found[1].path, small);
    }

    #[test]
    fn skips_appdata_and_editor_extensions() {
        let dir = tempfile::tempdir().unwrap();
        make_project(dir.path(), "AppData/Local/Programs/SomeIDE", 10);
        make_project(dir.path(), ".vscode/extensions/some-ext", 10);
        // Normal bir projedeki "extensions" klasörü atlanmamalı.
        let real = make_project(dir.path(), "myapp/extensions/plugin", 10);

        let result = find_node_modules(dir.path());

        assert_eq!(result.found.len(), 1);
        assert_eq!(result.found[0].path, real);
    }

    #[test]
    fn ignores_node_modules_without_package_json() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("random/node_modules")).unwrap();

        let result = find_node_modules(dir.path());

        assert!(result.found.is_empty());
    }

    #[test]
    fn does_not_count_nested_node_modules_twice() {
        let dir = tempfile::tempdir().unwrap();
        let outer = make_project(dir.path(), "app", 100);
        // node_modules içindeki bir paketin kendi package.json ve node_modules'u var.
        let inner_pkg = outer.join("lodash");
        fs::write(inner_pkg.join("package.json"), "{}").unwrap();
        fs::create_dir_all(inner_pkg.join("node_modules/x")).unwrap();
        fs::write(inner_pkg.join("node_modules/x/a.js"), vec![0u8; 50]).unwrap();

        let result = find_node_modules(dir.path());

        assert_eq!(result.found.len(), 1);
        assert_eq!(result.found[0].path, outer);
        // 100 (index.js) + 2 (iç package.json "{}") + 50 (a.js)
        assert_eq!(result.found[0].size, 152);
    }
}
