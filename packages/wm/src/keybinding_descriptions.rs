use wm_common::{
  InvokeCommand, InvokeFocusCommand, InvokeMoveCommand,
  InvokePositionCommand, InvokeResizeCommand, KeybindingConfig,
  ParsedConfig, TilingDirection, TitleBarVisibility,
};
use wm_platform::{
  Color, Direction, Key, KeybindingViewerContent, KeybindingViewerRow,
  KeybindingViewerSection, LengthUnit, LengthValue,
};

/// Section that a keybinding belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SectionKind {
  Windows,
  Layout,
  Workspaces,
  Apps,
  GlazeWm,
}

/// Builds the content shown in the keybinding viewer from the parsed
/// config.
pub fn keybinding_viewer_content(
  config: &ParsedConfig,
  accent_color: Color,
) -> KeybindingViewerContent {
  let mut windows_rows = Vec::new();
  let mut layout_rows = Vec::new();
  let mut workspace_rows = Vec::new();
  let mut apps_rows = Vec::new();
  let mut glazewm_rows = Vec::new();

  for keybinding in &config.keybindings {
    let Some(first_command) = keybinding.commands.first() else {
      continue;
    };
    let Some(row) = keybinding_row(keybinding) else {
      continue;
    };

    match command_section(first_command) {
      SectionKind::Windows => windows_rows.push(row),
      SectionKind::Layout => layout_rows.push(row),
      SectionKind::Workspaces => workspace_rows.push(row),
      SectionKind::Apps => apps_rows.push(row),
      SectionKind::GlazeWm => glazewm_rows.push(row),
    }
  }

  let mut mode_rows = Vec::with_capacity(config.binding_modes.len());
  for mode in &config.binding_modes {
    let rows = mode
      .keybindings
      .iter()
      .filter_map(keybinding_row)
      .collect::<Vec<_>>();
    mode_rows.push(rows);
  }

  let mut sections = Vec::new();
  let fixed_sections = [
    ("Windows", windows_rows),
    ("Layout", layout_rows),
    ("Workspaces", workspace_rows),
    ("Apps", apps_rows),
    ("GlazeWM", glazewm_rows),
  ];

  for (title, rows) in fixed_sections {
    let rows = collapse_rows(&rows);
    if !rows.is_empty() {
      sections.push(KeybindingViewerSection {
        title: title.to_string(),
        rows,
      });
    }
  }

  for (mode, rows) in config.binding_modes.iter().zip(mode_rows) {
    let rows = collapse_rows(&rows);
    if rows.is_empty() {
      continue;
    }

    let title = mode
      .display_name
      .clone()
      .unwrap_or_else(|| format!("{} mode", capitalize_first(&mode.name)));
    sections.push(KeybindingViewerSection { title, rows });
  }

  KeybindingViewerContent {
    accent_color,
    sections,
  }
}

/// Converts a keybinding config into a row for the keybinding viewer.
fn keybinding_row(
  keybinding: &KeybindingConfig,
) -> Option<KeybindingViewerRow> {
  if keybinding.commands.is_empty() {
    return None;
  }

  let description = match &keybinding.description {
    Some(description) if !description.is_empty() => description.clone(),
    _ => description_for_commands(&keybinding.commands),
  };

  let bindings = keybinding
    .bindings
    .iter()
    .map(|binding| binding_labels(binding.keys()))
    .collect();

  Some(KeybindingViewerRow {
    bindings,
    description,
  })
}

/// Builds the description for a keybinding's commands.
fn description_for_commands(commands: &[InvokeCommand]) -> String {
  if let Some(description) = move_and_focus_workspace_description(commands)
  {
    return description;
  }

  match commands.first() {
    Some(command) => command_description(command),
    None => "No command".to_string(),
  }
}

/// Returns the description for the paired move and focus workspace
/// commands.
fn move_and_focus_workspace_description(
  commands: &[InvokeCommand],
) -> Option<String> {
  let [InvokeCommand::Move(move_args), InvokeCommand::Focus(focus_args)] =
    commands
  else {
    return None;
  };

  let workspace = move_args.workspace.as_ref()?;
  if focus_args.workspace.as_ref() != Some(workspace) {
    return None;
  }

  Some(format!("Move window to workspace {workspace}"))
}

