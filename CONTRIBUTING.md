# Contributing to OmaWM

OmaWM is a fork of [GlazeWM](https://github.com/glzr-io/glazewm) that brings Omarchy's Hyprland tiling to Windows. Issues and PRs go to [MichaelT025/glazewm](https://github.com/MichaelT025/glazewm), not to GlazeWM.

There are three ways to contribute:

1. **Opening issues**: if you've found a bug or have a feature request, open an issue to discuss it.

2. **Helping triage issues**: add details and suggestions to existing issues.

3. **Submitting PRs**: submit a PR that fixes a bug or implements a feature. A PR doesn't need a matching issue.

## Pull requests & dev workflow

### Setup

First fork, then clone the repo:

```shell
git clone git@github.com:your-username/glazewm.git
```

If not already installed, [install Rust](https://rustup.rs/), then run:

```shell
# `cargo build` will build all binaries and libraries.
# `cargo run` will run the default binary, which is configured to be the wm.
cargo build && cargo run
```

Exit GlazeWM or any other running build first, since only one window manager can run at a time.

Before opening a PR, run the same checks as CI:

```shell
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test -p wm
```

CI also runs clippy for macOS. To run it on Windows, add the target with `rustup target add aarch64-apple-darwin`, then run `cargo clippy --target aarch64-apple-darwin --all-targets --all-features -- -D warnings`.

PR titles follow [Conventional Commits](https://www.conventionalcommits.org), such as `fix: keep window size when minimizing`. Push to your fork and open a pull request against the `main` branch of MichaelT025/glazewm. Keep each PR to a single feature or fix so it's easy to review.

### Fixes from GlazeWM

To bring in changes from GlazeWM, add it as the `upstream` remote and merge its `main`:

```shell
git remote add upstream https://github.com/glzr-io/glazewm.git
git fetch upstream
git merge upstream/main
```

A fix to code that OmaWM shares with GlazeWM may also be useful to GlazeWM. Open it there separately, after checking their [contributing guide](https://github.com/glzr-io/glazewm/blob/main/CONTRIBUTING.md).

### Tips

If using VSCode, it's recommended to use the [Rust Analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer) extension. Get automatic linting by adding this to your VSCode's `settings.json`:

```json
{
  "rust-analyzer.check.command": "clippy"
}
```

## Codebase overview

Knowledge of the entire codebase should never be required to make changes. The following should hopefully help with understanding a particular part of the codebase.

### Crates

OmaWM is organized into several Rust crates. The binaries still use GlazeWM's names:

- `wm` (bin): Main application, which implements the core window management logic.
  - Gets installed to `C:\Program Files\glzr.io\glazewm.exe`.
- `wm-cli` (bin/lib): CLI for interacting with the main application.
  - Gets installed to `C:\Program Files\glzr.io\cli\glazewm.exe`. This is added to `$PATH` by default.
- `wm-common` (lib): Shared types, utilities, and constants used across other crates.
- `wm-ipc-client` (lib): WebSocket client library for IPC with the main application.
- `wm-platform` (lib): Wrappers over platform-specific API's - other crates don't interact directly with the Windows and macOS API's.
- `wm-watcher` (bin): Watchdog process that ensures proper cleanup when the main application exits.
  - Gets installed to `C:\Program Files\glzr.io\glazewm-watcher.exe`.

### Commands & events

OmaWM uses a command-event architecture. The state of the WM (stored in [`WmState`](packages/wm/src/wm_state.rs)) is modified via [commands](packages/wm/src/commands) and [events](packages/wm/src/events).

- Commands are run as a result of keybindings, IPC calls, the CLI (which calls IPC internally), or by being called from another command. Most commands are just for internal use and might not have a public-facing API.
- Events arise from the Windows platform (e.g. a window being created, destroyed, focused, etc.). Each of these events have a handler that then modifies the WM state.

Commands and events are processed in a loop in `start_wm` in [`main.rs`](packages/wm/src/main.rs).

## Container tree

Windows in OmaWM are organized within a tree hierarchy with the following "container" types:

- Root
- Monitors (physical displays)
- Workspaces (virtual groups of windows)
- Split containers (for tiling layouts)
- Windows (application windows)

Here's an example container tree:

```
                                            Root
                                             |
                            +----------------+----------------+
                            |                                 |
                        Monitor 1                         Monitor 2
                            |                                 |
                   +--------+--------+                        |
                   |                 |                        |
               Workspace 1       Workspace 2             Workspace 3
               [horizontal]      [vertical]              [horizontal]
                   |                 |                        |
                   |                 |                        |
              +----+----+      Tiling Window            +-----+-----+
              |         |        (Spotify)              |           |
        Tiling Window   |                       Tiling Window  Floating Window
         (Terminal)     |                         (Discord)       (Slack)
                        |
                        |
                  Split Container
                    [vertical]
                        |
                   +----+----+
                   |         |
           Tiling Window  Tiling Window
             (Chrome)      (VS Code)
```

Windows can be either tiling (nested within split containers) or non-tiling (floating, minimized, maximized, or fullscreen). Non-tiling windows are always direct children of a workspace. Split containers can only have windows as children, and must have at least one child window.
