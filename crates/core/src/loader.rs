//! Loads rules: the ones built into the app + the user's own rule files.

use crate::rules::{Rule, parse_rules};
use anyhow::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Rule files built into the app.
///
/// `include_str!` puts the file contents into the program at compile time,
/// so the `rules/` folder is not needed at runtime. Add a line here when
/// adding a new rule file.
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
];

/// Loaded rules and problems found in the user's rule files.
#[derive(Debug)]
pub struct LoadedRules {
    pub rules: Vec<Rule>,
    /// Errors in user rule files. They do not stop the app, they are shown.
    pub warnings: Vec<String>,
}

/// Built-in rules only. An error here is a bug (the tests catch it).
pub fn embedded_rules() -> Result<Vec<Rule>> {
    let mut all = Vec::new();
    for (name, text) in EMBEDDED {
        all.extend(parse_rules(text, name)?);
    }

    let mut seen = HashSet::new();
    for rule in &all {
        if !seen.insert(rule.id.as_str()) {
            bail!("duplicate rule id: \"{}\"", rule.id);
        }
    }
    Ok(all)
}

/// Folder where users can put their own rule files.
/// Windows: `%APPDATA%\cachevane\rules`, macOS: `~/Library/Application Support/cachevane/rules`,
/// Linux: `~/.config/cachevane/rules`.
pub fn user_rules_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("cachevane").join("rules"))
}

/// Built-in rules + user rules.
pub fn load_rules() -> Result<LoadedRules> {
    let mut rules = embedded_rules()?;
    let mut warnings = Vec::new();
    if let Some(dir) = user_rules_dir() {
        add_user_rules(&dir, &mut rules, &mut warnings);
    }
    Ok(LoadedRules { rules, warnings })
}

/// Reads the `.toml` files in `dir`. A rule with the same `id` as a
/// built-in one replaces it (so users can fix a rule locally).
fn add_user_rules(dir: &Path, rules: &mut Vec<Rule>, warnings: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // no folder is fine
    };

    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort(); // same order every time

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
            // `{e:#}` prints the whole cause chain: "x.toml: rule is invalid: id ..."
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

    /// No built-in rule may aim at an AI tool's home folder or at memory,
    /// instruction or login files. Only specific subfolders are allowed.
    #[test]
    fn embedded_rules_never_target_ai_tool_homes_or_personal_files() {
        use crate::safety::{AI_APP_FOLDERS, AI_TOOL_HOMES, PERSONAL_NAMES};
        let mut forbidden: Vec<String> = Vec::new();
        for home in AI_TOOL_HOMES {
            forbidden.push(format!("{{home}}/{home}"));
        }
        for app in AI_APP_FOLDERS {
            forbidden.push(format!("{{appdata}}/{app}"));
        }

        for rule in embedded_rules().unwrap() {
            let paths = &rule.paths;
            let all = paths
                .windows
                .iter()
                .chain(&paths.macos)
                .chain(&paths.linux)
                .chain(&paths.unix);
            for template in all {
                let template = template.trim_end_matches('/');
                assert!(
                    !forbidden.iter().any(|f| f.eq_ignore_ascii_case(template)),
                    "rule {} targets a whole AI tool folder: {template}",
                    rule.id
                );
                let last = template.rsplit('/').next().unwrap_or_default();
                assert!(
                    !PERSONAL_NAMES.iter().any(|n| n.eq_ignore_ascii_case(last)),
                    "rule {} targets personal data: {template}",
                    rule.id
                );
            }
            for pattern in &rule.files {
                assert!(
                    !PERSONAL_NAMES
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(pattern)),
                    "rule {} collects personal files: {pattern}",
                    rule.id
                );
            }
        }
    }

    #[test]
    fn user_rules_add_and_override() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("mine.toml"),
            r#"
[[rule]]
id = "node-modules"
name = "node_modules (mine)"
category = "Node.js"
kind = "project"
safety = "caution"
dir_name = "node_modules"
description = "Overridden."

[[rule]]
id = "my-tool"
name = "My tool"
category = "Other"
kind = "global"
safety = "safe"
paths.windows = ["{home}/.mytool/cache"]
paths.unix = ["{home}/.mytool/cache"]
description = "New rule."
"#,
        )
        .unwrap();
        fs::write(dir.path().join("broken.toml"), "this is not valid toml [[").unwrap();

        let mut rules = embedded_rules().unwrap();
        let before = rules.len();
        let mut warnings = Vec::new();
        add_user_rules(dir.path(), &mut rules, &mut warnings);

        assert_eq!(rules.len(), before + 1);
        let node = rules.iter().find(|r| r.id == "node-modules").unwrap();
        assert_eq!(node.name, "node_modules (mine)");
        assert_eq!(warnings.len(), 1); // broken.toml
        assert!(warnings[0].contains("broken.toml"));
    }
}