/// Builds the description for a single command.
#[allow(clippy::too_many_lines)]
fn command_description(command: &InvokeCommand) -> String {
  match command {
    InvokeCommand::AdjustBorders(_) => "Adjust window borders".to_string(),
    InvokeCommand::Close => "Close window".to_string(),
    InvokeCommand::Focus(args) => focus_description(args),
    InvokeCommand::Ignore => "Ignore window".to_string(),
    InvokeCommand::Move(args) => move_description(args),
    InvokeCommand::MoveWorkspace { direction } => {
      move_workspace_description(direction)
    }
    InvokeCommand::Position(args) => position_description(args),
    InvokeCommand::Resize(args) => resize_description(args),
    InvokeCommand::UpdateWorkspaceConfig { workspace, .. } => {
      match workspace {
        Some(name) => format!("Update workspace {name} config"),
        None => "Update workspace config".to_string(),
      }
    }
    InvokeCommand::SetFloating { .. } => {
      "Make window floating".to_string()
    }
    InvokeCommand::SetFullscreen { .. } => {
      "Make window fullscreen".to_string()
    }
    InvokeCommand::SetMinimized | InvokeCommand::ToggleMinimized => {
      "Minimize window".to_string()
    }
    InvokeCommand::SetTiling => "Make window tiling".to_string(),
    InvokeCommand::SetTitleBarVisibility { visibility } => {
      match visibility {
        TitleBarVisibility::Shown => "Show title bar".to_string(),
        TitleBarVisibility::Hidden => "Hide title bar".to_string(),
      }
    }
    InvokeCommand::SetTransparency(_) => {
      "Change window transparency".to_string()
    }
    InvokeCommand::ShellExec { command, .. } => {
      shell_exec_description(&command.join(" "))
    }
    InvokeCommand::Size(args) => size_description(args),
    InvokeCommand::Swap { direction } => {
      format!("Swap window {}", direction_label(direction))
    }
    InvokeCommand::ToggleFloating { .. } => "Toggle floating".to_string(),
    InvokeCommand::ToggleFullscreen { .. } => {
      "Toggle fullscreen".to_string()
    }
    InvokeCommand::ToggleTiling => "Toggle tiling".to_string(),
    InvokeCommand::MoveToScratchpad => "Move to scratchpad".to_string(),
    InvokeCommand::ToggleScratchpad => {
      "Show or hide scratchpad".to_string()
    }
    InvokeCommand::ToggleTilingDirection => {
      "Change split direction".to_string()
    }
    InvokeCommand::SetTilingDirection { tiling_direction } => {
      match tiling_direction {
        TilingDirection::Horizontal => "Set horizontal split".to_string(),
        TilingDirection::Vertical => "Set vertical split".to_string(),
      }
    }
    InvokeCommand::WmCycleFocus { .. } => {
      "Cycle focus between window types".to_string()
    }
    InvokeCommand::WmDisableBindingMode { name } => {
      format!("Leave {name} mode")
    }
    InvokeCommand::WmEnableBindingMode { name } => {
      format!("Enter {name} mode")
    }
    InvokeCommand::WmExit => "Exit GlazeWM".to_string(),
    InvokeCommand::WmRedraw => "Redraw all windows".to_string(),
    InvokeCommand::WmReloadConfig => "Reload config".to_string(),
    InvokeCommand::WmTogglePause => "Pause or resume GlazeWM".to_string(),
    InvokeCommand::WmToggleKeybindings => "Show keybindings".to_string(),
  }
}

/// Builds the description for a `focus` command.
fn focus_description(args: &InvokeFocusCommand) -> String {
  if let Some(direction) = &args.direction {
    return format!("Focus {}", direction_label(direction));
  }
  if args.container_id.is_some() {
    return "Focus window by ID".to_string();
  }
  if let Some(direction) = &args.workspace_in_direction {
    return format!("Focus workspace {}", relative_label(direction));
  }
  if let Some(workspace) = &args.workspace {
    return format!("Focus workspace {workspace}");
  }
  if let Some(monitor) = args.monitor {
    return format!("Focus monitor {monitor}");
  }
  if args.next_active_workspace {
    return "Focus next active workspace".to_string();
  }
  if args.prev_active_workspace {
    return "Focus previous active workspace".to_string();
  }
  if args.next_workspace {
    return "Focus next workspace".to_string();
  }
  if args.prev_workspace {
    return "Focus previous workspace".to_string();
  }
  if args.next_active_workspace_on_monitor {
    return "Focus next active workspace on monitor".to_string();
  }
  if args.prev_active_workspace_on_monitor {
    return "Focus previous active workspace on monitor".to_string();
  }
  if args.recent_workspace {
    return "Focus last used workspace".to_string();
  }

  "Focus window".to_string()
}

