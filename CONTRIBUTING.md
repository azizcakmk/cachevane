# Contributing to Cachevane

Thanks for helping! The easiest and most useful contribution is a **new rule**: support for a cache or build folder Cachevane does not know yet. No Rust needed.

## Adding a rule

Rules live in [`rules/`](rules), one TOML file per ecosystem (`node.toml`, `python.toml`, `ai-tools.toml` …). Each `[[rule]]` block describes one thing that can be cleaned.

### 1. Pick the kind

- **`project`**: a folder that appears inside many projects (`node_modules`, `target`, `.venv`). Cachevane searches for it under the folders the user scans.
- **`global`**: a cache at a fixed location (npm cache, VS Code cache, Ollama models).

### 2. Write the rule

A project rule:

```toml
[[rule]]
id = "cargo-target"              # unique, lowercase, digits and '-'
name = "target (Cargo)"          # shown to users
category = "Rust"
kind = "project"
safety = "safe"
dir_name = "target"              # may span folders: "storage/framework/cache"
marker = ["Cargo.toml"]          # one of these must be in the project root ('*' allowed: "*.csproj")
description = "Cargo build output. Rebuilt by `cargo build`."
```

A global rule:

```toml
[[rule]]
id = "npm-cache"
name = "npm cache"
category = "Node.js"
kind = "global"
safety = "safe"
paths.windows = ["{localappdata}/npm-cache/_cacache"]
paths.unix = ["{home}/.npm/_cacache"]          # macOS + Linux; `paths.macos` / `paths.linux` override it
clean_command = "npm cache clean --force"      # optional: preferred over deleting the folder
description = "Cache of packages downloaded by npm. Downloaded again when needed."
```

### 3. Choose the safety level honestly

| Level | Use when |
|---|---|
| `safe` | It is rebuilt automatically and nothing of the user's is lost. |
| `caution` | It is rebuilt, but that is slow or large (models, Gradle caches, virtualenvs), or it may hold something hand-made. |
| `danger` | It may contain the user's own data (chat history, sessions). Always moved to the trash. |

When in doubt, pick the stricter level.

### 4. Never target a whole tool folder

Tools keep settings, logins and memory next to their caches. Point at the specific cache subfolders (`{appdata}/Code/Cache`), never at the tool root (`{appdata}/Code`). If only some files are safe, use `files` (see the reference below).

### 5. Mark it verified only if you checked it

`verified = true` means you saw the path on a real machine with that tool installed. Otherwise leave it out; Cachevane marks unverified rules with `*`.

### 6. Test it

```sh
cargo test                        # checks every embedded rule file
cargo run -p cachevane -- rules    # your rule should be listed
cargo run -p cachevane -- scan --global --rule your-rule-id
```

You can also try a rule without rebuilding: put a `.toml` file in your user rules folder (`%APPDATA%\cachevane\rules`, `~/.config/cachevane/rules`, `~/Library/Application Support/cachevane/rules`). A user rule with the same `id` replaces the built-in one.

A new rule *file* also needs one line in the `EMBEDDED` list in [`crates/core/src/loader.rs`](crates/core/src/loader.rs).

### Field reference

| Field | Kind | Meaning |
|---|---|---|
| `id`, `name`, `category`, `description` | both | Required. `description` says what it is and what happens if it is deleted. |
| `kind` | both | `project` or `global`. |
| `safety` | both | `safe`, `caution` or `danger`. |
| `verified` | both | `true` if checked on a real machine. Default `false`. |
| `dir_name` | project | Folder to find. `/` for nested names. |
| `marker` | project | Files of which one must be in the project root. `*` allowed. |
| `contains` | project | Files that must all be inside the matched folder (e.g. `pyvenv.cfg`). |
| `paths.windows` / `.macos` / `.linux` / `.unix` | global | Paths starting with `{home}`, `{appdata}`, `{localappdata}`, `{temp}` or `{cache}`. `*` allowed per folder: `{localappdata}/JetBrains/*/caches`. |
| `files` | global | Only delete files matching these patterns (`*.jsonl`), searched recursively. |
| `exclude_dirs` | global | With `files`: folders not to enter (`memory`). |
| `contents_only` | both | Delete what is inside the folder, keep the folder. |
| `keep` | both | With `contents_only`: names never deleted (`.gitignore`). |
| `min_age_days` | both | With `contents_only` / `files`: leave anything changed in the last N days. |
| `requires_closed` | both | Process names; nothing is deleted while one is running (`Code.exe`, `Code`). |
| `clean_command` | global | Command run instead of deleting the folder. |
| `report_only` | global | Only show the size, never delete (disk images). |

Variables: `{home}` = home folder; `{appdata}` = `%APPDATA%` / `~/Library/Application Support` / `~/.config`; `{localappdata}` = `%LOCALAPPDATA%` / `~/Library/Application Support` / `~/.local/share`; `{cache}` = `%LOCALAPPDATA%` / `~/Library/Caches` / `~/.cache`; `{temp}` = temp folder.

## Working on the code

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

- All logic belongs in `crates/core`; the CLI (and later the desktop app) only call it.
- Anything that deletes must go through `clean::Cleaner`, which runs `safety::check_deletable` on every path. Deletion logic needs tests (use `tempfile` for fake folder trees).
- Cachevane never uses the network. Do not add dependencies that do.
- Keep code readable for people new to Rust: plain loops and functions over clever tricks, and short comments that say why.

## Commits

Small commits, one topic each, in [Conventional Commits](https://www.conventionalcommits.org) style: `feat(core): …`, `fix(rules): …`, `docs: …`, `test: …`, `chore: …`. `cargo fmt`, `cargo clippy` and `cargo test` must pass.

Commit types matter: releases are made from them.

## Releases

Releases are automatic, with [release-please](https://github.com/googleapis/release-please):

1. After each merge to `main`, a pull request named `chore(main): release X.Y.Z` is opened or updated. It raises the version in every file that holds it and adds the changes to `CHANGELOG.md`. `feat` commits raise the minor version, `fix` and `perf` the patch version.
2. Merging that pull request tags the commit and creates the GitHub release.
3. The release workflow then builds Windows, macOS and Linux files and attaches them to the release.

## Reporting

- **A tool or cache is missing**: open an issue with the tool name, OS, and the folder path(s) you see.
- **A rule is wrong** (wrong path, wrong safety level, deleted something it should not): open an issue right away, these are treated as top priority.
