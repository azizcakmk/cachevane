//! Kural modeli: TOML kural dosyalarının Rust karşılığı ve doğrulaması.

use crate::vars;
use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// Silmenin ne kadar riskli olduğu. Sıralama önemli: Safe < Caution < Danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    /// Otomatik yeniden oluşur, veri kaybı yok.
    Safe,
    /// Yeniden oluşur ama indirme/derleme uzun sürer.
    Caution,
    /// Kullanıcı verisi içerebilir.
    Danger,
}

impl Safety {
    pub fn as_str(self) -> &'static str {
        match self {
            Safety::Safe => "safe",
            Safety::Caution => "caution",
            Safety::Danger => "danger",
        }
    }
}

/// Kural türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Sabit bir konumdaki cache (ör. npm cache).
    Global,
    /// Projelerin içinde tekrar eden klasör (ör. node_modules).
    Project,
}

/// İşletim sistemine göre yollar. `unix` hem macOS hem Linux için kullanılır;
/// `macos` veya `linux` yazılmışsa o öncelikli olur.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OsPaths {
    #[serde(default)]
    pub windows: Vec<String>,
    #[serde(default)]
    pub macos: Vec<String>,
    #[serde(default)]
    pub linux: Vec<String>,
    #[serde(default)]
    pub unix: Vec<String>,
}

impl OsPaths {
    /// Bu makinenin işletim sistemi için geçerli yollar.
    pub fn current(&self) -> &[String] {
        if cfg!(windows) {
            &self.windows
        } else if cfg!(target_os = "macos") && !self.macos.is_empty() {
            &self.macos
        } else if cfg!(target_os = "linux") && !self.linux.is_empty() {
            &self.linux
        } else {
            &self.unix
        }
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.windows
            .iter()
            .chain(&self.macos)
            .chain(&self.linux)
            .chain(&self.unix)
    }

    fn is_empty(&self) -> bool {
        self.all().next().is_none()
    }
}

/// Tek bir kural. Alanların anlamı için `CONTRIBUTING.md` / `project.md` bölüm 5.
///
/// `deny_unknown_fields`: kural dosyasında yazım hatası varsa (ör. `dirname`)
/// sessizce yok saymak yerine hata verilir.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub category: String,
    pub kind: Kind,
    pub safety: Safety,
    pub description: String,

    /// Kural gerçek bir makinede doğrulandı mı? Varsayılan: hayır.
    #[serde(default)]
    pub verified: bool,

    // --- global kurallar ---
    #[serde(default)]
    pub paths: OsPaths,
    /// Klasörün tamamı yerine sadece bu desene uyan dosyalar (ör. `*.jsonl`).
    #[serde(default)]
    pub files: Vec<String>,
    /// `files` aranırken içine girilmeyecek alt klasörler (ör. `memory`).
    #[serde(default)]
    pub exclude_dirs: Vec<String>,
    /// Klasörün kendisi değil, sadece içindekiler silinir (ör. Temp, Laravel logs).
    /// Global ve project kurallarında kullanılabilir.
    #[serde(default)]
    pub contents_only: bool,
    /// `contents_only` ile: bu desene uyan öğeler asla silinmez (ör. `.gitignore`).
    #[serde(default)]
    pub keep: Vec<String>,
    /// `contents_only` veya `files` ile: son N günde değişen öğelere dokunulmaz
    /// (ör. Temp'te çalışan programların dosyaları).
    pub min_age_days: Option<u64>,
    /// Bu uygulamalardan biri açıksa silme yapılmaz (süreç adları).
    #[serde(default)]
    pub requires_closed: Vec<String>,
    /// Varsa klasör silmek yerine bu komut çalıştırılır.
    pub clean_command: Option<String>,
    /// Sadece raporla, DevSweep asla silmez (ör. Docker / WSL disk imajları).
    /// Temizlik yöntemi `description` içinde anlatılır.
    #[serde(default)]
    pub report_only: bool,

    // --- project kuralları ---
    /// Aranan klasör adı. `/` içerebilir: `storage/framework/cache`.
    pub dir_name: Option<String>,
    /// Proje kökünde bu dosyalardan en az biri olmalı. `*` desteklenir.
    #[serde(default)]
    pub marker: Vec<String>,
    /// Eşleşen klasörün içinde bu dosyaların hepsi olmalı (ör. `.venv` için `pyvenv.cfg`).
    #[serde(default)]
    pub contains: Vec<String>,
}