/// Builds the description for a `move` command.
fn move_description(args: &InvokeMoveCommand) -> String {
  if let Some(direction) = &args.direction {
    return format!("Move window {}", direction_label(direction));
  }
  if let Some(direction) = &args.workspace_in_direction {
    return format!(
      "Move window to workspace {}",
      relative_label(direction)
    );
  }
  if let Some(workspace) = &args.workspace {
    return format!("Move window to workspace {workspace}");
  }
  if args.next_active_workspace {
    return "Move window to next active workspace".to_string();
  }
  if args.prev_active_workspace {
    return "Move window to previous active workspace".to_string();
  }
  if args.next_workspace {
    return "Move window to next workspace".to_string();
  }
  if args.prev_workspace {
    return "Move window to previous workspace".to_string();
  }
  if args.next_active_workspace_on_monitor {
    return "Move window to next active workspace on monitor".to_string();
  }
  if args.prev_active_workspace_on_monitor {
    return "Move window to previous active workspace on monitor"
      .to_string();
  }
  if args.recent_workspace {
    return "Move window to last used workspace".to_string();
  }

  "Move window".to_string()
}

/// Builds the description for a `move-workspace` command.
fn move_workspace_description(direction: &Direction) -> String {
  let monitor = match direction {
    Direction::Left => "left monitor",
    Direction::Right => "right monitor",
    Direction::Up => "upper monitor",
    Direction::Down => "lower monitor",
  };
  format!("Move workspace to {monitor}")
}

/// Builds the description for a `position` command.
fn position_description(args: &InvokePositionCommand) -> String {
  if args.centered {
    return "Center window".to_string();
  }

  match (args.x_pos, args.y_pos) {
    (Some(x), Some(y)) => format!("Move window to {x}, {y}"),
    (Some(x), None) => format!("Move window to x {x}"),
    (None, Some(y)) => format!("Move window to y {y}"),
    (None, None) => "Move window".to_string(),
  }
}

/// Builds the description for a `resize` command.
fn resize_description(args: &InvokeResizeCommand) -> String {
  let mut parts = Vec::new();
  if let Some(width) = &args.width {
    parts.push(resize_part("width", width));
  }
  if let Some(height) = &args.height {
    parts.push(resize_part("height", height));
  }

  let description = join_sentence_parts(parts);
  if description.is_empty() {
    "Resize window".to_string()
  } else {
    description
  }
}

/// Builds the description for one dimension of a `resize` command.
fn resize_part(dimension: &str, value: &LengthValue) -> String {
  if value.amount < 0.0 {
    format!("Decrease {dimension} by {}", format_length(value, true))
  } else if value.amount > 0.0 {
    format!("Increase {dimension} by {}", format_length(value, true))
  } else {
    format!("Change {dimension} by {}", format_length(value, true))
  }
}

/// Builds the description for a `size` command.
fn size_description(args: &InvokeResizeCommand) -> String {
  let mut parts = Vec::new();
  if let Some(width) = &args.width {
    parts.push(format!("Set width to {}", format_length(width, false)));
  }
  if let Some(height) = &args.height {
    parts.push(format!("Set height to {}", format_length(height, false)));
  }

  let description = join_sentence_parts(parts);
  if description.is_empty() {
    "Size window".to_string()
  } else {
    description
  }
}

/// Formats a length value with its unit.
fn format_length(value: &LengthValue, absolute: bool) -> String {
  let raw_amount = if absolute {
    value.amount.abs()
  } else {
    value.amount
  };

  let (amount, suffix) = match value.unit {
    LengthUnit::Percentage => (raw_amount * 100.0, "%"),
    LengthUnit::Pixel => (raw_amount, "px"),
  };

  let rounded = (amount * 100.0).round() / 100.0;
  format!("{rounded}{suffix}")
}

/// Joins sentence parts with `and`, lowercasing the start of later parts.
fn join_sentence_parts(mut parts: Vec<String>) -> String {
  match parts.len() {
    0 => String::new(),
    1 => parts.remove(0),
    _ => {
      let first = parts.remove(0);
      let rest = parts
        .into_iter()
        .map(|part| lowercase_first(&part))
        .collect::<Vec<_>>()
        .join(" and ");
      format!("{first} and {rest}")
    }
  }
}

/// Returns the lowercase label for a direction.
fn direction_label(direction: &Direction) -> &'static str {
  match direction {
    Direction::Left => "left",
    Direction::Right => "right",
    Direction::Up => "up",
    Direction::Down => "down",
  }
}

/// Returns the label for something that lies in a given direction.
fn relative_label(direction: &Direction) -> &'static str {
  match direction {
    Direction::Left => "to the left",
    Direction::Right => "to the right",
    Direction::Up => "above",
    Direction::Down => "below",
  }
}

