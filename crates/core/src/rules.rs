//! Rule model: the Rust side of the TOML rule files, plus validation.

use crate::vars;
use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// How risky deleting is. Order matters: Safe < Caution < Danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    /// Rebuilt automatically, no data loss.
    Safe,
    /// Rebuilt, but downloading/compiling again takes long.
    Caution,
    /// May contain user data.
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

/// Kind of rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A cache at a fixed location (e.g. npm cache).
    Global,
    /// A folder that repeats inside projects (e.g. node_modules).
    Project,
}

/// Paths per operating system. `unix` is used for both macOS and Linux;
/// `macos` / `linux` win when present.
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
    /// Paths for the operating system we are running on.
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

/// A single rule. See `project.md` section 5 for the file format.
///
/// `deny_unknown_fields`: a typo in a rule file (e.g. `dirname`) is an
/// error instead of being silently ignored.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub category: String,
    pub kind: Kind,
    pub safety: Safety,
    pub description: String,

    /// Has the rule been checked on a real machine? Defaults to no.
    #[serde(default)]
    pub verified: bool,

    // --- global rules ---
    #[serde(default)]
    pub paths: OsPaths,
    /// Only files matching these patterns instead of the whole folder (e.g. `*.jsonl`).
    #[serde(default)]
    pub files: Vec<String>,
    /// Subfolders not to enter while looking for `files` (e.g. `memory`).
    #[serde(default)]
    pub exclude_dirs: Vec<String>,
    /// Delete what is inside the folder, not the folder itself (e.g. Temp,
    /// Laravel logs). Works for global and project rules.
    #[serde(default)]
    pub contents_only: bool,
    /// With `contents_only`: entries matching these are never deleted (e.g. `.gitignore`).
    #[serde(default)]
    pub keep: Vec<String>,
    /// With `contents_only` or `files`: leave entries changed in the last N days
    /// alone (e.g. Temp files still used by running programs).
    pub min_age_days: Option<u64>,
    /// Do not delete while one of these processes is running.
    #[serde(default)]
    pub requires_closed: Vec<String>,
    /// If set, run this command instead of deleting the folder.
    pub clean_command: Option<String>,
    /// Only report, Cachevane never deletes it (e.g. Docker / WSL disk images).
    /// The description explains how to shrink it.
    #[serde(default)]
    pub report_only: bool,

    // --- project rules ---
    /// Folder name to look for. May contain `/`: `storage/framework/cache`.
    pub dir_name: Option<String>,
    /// At least one of these files must be in the project root. `*` allowed.
    #[serde(default)]
    pub marker: Vec<String>,
    /// All of these must exist inside the matched folder (e.g. `pyvenv.cfg` for `.venv`).
    #[serde(default)]
    pub contains: Vec<String>,
}

impl Rule {
    /// Pieces of `dir_name`: "storage/framework/cache" → ["storage", "framework", "cache"].
    pub fn dir_name_segments(&self) -> Vec<&str> {
        self.dir_name
            .as_deref()
            .unwrap_or_default()
            .split('/')
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Checks that the rule makes sense on its own.
    pub fn validate(&self) -> Result<()> {
        let valid_id = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !valid_id {
            bail!("id may only contain lowercase letters, digits and '-'");
        }
        if self.name.trim().is_empty() || self.description.trim().is_empty() {
            bail!("name and description must not be empty");
        }
        if !self.keep.is_empty() && !self.contents_only {
            bail!("keep only works together with contents_only");
        }
        if self.min_age_days.is_some() && !self.contents_only && self.files.is_empty() {
            bail!("min_age_days only works together with contents_only or files");
        }

        match self.kind {
            Kind::Global => self.validate_global(),
            Kind::Project => self.validate_project(),
        }
    }

    fn validate_global(&self) -> Result<()> {
        if self.paths.is_empty() {
            bail!("a global rule needs at least one path (paths.*)");
        }
        for path in self.paths.all() {
            vars::check_template(path)?;
        }
        if self.dir_name.is_some() || !self.marker.is_empty() || !self.contains.is_empty() {
            bail!("dir_name / marker / contains are for project rules only");
        }
        if self.report_only && (self.clean_command.is_some() || self.contents_only) {
            bail!("report_only rules cannot have clean_command / contents_only");
        }
        if self.contents_only && !self.files.is_empty() {
            bail!("contents_only and files cannot be used together");
        }
        if !self.exclude_dirs.is_empty() && self.files.is_empty() {
            bail!("exclude_dirs only works together with files");
        }
        Ok(())
    }

    fn validate_project(&self) -> Result<()> {
        let segments = self.dir_name_segments();
        if segments.is_empty() {
            bail!("a project rule needs dir_name");
        }
        if segments.iter().any(|s| *s == ".." || s.contains('*')) {
            bail!("dir_name may not contain '..' or '*'");
        }
        if !self.paths.is_empty()
            || !self.files.is_empty()
            || !self.exclude_dirs.is_empty()
            || self.clean_command.is_some()
            || self.report_only
        {
            bail!(
                "paths / files / exclude_dirs / clean_command / report_only are for global rules only"
            );
        }
        Ok(())
    }
}

/// Layout of a rule file: a list of `[[rule]]` blocks.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    #[serde(default)]
    rule: Vec<Rule>,
}

/// Parses TOML text into rules. `source` shows up in error messages.
pub fn parse_rules(text: &str, source: &str) -> Result<Vec<Rule>> {
    let file: RuleFile = toml::from_str(text).with_context(|| format!("cannot read {source}"))?;
    for rule in &file.rule {
        rule.validate()
            .with_context(|| format!("{source}: rule \"{}\" is invalid", rule.id))?;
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
description = "npm cache."
paths.windows = ["{localappdata}/npm-cache/_cacache"]
paths.unix = ["{home}/.npm/_cacache"]
clean_command = "npm cache clean --force"

[[rule]]
id = "node-modules"
name = "node_modules"
category = "Node.js"
kind = "project"
safety = "safe"
description = "Dependencies."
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
        assert!(!rules[1].verified); // defaults to false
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
