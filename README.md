<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-light.png">
    <img src="assets/wordmark-dark.png" alt="Cachevane" width="420">
  </picture>
</p>

<p align="center"><em>Find and safely clean the caches, dependencies and build folders that developer machines pile up, in one place.</em></p>

Developer machines quietly collect tens of gigabytes: `node_modules` in forgotten projects, `target` and `.next` build folders, npm / pip / Composer / Gradle caches, editor caches, AI model downloads, chat session logs. Cachevane finds them, shows how big they are and how risky deleting them is, and cleans what you choose.

- **Developer aware.** Knows Node, PHP / Laravel, Python, .NET, JVM, Rust, Go, Flutter / iOS, editors (VS Code, Cursor, JetBrains), AI tools (Claude, Gemini CLI, Codex CLI, Ollama, LM Studio, Hugging Face) and more.
- **Rules are data.** Every cache is described in a small TOML file under [`rules/`](rules). Adding support for a new tool needs no Rust. See [CONTRIBUTING.md](CONTRIBUTING.md).
- **Fully offline.** Cachevane never connects to the network. No telemetry, no update checks.

![Cachevane desktop app showing build folders and dependencies found in a projects folder](assets/screenshot.png)

## Example

```text
$ cachevane scan --global
      SIZE  SAFETY      AGE  WHAT                               PATH
    2.1 GB  danger        -  Docker Desktop disk image (report only) C:\Users\me\AppData\Local\Docker\wsl
    1.9 GB  caution       -  Hugging Face model cache           C:\Users\me\.cache\huggingface\hub
    1.6 GB  safe          -  npx cache                          C:\Users\me\AppData\Local\npm-cache\_npx
    1.1 GB  safe          -  pip cache                          C:\Users\me\AppData\Local\pip\cache
       …
Total cleanable: 9.9 GB in 28 items
  safe     7.3 GB
  caution  2.3 GB
  danger   213.2 MB
```

## Usage

```sh
cachevane scan ~/projects                 # project folders under a path
cachevane scan --global                   # global caches (npm, pip, VS Code, AI tools …)
cachevane scan --all                      # global caches + every fixed local disk
cachevane scan ~/projects --older-than 90 --min-size 200MB

cachevane clean ~/projects --dry-run      # preview only
cachevane clean ~/projects                # asks before deleting; safe items only
cachevane clean --global --level caution  # also include caution items
cachevane clean --global --rule npm-cache --yes

cachevane rules                           # every known rule
```

## Safety

Nothing is ever deleted without a preview and a confirmation.

| Level | Meaning | Default handling |
|---|---|---|
| `safe` | Rebuilt automatically, no data loss | Included by `clean`, deleted permanently |
| `caution` | Rebuilt, but slow to download or build again (models, Gradle, venvs) | Only with `--level caution` |
| `danger` | May contain your data (chat sessions) | Only with `--level danger`; **always moved to the trash**; you must type `delete` |

Why permanent by default for `safe`? Moving a 2 GB `node_modules` to the Recycle Bin frees no space and can take minutes. Use `--trash` if you prefer it anyway.

Guarantees, enforced in code and covered by tests:

- **Every path is checked right before deletion**: it must be inside the folder its rule allows, it must not be a symlink or junction, and disk roots, your home folder, Desktop / Documents / Downloads, AppData, Temp itself, Windows, Program Files and system folders are always refused.
- **Markers**: `node_modules` only counts next to a `package.json`, `vendor` next to `composer.json`, `.venv` only with a `pyvenv.cfg` inside, and so on.
- **Git aware**: folders that contain files tracked by git (e.g. a committed `vendor`) are never suggested.
- **Installed apps are left alone**: `node_modules` inside AppData, editor extension folders and tool caches are not treated as projects.
- **Running apps**: caches of an app that is open (VS Code, Cursor, JetBrains, Claude …) are skipped.
- **Tool commands first**: `npm cache clean --force`, `composer clear-cache`, `go clean -cache` … are used when available.
- **Report only**: Docker Desktop and WSL disk images are shown with instructions to shrink them, never deleted.
- **OneDrive online-only files are never read**, since reading would download them.
- **Recent files are kept**: Temp files from the last 2 days, active session files.
- **Local log** of every clean: `%LOCALAPPDATA%\cachevane\clean.log` (Windows), `~/.local/share/cachevane/clean.log` (Linux), `~/Library/Application Support/cachevane/clean.log` (macOS).

## Install

### Download (Windows)

Get the latest version from [Releases](https://github.com/azizcakmk/cachevane/releases/latest):

| File | What it is |
|---|---|
| `Cachevane_x.y.z_x64-setup.exe` | Desktop app installer |
| `cachevane-app.exe` | Desktop app, portable (no install) |
| `cachevane.exe` | Command line tool |
| `SHA256SUMS.txt` | Checksums to verify the downloads |

The files are not code signed yet, so Windows SmartScreen may show "Windows protected your PC". Click **More info → Run anyway**. You can check a file against `SHA256SUMS.txt` with `certutil -hashfile <file> SHA256`.

The desktop app needs the Microsoft Edge WebView2 runtime, which is part of Windows 10 and 11. The installer adds it if it is missing.

macOS and Linux builds are not published yet; build from source below.

### Build from source

With [Rust](https://rustup.rs):

```sh
git clone https://github.com/azizcakmk/cachevane.git
cd cachevane
cargo build --release -p cachevane
./target/release/cachevane --help
```

Desktop app (needs [Node.js](https://nodejs.org) too):

```sh
cd app
npm ci
npx tauri build --no-bundle
../target/release/cachevane-app
```

Windows needs the "Desktop development with C++" workload of Visual Studio (Build Tools) for the linker.

## Project layout

```text
crates/core   all logic: rules, scanning, safety checks, cleaning (library)
crates/cli    the `cachevane` command line tool (thin layer over core)
app/          the desktop app: Tauri 2 + Svelte 5 (thin layer over core)
rules/        TOML rule files, embedded into the binary at build time
```

The desktop app is about 10 MB and uses the system WebView. It has no
network access: the page's Content Security Policy only allows its own
files, and the UI can only send ids of scanned items to clean, never paths.

## Status

Early but usable, from the command line or the desktop app. Windows is the main target; macOS and Linux are supported by the code and rules, with fewer rules verified there. Rules marked `*` (unverified) have not been checked on a real machine yet; reports and fixes are welcome.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