/// Builds the description for a `shell-exec` command.
///
/// Long commands are shortened to the name of the file that they end with,
/// since the end of a long path would otherwise be cut off.
fn shell_exec_description(command: &str) -> String {
  const MAX_CHARS: usize = 48;

  if command.is_empty() {
    return "Run command".to_string();
  }

  if command.chars().count() > MAX_CHARS {
    let file_name = command
      .trim_end_matches(['"', '\''])
      .rsplit(['\\', '/'])
      .next()
      .filter(|name| name.contains('.') && !name.contains(' '));

    if let Some(file_name) = file_name {
      return format!("Open {file_name}");
    }
  }

  format!("Run {}", truncate_command(command, MAX_CHARS))
}

/// Truncates a command string to a maximum number of characters.
fn truncate_command(command: &str, max_chars: usize) -> String {
  if command.chars().count() <= max_chars {
    command.to_string()
  } else {
    let prefix = command
      .chars()
      .take(max_chars.saturating_sub(3))
      .collect::<String>();
    format!("{prefix}...")
  }
}

/// Determines which section a command belongs to.
fn command_section(command: &InvokeCommand) -> SectionKind {
  match command {
    InvokeCommand::Focus(args) => {
      let is_workspace = args.workspace_in_direction.is_some()
        || args.workspace.is_some()
        || args.monitor.is_some()
        || args.next_active_workspace
        || args.prev_active_workspace
        || args.next_workspace
        || args.prev_workspace
        || args.next_active_workspace_on_monitor
        || args.prev_active_workspace_on_monitor
        || args.recent_workspace;

      if is_workspace {
        SectionKind::Workspaces
      } else {
        SectionKind::Windows
      }
    }
    InvokeCommand::Move(args) => {
      let is_workspace = args.workspace_in_direction.is_some()
        || args.workspace.is_some()
        || args.next_active_workspace
        || args.prev_active_workspace
        || args.next_workspace
        || args.prev_workspace
        || args.next_active_workspace_on_monitor
        || args.prev_active_workspace_on_monitor
        || args.recent_workspace;

      if is_workspace {
        SectionKind::Workspaces
      } else {
        SectionKind::Windows
      }
    }
    InvokeCommand::MoveWorkspace { .. }
    | InvokeCommand::UpdateWorkspaceConfig { .. } => {
      SectionKind::Workspaces
    }
    InvokeCommand::Resize(_)
    | InvokeCommand::ToggleTilingDirection
    | InvokeCommand::SetTilingDirection { .. } => SectionKind::Layout,
    InvokeCommand::ShellExec { .. } => SectionKind::Apps,
    InvokeCommand::WmDisableBindingMode { .. }
    | InvokeCommand::WmEnableBindingMode { .. }
    | InvokeCommand::WmExit
    | InvokeCommand::WmRedraw
    | InvokeCommand::WmReloadConfig
    | InvokeCommand::WmTogglePause
    | InvokeCommand::WmToggleKeybindings => SectionKind::GlazeWm,
    InvokeCommand::AdjustBorders(_)
    | InvokeCommand::Close
    | InvokeCommand::Ignore
    | InvokeCommand::Position(_)
    | InvokeCommand::SetFloating { .. }
    | InvokeCommand::SetFullscreen { .. }
    | InvokeCommand::SetMinimized
    | InvokeCommand::SetTiling
    | InvokeCommand::SetTitleBarVisibility { .. }
    | InvokeCommand::SetTransparency(_)
    | InvokeCommand::Size(_)
    | InvokeCommand::ToggleFloating { .. }
    | InvokeCommand::ToggleFullscreen { .. }
    | InvokeCommand::ToggleMinimized
    | InvokeCommand::ToggleTiling
    | InvokeCommand::Swap { .. }
    | InvokeCommand::MoveToScratchpad
    | InvokeCommand::ToggleScratchpad
    | InvokeCommand::WmCycleFocus { .. } => SectionKind::Windows,
  }
}

/// Converts a keybinding's keys into ordered, readable labels.
fn binding_labels(keys: &[Key]) -> Vec<String> {
  let mut sorted_keys = keys.to_vec();
  sorted_keys.sort_by_key(|key| key_rank(*key));
  sorted_keys.iter().map(|key| key_label(*key)).collect()
}

/// Returns the sort order for a key in a keybinding.
fn key_rank(key: Key) -> u8 {
  match key {
    Key::Win | Key::LWin | Key::RWin => 0,
    Key::Ctrl | Key::LCtrl | Key::RCtrl => 1,
    Key::Alt | Key::LAlt | Key::RAlt => 2,
    Key::Shift | Key::LShift | Key::RShift => 3,
    _ => 4,
  }
}

