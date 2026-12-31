<div align="center">

# OmaWM

**Omarchy's Hyprland tiling, on Windows.**

OmaWM is a tiling window manager for Windows that works like the Hyprland setup in [Omarchy](https://omarchy.org). New windows split the focused window in half, you drag windows with a modifier key, and a scratchpad and keybinding menu are built in. It's a fork of [GlazeWM](https://github.com/glzr-io/glazewm).

OmaWM is an unofficial community project. It isn't affiliated with Omarchy, 37signals or glzr.io.

[Features](#features) •
[Differences from Omarchy](#differences-from-omarchy) •
[Installation](#installation) •
[Config documentation](#config-documentation) •
[FAQ](#faq) •
[Contributing](CONTRIBUTING.md)

</div>

## Features

These are the parts of Omarchy's Hyprland config that OmaWM covers, and the OmaWM option or command for each.

| In Omarchy | In OmaWM |
| --- | --- |
| Dwindle tiling: a new window takes half of the focused window, split along its longer side | `window_behavior.tiling_layout: 'dwindle'` |
| Super+Shift+arrows swaps two windows and keeps the layout | `swap --direction <left\|right\|up\|down>` |
| Super+J turns a split between side by side and stacked | `toggle-tiling-direction` |
| Super+drag moves a window, Super+right-drag resizes it | `window_behavior.mouse_drag_modifier` |
| Super+S shows the scratchpad, Super+Alt+S sends a window to it | `toggle-scratchpad`, `move-to-scratchpad` |
| Super+K shows a searchable list of keybindings | `wm-toggle-keybindings` |
| Workspaces 1 to 10 | `focus --workspace <name>`, `move --workspace <name>` |

OmaWM also has everything GlazeWM has, including multi-monitor support, window rules, gaps, borders and binding modes.

These parts of Omarchy are missing:

- Window groups (Super+G).
- Switching the layout of a single workspace (Super+L).
- Omarchy's themes, status bar, launcher and menus. [Zebar](https://github.com/glzr-io/zebar) works as a status bar, since OmaWM keeps GlazeWM's IPC.

## Differences from Omarchy

- **Alt instead of Super.** Windows reserves many Windows key shortcuts, such as Win+L and Win+Tab. Bind Omarchy's Super shortcuts to Alt instead. The default config still uses GlazeWM's i3-style keybindings, so you'll need to add Omarchy-style bindings yourself.
- **Fullscreen.** On Omarchy, Hyprland tells an app that it's fullscreen, and the app hides its toolbars. Windows has no way to do that, so `toggle-fullscreen` only resizes the window. With `--maximized`, the window is also maximized, so its maximize button turns into a restore button. For an app's own fullscreen mode, use the app's shortcut, such as F11 in a browser.
- **Windows of admin apps.** Windows doesn't let a regular app move the windows of apps that run as administrator. OmaWM leaves those windows alone, so they float and don't tile. OmaWM's shortcuts also don't work while such a window has focus. A build signed with UI access can manage them.

## Installation

Download `OmaWM-<version>-x64.zip` from the [latest release](https://github.com/MichaelT025/glazewm/releases) and extract it to a folder such as `%localappdata%\Programs\OmaWM`. Run `omawm.exe`, then turn on "Run on system startup" in its tray menu if you want it to start when you sign in. Exit GlazeWM first if it's running, since only one window manager can run at a time. The release isn't code-signed, so Windows SmartScreen may warn you the first time you run it.

To build it from source instead, use [Rust](https://rustup.rs/):

```sh
git clone https://github.com/MichaelT025/glazewm.git omawm
cd omawm
cargo build --locked --release --workspace
```

Then run `target\release\omawm.exe`.

The config folder, environment variable and IPC port still use GlazeWM's names and values: `%userprofile%\.glzr\glazewm\config.yaml`, `GLAZEWM_CONFIG_PATH` and port 6123. An existing GlazeWM config keeps working, and so does Zebar.

OmaWM is developed and tested on Windows only. GlazeWM's macOS support is still in the code, but OmaWM's features aren't tested there, and dragging windows with a modifier key doesn't work on macOS.

## Default keybindings

On first launch, OmaWM can generate a default config. The [default config](resources/assets/sample-config.yaml) lists every keybinding with a comment that explains it. Press `lwin+k` to search the keybindings of your current config.

## Config documentation

The [default config](resources/assets/sample-config.yaml) file is generated at `%userprofile%\.glzr\glazewm\config.yaml`.

To use a different config file location, launch the OmaWM executable with the CLI argument `--config="..."`, like so:

```sh
./omawm.exe start --config="C:\<PATH_TO_CONFIG>\config.yaml"
```

Or pass a value for the `GLAZEWM_CONFIG_PATH` environment variable:

```sh
setx GLAZEWM_CONFIG_PATH "C:\<PATH_TO_CONFIG>\config.yaml"
```

A custom path also lets you give the config file a different name, such as `omawm.yaml`.

### Config: General

```yaml
general:
  # Commands to run when the WM has started (e.g. to run a script or launch
  # another application).
  startup_commands: []

  # Commands to run just before the WM is shutdown.
  shutdown_commands: []

  # Commands to run after the WM config has reloaded.
  config_reload_commands: []

  # Whether to automatically focus windows underneath the cursor.
  focus_follows_cursor: false

  # Whether to switch back and forth between the previously focused
  # workspace when focusing the current workspace.
  toggle_workspace_on_refocus: false

  cursor_jump:
    # Whether to automatically move the cursor on the specified trigger.
    enabled: true

    # Trigger for cursor jump:
    # - 'monitor_focus': Jump when focus changes between monitors.
    # - 'window_focus': Jump when focus changes between windows.
    trigger: "monitor_focus"
```

### Config: Keybindings

The available keyboard shortcuts can be customized via the `keybindings` option. A keybinding consists of one or more key combinations and one or more commands to run when pressed.

Use the alt key for keybindings where Omarchy uses Super. Windows reserves many Windows key shortcuts (e.g. `lwin+l`), and these can't be remapped.

```yaml
keybindings:
  # Command(s) to run.
  - commands: ["focus --workspace 1"]

    # Key combination(s) to trigger the keybinding.
    bindings: ["alt+1"]

  # Multiple commands can be run in a sequence (e.g. to move a window to a
  # workspace + focus workspace).
  - commands: ["move --workspace 1", "focus --workspace 1"]
    bindings: ["alt+shift+1"]
```

Use `description` to change the text that the keybinding viewer shows for a keybinding:

```yaml
keybindings:
  - commands: ["focus --workspace 1"]
    bindings: ["alt+1"]
    description: "Go to the browser"
```

Run the `wm-toggle-keybindings` command (bound to `lwin+k` in the default config) to show or hide the searchable keybinding viewer.

**Full list of keys that can be used for keybindings:**

<details>
<summary>Keys list</summary>

| Key                   | Description                                                               |
| --------------------- | ------------------------------------------------------------------------- |
| `a` - `z`             | Alphabetical letter keys                                                  |
| `0` - `9`             | Number keys                                                               |
| `numpad0` - `numpad9` | Numerical keypad keys                                                     |
| `f1` - `f24`          | Function keys                                                             |
| `shift`               | Either left or right SHIFT key                                            |
| `lshift`              | The left SHIFT key                                                        |
| `rshift`              | The right SHIFT key                                                       |
| `control`             | Either left or right CTRL key                                             |
| `lctrl`               | The left CTRL key                                                         |
| `rctrl`               | The right CTRL key                                                        |
| `alt`                 | Either left or right ALT key                                              |
| `lalt`                | The left ALT key                                                          |
| `ralt`                | The right ALT key                                                         |
| `lwin`                | The left ⊞ Windows logo key                                               |
| `rwin`                | The right ⊞ Windows logo key                                              |
| `space`               | The spacebar key                                                          |
| `escape`              | The ESCAPE key                                                            |
| `back`                | The BACKSPACE key                                                         |
| `tab`                 | The TAB key                                                               |
| `enter`               | The ENTER key                                                             |
| `left`                | The ← arrow key                                                           |
| `right`               | The → arrow key                                                           |
| `up`                  | The ↑ arrow key                                                           |
| `down`                | The ↓ arrow key                                                           |
| `num_lock`            | The NUM LOCK key                                                          |
| `scroll_lock`         | The SCROLL LOCK key                                                       |
| `caps_lock`           | The CAPS LOCK key                                                         |
| `page_up`             | The PAGE UP key                                                           |
| `page_down`           | The PAGE DOWN key                                                         |
| `insert`              | The INSERT key                                                            |
| `delete`              | The DELETE key                                                            |
| `end`                 | The END key                                                               |
| `home`                | The HOME key                                                              |
| `print_screen`        | The PRINT SCREEN key                                                      |
| `multiply`            | The `*` key (only on numpad)                                              |
| `add`                 | The `+` key (only on numpad)                                              |
| `subtract`            | The `-` key (only on numpad)                                              |
| `decimal`             | The DEL key (only on numpad)                                              |
| `divide`              | The `/` key (only on numpad)                                              |
| `volume_up`           | The volume up key                                                         |
| `volume_down`         | The volume down key                                                       |
| `volume_mute`         | The volume mute key                                                       |
| `media_next_track`    | The media next track key                                                  |
| `media_prev_track`    | The media prev track key                                                  |
| `media_stop`          | The media stop key                                                        |
| `media_play_pause`    | The media play/pause key                                                  |
| `oem_semicolon`       | The `;`/`:` key on a US standard keyboard (varies by keyboard)            |
| `oem_question`        | The `/`/`?` key on a US standard keyboard (varies by keyboard)            |
| `oem_tilde`           | The `` ` ``/`~` key on a US standard keyboard (varies by keyboard)        |
| `oem_open_brackets`   | The `[`/`{` key on a US standard keyboard (varies by keyboard)            |
| `oem_pipe`            | The `\`/`\|` key on a US standard keyboard (varies by keyboard)           |
| `oem_close_brackets`  | The `]`/`}` key on a US standard keyboard (varies by keyboard)            |
| `oem_quotes`          | The `'`/`"` key on a US standard keyboard (varies by keyboard)            |
| `oem_8`               | The `` ` ``/`¬` key on a UK keyboard (varies by keyboard)                 |
| `oem_102`             | The `\`/`\|` key next to left Shift on ISO keyboards (varies by keyboard) |
| `oem_plus`            | The `=`/`+` key on a US standard keyboard (varies by keyboard)            |
| `oem_comma`           | The `,`/`<` key on a US standard keyboard (varies by keyboard)            |
| `oem_minus`           | The `-`/`_` key on a US standard keyboard (varies by keyboard)            |
| `oem_period`          | The `.`/`>` key on a US standard keyboard (varies by keyboard)            |
| `muhenkan`            | The 無変換 (non-convert) key for Japanese keyboard layouts                |
| `henkan`              | The 変換 (convert) key for Japanese keyboard layouts                      |

</details>

If a key is not in the list above, it is likely still supported if you use its character in a keybinding (e.g. `alt+å` for the Norwegian Å character).

> German and US international keyboards treat the right-side alt key differently. For these keyboard layouts, use `ralt+ctrl` instead of `ralt` to bind the right-side alt key.

### Config: Gaps

The gaps between windows can be changed via the `gaps` property in the config file. Inner and outer gaps are set separately.

```yaml
gaps:
  # Gap between adjacent windows.
  inner_gap: "20px"

  # Gap between windows and the screen edge.
  outer_gap:
    top: "20px"
    right: "20px"
    bottom: "20px"
    left: "20px"
```

### Config: Workspaces

Workspaces need to be predefined via the `workspaces` property in the config file. A workspace is automatically assigned to each monitor on startup.

```yaml
workspaces:
  # This is the unique ID for the workspace. It's used in keybinding
  # commands, and is also the label shown in 3rd-party apps (e.g. Zebar) if
  # `display_name` is not provided.
  - name: "1"

    # Optional override for the workspace label used in 3rd-party apps.
    # Does not need to be unique.
    display_name: "Work"

    # Optionally force the workspace on a specific monitor if it exists.
    # 0 is your leftmost screen, 1 is the next one to the right, and so on.
    bind_to_monitor: 0

    # Optionally prevent workspace from being deactivated when empty.
    keep_alive: false
```

### Config: Window rules

Commands can be run when a window is first launched. This is useful for adding window-specific behaviors like always starting a window as fullscreen or assigning to a specific workspace.

Windows can be targeted by their process, class, and title. Multiple matching criteria can be used together to target a window more precisely.

```yaml
window_rules:
  - commands: ["move --workspace 1"]
    match:
      # Move browsers to workspace 1.
      - window_process: { regex: "msedge|brave|chrome" }

  - commands: ["ignore"]
    match:
      # Ignores any Zebar windows.
      - window_process: { equals: "zebar" }

      # Ignores picture-in-picture windows for browsers.
      # Note that *both* the title and class must match for the rule to run.
      - window_title: { regex: "[Pp]icture.in.[Pp]icture" }
        window_class: { regex: "Chrome_WidgetWin_1|MozillaDialogClass" }
```

### Config: Window effects

Visual effects can be applied to windows via the `window_effects` option. Currently, colored borders are the only effect available.

> Note: Window effects are exclusive to Windows 11.

```yaml
window_effects:
  # Visual effects to apply to the focused window.
  focused_window:
    # Highlight the window with a colored border.
    border:
      enabled: true
      color: "#0000ff"

  # Visual effects to apply to non-focused windows.
  other_windows:
    border:
      enabled: false
      color: "#d3d3d3"
```

### Config: Window behavior

The `window_behavior` config option sets how new tiling windows are placed, the modifier key for dragging windows, and the states that a window can be in (`tiling`, `floating`, `minimized`, and `fullscreen`).

```yaml
window_behavior:
  # New windows are created in this state whenever possible.
  # Allowed values: 'tiling', 'floating'.
  initial_state: "tiling"

  # How the position of new tiling windows is decided.
  # - 'manual': Add new windows next to the focused window in the current
  #   tiling direction. Change the direction with `toggle-tiling-direction`.
  # - 'dwindle': Split the focused window in half along its longest side,
  #   like Omarchy. `toggle-tiling-direction` turns the split that the
  #   window is part of.
  tiling_layout: "dwindle"

  # (Windows-only) Key to hold for dragging windows from anywhere inside the
  # window. Left-click moves the window and right-click resizes it.
  # Allowed values: 'alt', 'ctrl', 'shift', 'win'. Unset to disable.
  mouse_drag_modifier: "alt"

  # Sets the default options for when a new window is created. This also
  # changes the defaults for when the state change commands, like
  # `set-floating`, are used without any flags.
  state_defaults:
    floating:
      # Whether to center floating windows by default.
      centered: true

      # Whether to show floating windows as always on top.
      shown_on_top: false

    fullscreen:
      # Maximize the window if possible. If the window doesn't have a
      # maximize button, then it'll be made fullscreen normally instead.
      maximized: false
```

`tiling_layout` defaults to `manual`, and `mouse_drag_modifier` is unset by default. Set them as above to get Omarchy's behavior.

### Config: Binding modes

Binding modes are used to modify keybindings while OmaWM is running.

A binding mode can be enabled with `wm-enable-binding-mode --name <NAME>` and disabled with `wm-disable-binding-mode --name <NAME>`.

```yaml
binding_modes:
  # When enabled, the focused window can be resized via arrow keys or HJKL.
  - name: "resize"
    keybindings:
      - commands: ["resize --width -2%"]
        bindings: ["h", "left"]
      - commands: ["resize --width +2%"]
        bindings: ["l", "right"]
      - commands: ["resize --height +2%"]
        bindings: ["k", "up"]
      - commands: ["resize --height -2%"]
        bindings: ["j", "down"]
      # Press enter/escape to return to default keybindings.
      - commands: ["wm-disable-binding-mode --name resize"]
        bindings: ["escape", "enter"]
```

## FAQ

**Q: How do I run OmaWM on startup?**

Right-click the tray icon and select "Run on system startup".

**Q: How do I make new windows split like in Omarchy?**

Set `window_behavior.tiling_layout` to `dwindle`. Each new window then takes half of the focused window, split along its longer side, and closing a window gives its space back to its neighbour. Use `swap --direction <left|right|up|down>` rather than `move` to rearrange windows without changing the layout.

With the default `manual` layout, the tiling direction decides where the next window goes. Change it with `toggle-tiling-direction`. If the current window's direction is horizontal, the new window is placed to the right of it. If it is vertical, the new window is placed below it.

**Q: Can I move and resize windows by holding a key and dragging with the mouse?**

Yes, set `window_behavior.mouse_drag_modifier` to `alt`, `ctrl`, `shift`, or `win` (Windows-only). While holding the key, left-click moves and right-click resizes the window under the cursor. Dropping a tiling window on another one splits that window. While dragging is enabled, apps don't receive clicks made with the modifier held, such as Alt+click in VS Code.

**Q: Why is a window that's running as admin not tiled?**

Windows prevents regular apps from moving the windows of apps with higher privileges. OmaWM ignores such windows, unless it's a signed build with UI access.

**Q: Is there a scratchpad?**

Yes, the `move-to-scratchpad` command adds the focused window to the scratchpad and hides it. Use `toggle-scratchpad` to show or hide its windows on top of the current workspace. Tiling a window or moving it to a workspace removes it from the scratchpad.

```yaml
keybindings:
  - commands: ["toggle-scratchpad"]
    bindings: ["alt+s"]
  - commands: ["move-to-scratchpad"]
    bindings: ["alt+shift+s"]
```

**Q: How do I create a rule for `<insert application>`?**

To match a specific application, you need a command to execute and either the window's process name, title, or class name. For example, if you use Flow-Launcher and want to make the settings window float, you can do the following:

```yaml
window_rules:
  - commands: ["set-floating"]
    match:
      - window_process: { equals: "Flow.Launcher" }
        window_title: { equals: "Settings" }
```

Programs like Winlister or AutoHotkey's Window Spy can be useful for getting info about a window.

**Q: How can I ignore OmaWM's keybindings when `<insert application>` is focused?**

This isn't currently supported. However, the keybinding `alt+shift+p` in the default config disables all other keybindings until `alt+shift+p` is pressed again.

## Credits and license

OmaWM is based on [GlazeWM](https://github.com/glzr-io/glazewm) by glzr.io and its contributors. It has been modified from GlazeWM since December 2026, and the git history lists every change. Its tiling and keybindings follow [Omarchy](https://github.com/omacom/omarchy)'s Hyprland config.

Like GlazeWM, OmaWM is licensed under the [GNU General Public License v3.0](LICENSE.md).
