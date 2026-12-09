//! Kuralları yükler: uygulamaya gömülü olanlar + kullanıcının kendi klasöründekiler.

use crate::rules::{Rule, parse_rules};
use anyhow::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Uygulamaya gömülü kural dosyaları.
///
/// `include_str!` dosyanın içeriğini derleme sırasında programın içine koyar;
/// çalışırken `rules/` klasörüne ihtiyaç kalmaz. Yeni bir kural dosyası
/// eklendiğinde buraya da bir satır eklenmeli.
const EMBEDDED: &[(&str, &str)] = &[
    ("node.toml", include_str!("../../../rules/node.toml")),
    ("php.toml", include_str!("../../../rules/php.toml")),
    ("python.toml", include_str!("../../../rules/python.toml")),
    ("dotnet.toml", include_str!("../../../rules/dotnet.toml")),
    ("jvm.toml", include_str!("../../../rules/jvm.toml")),
    ("rust.toml", include_str!("../../../rules/rust.toml")),
    ("go.toml", include_str!("../../../rules/go.toml")),
    ("mobile.toml", include_str!("../../../rules/mobile.toml")),
    ("editors.toml", include_str!("../../../rules/editors.toml")),
    (
        "ai-tools.toml",
        include_str!("../../../rules/ai-tools.toml"),
    ),
    (
        "containers.toml",
        include_str!("../../../rules/containers.toml"),
    ),
    ("system.toml", include_str!("../../../rules/system.toml")),
    // Yeni kural dosyaları bu satırın üstüne eklenir.
];

/// Yüklenen kurallar ve (varsa) kullanıcı kurallarındaki sorunlar.
#[derive(Debug)]
pub struct LoadedRules {
    pub rules: Vec<Rule>,
    /// Kullanıcı kural dosyalarındaki hatalar. Uygulamayı durdurmaz, sadece gösterilir.
    pub warnings: Vec<String>,
}

/// Sadece gömülü kurallar. Hata varsa bu bir programlama hatasıdır (testler yakalar).
pub fn embedded_rules() -> Result<Vec<Rule>> {
    let mut all = Vec::new();
    for (name, text) in EMBEDDED {
        all.extend(parse_rules(text, name)?);
    }

    let mut seen = HashSet::new();
    for rule in &all {
        if !seen.insert(rule.id.as_str()) {
            bail!("aynı id iki kez kullanılmış: \"{}\"", rule.id);
        }
    }
    Ok(all)
}

/// Kullanıcının kendi kurallarını koyabileceği klasör.
/// Windows: `%APPDATA%\devsweep\rules`, macOS: `~/Library/Application Support/devsweep/rules`,
/// Linux: `~/.config/devsweep/rules`.
pub fn user_rules_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("devsweep").join("rules"))
}

/// Gömülü kurallar + kullanıcı kuralları.
pub fn load_rules() -> Result<LoadedRules> {
    let mut rules = embedded_rules()?;
    let mut warnings = Vec::new();
    if let Some(dir) = user_rules_dir() {
        add_user_rules(&dir, &mut rules, &mut warnings);
    }
    Ok(LoadedRules { rules, warnings })
}

/// `dir` içindeki `.toml` dosyalarını okur. Aynı `id`'ye sahip kural gömülü
/// olanın yerine geçer (kullanıcı bir kuralı düzeltebilsin diye).
fn add_user_rules(dir: &Path, rules: &mut Vec<Rule>, warnings: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // klasör yoksa sorun değil
    };

    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort(); // her seferinde aynı sırada yüklensin

    for file in files {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) => {
                warnings.push(format!("{}: {e}", file.display()));
                continue;
            }
        };
        match parse_rules(&text, &file.display().to_string()) {
            Ok(user_rules) => {
                for rule in user_rules {
                    match rules.iter().position(|r| r.id == rule.id) {
                        Some(index) => rules[index] = rule,
                        None => rules.push(rule),
                    }
                }
            }
            // `{e:#}` hatanın sebep zincirini de yazar: "x.toml: kural geçersiz: id ..."
            Err(e) => warnings.push(format!("{e:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn embedded_rules_are_valid() {
        let rules = embedded_rules().unwrap();
        assert!(rules.iter().any(|r| r.id == "node-modules"));
    }

    #[test]
    fn user_rules_add_and_override() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("mine.toml"),
            r#"
[[rule]]
id = "node-modules"
name = "node_modules (benim)"
category = "Node.js"
kind = "project"
safety = "caution"
dir_name = "node_modules"
description = "Üzerine yazıldı."

[[rule]]
id = "my-tool"
name = "Benim aracım"
category = "Diğer"
kind = "global"
safety = "safe"
paths.windows = ["{home}/.mytool/cache"]
paths.unix = ["{home}/.mytool/cache"]
description = "Yeni kural."
"#,
        )
        .unwrap();
        fs::write(dir.path().join("broken.toml"), "bu geçerli toml değil [[").unwrap();

        let mut rules = embedded_rules().unwrap();
        let before = rules.len();
        let mut warnings = Vec::new();
        add_user_rules(dir.path(), &mut rules, &mut warnings);

        assert_eq!(rules.len(), before + 1);
        let node = rules.iter().find(|r| r.id == "node-modules").unwrap();
        assert_eq!(node.name, "node_modules (benim)");
        assert_eq!(warnings.len(), 1); // broken.toml
        assert!(warnings[0].contains("broken.toml"));
    }
}