/// Returns the readable label for a key.
fn key_label(key: Key) -> String {
  let label = key.to_string();
  match label.as_str() {
    "lwin" | "rwin" | "win" => "Win".to_string(),
    "alt" | "lalt" | "ralt" => "Alt".to_string(),
    "ctrl" | "lctrl" | "rctrl" | "control" => "Ctrl".to_string(),
    "shift" | "lshift" | "rshift" => "Shift".to_string(),
    "left" => "←".to_string(),
    "right" => "→".to_string(),
    "up" => "↑".to_string(),
    "down" => "↓".to_string(),
    "enter" => "Enter".to_string(),
    "escape" => "Esc".to_string(),
    "space" => "Space".to_string(),
    "page_up" => "Page Up".to_string(),
    "oem_question" => "/".to_string(),
    "oem_comma" => ",".to_string(),
    "oem_period" => ".".to_string(),
    "oem_minus" => "-".to_string(),
    "oem_plus" => "=".to_string(),
    "oem_semicolon" => ";".to_string(),
    "oem_open_brackets" => "[".to_string(),
    "oem_close_brackets" => "]".to_string(),
    "oem_quotes" => "'".to_string(),
    "oem_tilde" => "`".to_string(),
    "oem_pipe" => "\\".to_string(),
    _ if label.chars().count() == 1
      && label.chars().all(|c| c.is_ascii_alphabetic()) =>
    {
      label.to_uppercase()
    }
    _ => title_case(&label),
  }
}