impl Rule {
    /// `dir_name`'in parçaları: "storage/framework/cache" → ["storage", "framework", "cache"].
    pub fn dir_name_segments(&self) -> Vec<&str> {
        self.dir_name
            .as_deref()
            .unwrap_or_default()
            .split('/')
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Kuralın kendi içinde tutarlı olup olmadığını kontrol eder.
    pub fn validate(&self) -> Result<()> {
        let valid_id = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !valid_id {
            bail!("id sadece küçük harf, rakam ve '-' içerebilir");
        }
        if self.name.trim().is_empty() || self.description.trim().is_empty() {
            bail!("name ve description boş olamaz");
        }

        if !self.keep.is_empty() && !self.contents_only {
            bail!("keep sadece contents_only ile birlikte kullanılır");
        }
        if self.min_age_days.is_some() && !self.contents_only && self.files.is_empty() {
            bail!("min_age_days sadece contents_only veya files ile birlikte kullanılır");
        }

        match self.kind {
            Kind::Global => self.validate_global(),
            Kind::Project => self.validate_project(),
        }
    }

    fn validate_global(&self) -> Result<()> {
        if self.paths.is_empty() {
            bail!("global kuralın en az bir yolu (paths.*) olmalı");
        }
        for path in self.paths.all() {
            vars::check_template(path)?;
        }
        if self.dir_name.is_some() || !self.marker.is_empty() || !self.contains.is_empty() {
            bail!("dir_name / marker / contains sadece project kurallarında kullanılır");
        }
        if self.report_only && (self.clean_command.is_some() || self.contents_only) {
            bail!("report_only kurallarında clean_command / contents_only kullanılamaz");
        }
        if self.contents_only && !self.files.is_empty() {
            bail!("contents_only ve files birlikte kullanılamaz");
        }
        if !self.exclude_dirs.is_empty() && self.files.is_empty() {
            bail!("exclude_dirs sadece files ile birlikte kullanılır");
        }
        Ok(())
    }

    fn validate_project(&self) -> Result<()> {
        let segments = self.dir_name_segments();
        if segments.is_empty() {
            bail!("project kuralının dir_name alanı olmalı");
        }
        if segments.iter().any(|s| *s == ".." || s.contains('*')) {
            bail!("dir_name içinde '..' veya '*' kullanılamaz");
        }
        if !self.paths.is_empty()
            || !self.files.is_empty()
            || !self.exclude_dirs.is_empty()
            || self.clean_command.is_some()
            || self.report_only
        {
            bail!(
                "paths / files / exclude_dirs / clean_command / report_only sadece global kurallarda kullanılır"
            );
        }
        Ok(())
    }
}

/// Bir TOML dosyasının yapısı: `[[rule]]` blokları listesi.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    #[serde(default)]
    rule: Vec<Rule>,
}

/// TOML metnini okuyup kuralları döndürür. `source` hata mesajlarında görünür.
pub fn parse_rules(text: &str, source: &str) -> Result<Vec<Rule>> {
    let file: RuleFile = toml::from_str(text).with_context(|| format!("{source} okunamadı"))?;
    for rule in &file.rule {
        rule.validate()
            .with_context(|| format!("{source}: \"{}\" kuralı geçersiz", rule.id))?;
    }
    Ok(file.rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[[rule]]
id = "npm-cache"
name = "npm cache"
category = "Node.js"
kind = "global"
safety = "safe"
verified = true
description = "npm önbelleği."
paths.windows = ["{localappdata}/npm-cache/_cacache"]
paths.unix = ["{home}/.npm/_cacache"]
clean_command = "npm cache clean --force"

[[rule]]
id = "node-modules"
name = "node_modules"
category = "Node.js"
kind = "project"
safety = "safe"
description = "Bağımlılıklar."
dir_name = "node_modules"
marker = ["package.json"]
"#;

    #[test]
    fn parses_sample() {
        let rules = parse_rules(SAMPLE, "test").unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].kind, Kind::Global);
        assert!(rules[0].verified);
        assert_eq!(rules[1].safety, Safety::Safe);
        assert!(!rules[1].verified); // varsayılan false
        assert_eq!(rules[1].dir_name_segments(), vec!["node_modules"]);
    }

    #[test]
    fn rejects_typos() {
        let text = SAMPLE.replace("dir_name =", "dirname =");
        assert!(parse_rules(&text, "test").is_err());
    }

    #[test]
    fn rejects_unknown_safety() {
        let text = SAMPLE.replace("safety = \"safe\"", "safety = \"maybe\"");
        assert!(parse_rules(&text, "test").is_err());
    }

    #[test]
    fn rejects_global_without_paths() {
        let text = r#"
[[rule]]
id = "x"
name = "x"
category = "x"
kind = "global"
safety = "safe"
description = "x"
"#;
        assert!(parse_rules(text, "test").is_err());
    }

    #[test]
    fn rejects_bad_id_and_mixed_fields() {
        let bad_id = SAMPLE.replace("id = \"node-modules\"", "id = \"Node Modules\"");
        assert!(parse_rules(&bad_id, "test").is_err());

        let mixed = SAMPLE.replace(
            "marker = [\"package.json\"]",
            "marker = [\"package.json\"]\nfiles = [\"*.js\"]",
        );
        assert!(parse_rules(&mixed, "test").is_err());
    }

    #[test]
    fn keep_and_min_age_need_contents_only() {
        let keep_alone = SAMPLE.replace(
            "marker = [\"package.json\"]",
            "marker = [\"package.json\"]\nkeep = [\".gitignore\"]",
        );
        assert!(parse_rules(&keep_alone, "test").is_err());

        let ok = SAMPLE.replace(
            "marker = [\"package.json\"]",
            "marker = [\"package.json\"]\ncontents_only = true\nkeep = [\".gitignore\"]\nmin_age_days = 1",
        );
        assert!(parse_rules(&ok, "test").is_ok());
    }

    #[test]
    fn report_only_cannot_have_clean_command() {
        let text = SAMPLE.replace(
            "clean_command = \"npm cache clean --force\"",
            "clean_command = \"npm cache clean --force\"\nreport_only = true",
        );
        assert!(parse_rules(&text, "test").is_err());
    }

    #[test]
    fn safety_order() {
        assert!(Safety::Safe < Safety::Caution);
        assert!(Safety::Caution < Safety::Danger);
    }
}