/// Converts a `snake_case` key label into title case.
fn title_case(label: &str) -> String {
  label
    .split('_')
    .filter(|word| !word.is_empty())
    .map(|word| {
      let mut chars = word.chars();
      match chars.next() {
        Some(first) => first
          .to_uppercase()
          .chain(chars.flat_map(char::to_lowercase))
          .collect::<String>(),
        None => String::new(),
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

/// Capitalizes the first character of a string.
fn capitalize_first(value: &str) -> String {
  let mut chars = value.chars();
  match chars.next() {
    Some(first) => first.to_uppercase().chain(chars).collect(),
    None => String::new(),
  }
}

/// Lowercases the first character of a string.
fn lowercase_first(value: &str) -> String {
  let mut chars = value.chars();
  match chars.next() {
    Some(first) => first.to_lowercase().chain(chars).collect(),
    None => String::new(),
  }
}

/// Whether a key label is a modifier key.
fn is_modifier_label(label: &str) -> bool {
  matches!(label, "Win" | "Ctrl" | "Alt" | "Shift")
}

/// Information needed to collapse a row into a digit range.
struct CollapseKey {
  modifiers: Vec<String>,
  digit: u32,
  prefix: String,
}

/// Extracts the collapse information from a row, if it can be collapsed.
fn collapse_key(row: &KeybindingViewerRow) -> Option<CollapseKey> {
  let [binding] = row.bindings.as_slice() else {
    return None;
  };

  let (modifiers, non_modifiers): (Vec<String>, Vec<String>) = binding
    .iter()
    .cloned()
    .partition(|label| is_modifier_label(label));

  let [key_label] = non_modifiers.as_slice() else {
    return None;
  };

  if key_label.chars().count() != 1
    || !key_label.chars().all(|c| c.is_ascii_digit())
  {
    return None;
  }

  let digit = key_label.parse::<u32>().ok()?;
  let prefix = row.description.strip_suffix(key_label.as_str())?;
  if prefix.is_empty() || prefix.ends_with(|c: char| c.is_ascii_digit()) {
    return None;
  }

  Some(CollapseKey {
    modifiers,
    digit,
    prefix: prefix.to_string(),
  })
}

/// Collapses runs of consecutive digit keybindings into a range.
fn collapse_rows(
  rows: &[KeybindingViewerRow],
) -> Vec<KeybindingViewerRow> {
  let mut collapsed = Vec::with_capacity(rows.len());
  let mut index = 0;

  while index < rows.len() {
    let Some(start) = collapse_key(&rows[index]) else {
      collapsed.push(rows[index].clone());
      index += 1;
      continue;
    };

    let mut end = index;
    let mut end_digit = start.digit;

    while end + 1 < rows.len() {
      let Some(next) = collapse_key(&rows[end + 1]) else {
        break;
      };
      if next.modifiers != start.modifiers
        || next.prefix != start.prefix
        || next.digit != end_digit + 1
      {
        break;
      }

      end += 1;
      end_digit = next.digit;
    }

    let run_length = end - index + 1;
    if run_length >= 3 {
      let range = format!("{}-{}", start.digit, end_digit);
      let mut binding = start.modifiers.clone();
      binding.push(range.clone());

      collapsed.push(KeybindingViewerRow {
        bindings: vec![binding],
        description: format!("{}{}", start.prefix, range),
      });
      index = end + 1;
    } else {
      collapsed.push(rows[index].clone());
      index += 1;
    }
  }

  collapsed
}

#[cfg(test)]
mod tests {
  use std::fmt::Write;

  use super::*;

  /// Test accent color used for viewer content.
  const TEST_ACCENT_COLOR: Color = Color {
    r: 140,
    g: 190,
    b: 255,
    a: 255,
  };

  /// Parses a YAML string into a [`ParsedConfig`].
  fn parse_config(yaml: &str) -> ParsedConfig {
    serde_yaml::from_str(yaml).expect("Failed to parse test config.")
  }

  /// Parses a command string into an [`InvokeCommand`].
  fn parse_command(command: &str) -> InvokeCommand {
    serde_yaml::from_str(&format!("\"{command}\""))
      .expect("Failed to parse test command.")
  }

  /// Returns all rows of a section with the given title.
  fn section_rows<'a>(
    content: &'a KeybindingViewerContent,
    title: &str,
  ) -> &'a [KeybindingViewerRow] {
    content
      .sections
      .iter()
      .find(|section| section.title == title)
      .map_or(&[], |section| section.rows.as_slice())
  }

  #[test]
  fn test_descriptions_for_commands() {
    let cases = [
      ("focus --direction left", "Focus left"),
      ("focus --workspace 3", "Focus workspace 3"),
      (
        "focus --next-active-workspace",
        "Focus next active workspace",
      ),
      ("focus --recent-workspace", "Focus last used workspace"),
      ("focus --workspace-in-direction up", "Focus workspace above"),
      (
        "move --workspace-in-direction left",
        "Move window to workspace to the left",
      ),
      ("move --direction up", "Move window up"),
      ("move --workspace 3", "Move window to workspace 3"),
      (
        "move-workspace --direction left",
        "Move workspace to left monitor",
      ),
      (
        "move-workspace --direction right",
        "Move workspace to right monitor",
      ),
      (
        "move-workspace --direction up",
        "Move workspace to upper monitor",
      ),
      (
        "move-workspace --direction down",
        "Move workspace to lower monitor",
      ),
      ("resize --width -2%", "Decrease width by 2%"),
      ("resize --height +2%", "Increase height by 2%"),
      ("toggle-floating", "Toggle floating"),
      ("toggle-fullscreen", "Toggle fullscreen"),
      ("toggle-minimized", "Minimize window"),
      ("toggle-tiling", "Toggle tiling"),
      ("toggle-tiling-direction", "Change split direction"),
      ("close", "Close window"),
      ("wm-cycle-focus", "Cycle focus between window types"),
      ("wm-enable-binding-mode --name resize", "Enter resize mode"),
      ("wm-disable-binding-mode --name resize", "Leave resize mode"),
      ("wm-toggle-pause", "Pause or resume GlazeWM"),
      ("wm-reload-config", "Reload config"),
      ("wm-redraw", "Redraw all windows"),
      ("wm-exit", "Exit GlazeWM"),
      ("wm-toggle-keybindings", "Show keybindings"),
      ("shell-exec notepad", "Run notepad"),
    ];

    for (command, expected) in cases {
      assert_eq!(
        command_description(&parse_command(command)),
        expected,
        "Unexpected description for `{command}`."
      );
    }
  }

  #[test]
  fn test_shell_exec_truncation() {
    let long_argument = "a".repeat(60);
    let description = command_description(&parse_command(&format!(
      "shell-exec {long_argument}"
    )));

    let expected_prefix = "a".repeat(45);
    assert_eq!(description, format!("Run {expected_prefix}..."));
    assert_eq!(description.chars().count(), 4 + 45 + 3);
  }

  #[test]
  fn test_long_shell_exec_uses_file_name() {
    assert_eq!(
      shell_exec_description(
        r#"cmd /c start "" "%USERPROFILE%\.glzr\glazewm\config.yaml""#
      ),
      "Open config.yaml"
    );

    // Arguments after the file should not be mistaken for a file name.
    let with_arguments =
      r"C:\tools\some-long-directory-name\launcher.exe --profile work";
    assert!(
      shell_exec_description(with_arguments).starts_with(r"Run C:\tools")
    );
  }

  #[test]
  fn test_labels_order_and_custom_description() {
    let config = parse_config(
      r"
keybindings:
  - commands: ['shell-exec notepad']
    bindings: ['shift+ctrl+alt+lwin+oem_question']
  - commands: ['focus --direction left']
    bindings: ['shift+alt+left', 'lwin+k']
    description: 'Peek left'
  - commands: ['wm-reload-config']
    bindings: ['ctrl+escape']
  - commands: ['resize --width -2%']
    bindings: ['alt+oem_minus']
  - commands: ['focus --workspace 3']
    bindings: ['alt+space']
",
    );

    let content = keybinding_viewer_content(&config, TEST_ACCENT_COLOR);
    let titles = content
      .sections
      .iter()
      .map(|section| section.title.as_str())
      .collect::<Vec<_>>();
    assert_eq!(
      titles,
      ["Windows", "Layout", "Workspaces", "Apps", "GlazeWM"]
    );

    let windows_rows = section_rows(&content, "Windows");
    assert_eq!(windows_rows.len(), 1);
    assert_eq!(windows_rows[0].description, "Peek left");
    assert_eq!(
      windows_rows[0].bindings,
      vec![
        vec!["Alt".to_string(), "Shift".to_string(), "←".to_string()],
        vec!["Win".to_string(), "K".to_string()],
      ]
    );

    let layout_rows = section_rows(&content, "Layout");
    assert_eq!(layout_rows[0].description, "Decrease width by 2%");
    assert_eq!(
      layout_rows[0].bindings,
      vec![vec!["Alt".to_string(), "-".to_string()]]
    );

    let workspace_rows = section_rows(&content, "Workspaces");
    assert_eq!(workspace_rows[0].description, "Focus workspace 3");
    assert_eq!(
      workspace_rows[0].bindings,
      vec![vec!["Alt".to_string(), "Space".to_string()]]
    );

    let apps_rows = section_rows(&content, "Apps");
    assert_eq!(apps_rows[0].description, "Run notepad");
    assert_eq!(
      apps_rows[0].bindings,
      vec![vec![
        "Win".to_string(),
        "Ctrl".to_string(),
        "Alt".to_string(),
        "Shift".to_string(),
        "/".to_string(),
      ]]
    );

    let glazewm_rows = section_rows(&content, "GlazeWM");
    assert_eq!(glazewm_rows[0].description, "Reload config");
    assert_eq!(
      glazewm_rows[0].bindings,
      vec![vec!["Ctrl".to_string(), "Esc".to_string()]]
    );
  }

  #[test]
  fn test_key_labels() {
    let cases = [
      ("lwin+k", vec!["Win", "K"]),
      ("rwin+k", vec!["Win", "K"]),
      ("win+k", vec!["Win", "K"]),
      ("alt+k", vec!["Alt", "K"]),
      ("lalt+k", vec!["Alt", "K"]),
      ("ralt+k", vec!["Alt", "K"]),
      ("ctrl+k", vec!["Ctrl", "K"]),
      ("lctrl+k", vec!["Ctrl", "K"]),
      ("rctrl+k", vec!["Ctrl", "K"]),
      ("shift+k", vec!["Shift", "K"]),
      ("lshift+k", vec!["Shift", "K"]),
      ("rshift+k", vec!["Shift", "K"]),
      ("alt+left", vec!["Alt", "←"]),
      ("alt+right", vec!["Alt", "→"]),
      ("alt+up", vec!["Alt", "↑"]),
      ("alt+down", vec!["Alt", "↓"]),
      ("alt+enter", vec!["Alt", "Enter"]),
      ("alt+escape", vec!["Alt", "Esc"]),
      ("alt+space", vec!["Alt", "Space"]),
      ("alt+page_up", vec!["Alt", "Page Up"]),
      ("alt+oem_question", vec!["Alt", "/"]),
      ("alt+oem_comma", vec!["Alt", ","]),
      ("alt+oem_period", vec!["Alt", "."]),
      ("alt+oem_minus", vec!["Alt", "-"]),
      ("alt+oem_plus", vec!["Alt", "="]),
      ("alt+oem_semicolon", vec!["Alt", ";"]),
      ("alt+oem_open_brackets", vec!["Alt", "["]),
      ("alt+oem_close_brackets", vec!["Alt", "]"]),
      ("alt+oem_quotes", vec!["Alt", "'"]),
      ("alt+oem_tilde", vec!["Alt", "`"]),
      ("alt+oem_pipe", vec!["Alt", "\\"]),
      ("alt+f1", vec!["Alt", "F1"]),
      ("alt+backspace", vec!["Alt", "Backspace"]),
    ];

    for (binding, expected) in cases {
      let keys = binding
        .split('+')
        .map(|key| key.parse::<Key>().expect("Failed to parse key."))
        .collect::<Vec<_>>();
      let labels = binding_labels(&keys);
      let expected =
        expected.into_iter().map(String::from).collect::<Vec<_>>();
      assert_eq!(labels, expected, "Unexpected labels for `{binding}`.");
    }
  }

  #[test]
  fn test_grouping_with_binding_modes() {
    let config = parse_config(
      r"
binding_modes:
  - name: resize
    keybindings:
      - commands: ['resize --width -2%']
        bindings: ['h']
  - name: mark
    display_name: Quick mark
    keybindings:
      - commands: ['close']
        bindings: ['m']
keybindings:
  - commands: ['shell-exec notepad']
    bindings: ['a']
  - commands: ['wm-reload-config']
    bindings: ['b']
  - commands: ['focus --direction left']
    bindings: ['c']
  - commands: ['wm-cycle-focus']
    bindings: ['d']
  - commands: ['resize --height +2%']
    bindings: ['e']
  - commands: ['move --workspace 2']
    bindings: ['f']
",
    );

    let content = keybinding_viewer_content(&config, TEST_ACCENT_COLOR);
    let titles = content
      .sections
      .iter()
      .map(|section| section.title.as_str())
      .collect::<Vec<_>>();
    assert_eq!(
      titles,
      [
        "Windows",
        "Layout",
        "Workspaces",
        "Apps",
        "GlazeWM",
        "Resize mode",
        "Quick mark",
      ]
    );

    let windows_descriptions = section_rows(&content, "Windows")
      .iter()
      .map(|row| row.description.as_str())
      .collect::<Vec<_>>();
    assert_eq!(
      windows_descriptions,
      ["Focus left", "Cycle focus between window types"]
    );
    assert_eq!(
      section_rows(&content, "Workspaces")[0].description,
      "Move window to workspace 2"
    );
    assert_eq!(
      section_rows(&content, "Resize mode")[0].description,
      "Decrease width by 2%"
    );
    assert_eq!(
      section_rows(&content, "Quick mark")[0].description,
      "Close window"
    );
  }

  #[test]
  fn test_move_and_focus_workspace_rule() {
    let config = parse_config(
      r"
keybindings:
  - commands: ['move --workspace 3', 'focus --workspace 3']
    bindings: ['alt+shift+3']
  - commands: ['focus --workspace 3']
    bindings: ['alt+3']
",
    );

    let content = keybinding_viewer_content(&config, TEST_ACCENT_COLOR);
    assert_eq!(content.sections.len(), 1);
    assert_eq!(content.sections[0].title, "Workspaces");

    let rows = &content.sections[0].rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].description, "Move window to workspace 3");
    assert_eq!(rows[1].description, "Focus workspace 3");
  }

  #[test]
  fn test_digit_range_collapse() {
    let mut yaml = String::from("keybindings:\n");
    for digit in 1..=9 {
      writeln!(
        yaml,
        "  - commands: ['focus --workspace {digit}']\n    bindings: ['alt+{digit}']"
      )
      .unwrap();
    }
    for digit in 1..=3 {
      writeln!(
        yaml,
        "  - commands: ['move --workspace {digit}']\n    bindings: ['alt+shift+{digit}']"
      )
      .unwrap();
    }

    let config = parse_config(&yaml);
    let content = keybinding_viewer_content(&config, TEST_ACCENT_COLOR);
    let rows = section_rows(&content, "Workspaces");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].description, "Focus workspace 1-9");
    assert_eq!(
      rows[0].bindings,
      vec![vec!["Alt".to_string(), "1-9".to_string()]]
    );
    assert_eq!(rows[1].description, "Move window to workspace 1-3");
    assert_eq!(
      rows[1].bindings,
      vec![vec![
        "Alt".to_string(),
        "Shift".to_string(),
        "1-3".to_string(),
      ]]
    );
  }

  #[test]
  fn test_sample_config_has_no_empty_descriptions() {
    let config: ParsedConfig = serde_yaml::from_str(include_str!(
      "../../../resources/assets/sample-config.yaml"
    ))
    .expect("Failed to parse sample config.");

    let content = keybinding_viewer_content(&config, TEST_ACCENT_COLOR);
    assert_ne!(content.sections.len(), 0);

    for section in &content.sections {
      assert!(
        !section.rows.is_empty(),
        "Section `{}` has no rows.",
        section.title
      );
      for row in &section.rows {
        assert!(
          !row.description.is_empty(),
          "Section `{}` has a row with an empty description.",
          section.title
        );
      }
    }
  }
}
