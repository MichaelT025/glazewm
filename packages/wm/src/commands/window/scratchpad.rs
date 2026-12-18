use anyhow::Context;
use wm_common::{FloatingStateConfig, TilingDirection, WindowState};
use wm_platform::Rect;

use super::{move_window_to_attached_workspace, update_window_state};
use crate::{
  commands::{
    container::{attach_container, set_focused_descendant},
    workspace::{deactivate_workspace, sort_workspaces},
  },
  models::{WindowContainer, Workspace},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Adds a window to the scratchpad and hides it.
///
/// The scratchpad holds floating windows that can be brought up on any
/// workspace via `toggle_scratchpad`.
pub fn move_to_scratchpad(
  window: WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let window = if state.is_in_scratchpad(&window) {
    window
  } else {
    let placement = match window.state() {
      WindowState::Floating(_) => window.floating_placement(),
      _ => default_placement(
        &window.workspace().context("No workspace.")?.to_rect()?,
      ),
    };

    let window = set_scratchpad_state(window, state, config)?;
    window.set_floating_placement(placement);
    window.set_has_custom_floating_placement(true);

    state.scratchpad_window_ids.push(window.id());
    window
  };

  hide_windows(&[window], state, config)
}

/// Shows the windows of the scratchpad on the focused workspace, or hides
/// them if they're already shown there.
pub fn toggle_scratchpad(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let workspace = state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No focused workspace.")?;

  let shown_windows = shown_windows(&workspace, state);

  if shown_windows
    .iter()
    .any(|window| window.state() != WindowState::Minimized)
  {
    hide_windows(&shown_windows, state, config)
  } else {
    show_scratchpad(None, state, config)
  }
}

/// Shows the windows of the scratchpad on the focused workspace.
///
/// Focuses the given window, or otherwise the window that was last
/// focused.
pub fn show_scratchpad(
  window_to_focus: Option<WindowContainer>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let workspace = state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No focused workspace.")?;

  for window in state.scratchpad_windows() {
    if window
      .workspace()
      .is_none_or(|origin| origin.id() != workspace.id())
    {
      move_window_to_attached_workspace(&window, &workspace, state)?;
    }

    if window.state() == WindowState::Minimized {
      set_scratchpad_state(window, state, config)?;
    }
  }

  let window_to_focus =
    window_to_focus.or_else(|| state.scratchpad_windows().pop());

  if let Some(window) = window_to_focus {
    set_focused_descendant(&window.into(), None);

    state
      .pending_sync
      .queue_focus_change()
      .queue_workspace_to_reorder(workspace);
  }

  // The hidden workspaces are only needed while they have windows.
  for workspace in state.workspaces() {
    if workspace.is_scratchpad() && !workspace.has_children() {
      deactivate_workspace(workspace, state)?;
    }
  }

  Ok(())
}

/// Hides windows of the scratchpad that are shown on the given workspace.
pub fn hide_scratchpad(
  workspace: &Workspace,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  hide_windows(&shown_windows(workspace, state), state, config)
}

/// Removes a window from the scratchpad without moving it.
pub fn remove_from_scratchpad(
  window: &WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) {
  if !state.is_in_scratchpad(window) {
    return;
  }

  state.scratchpad_window_ids.retain(|id| *id != window.id());

  if let WindowState::Floating(floating_config) = window.state() {
    window.set_state(WindowState::Floating(FloatingStateConfig {
      shown_on_top: config
        .value
        .window_behavior
        .state_defaults
        .floating
        .shown_on_top,
      ..floating_config
    }));

    state.pending_sync.queue_container_to_redraw(window.clone());
  }
}

/// Moves windows to the hidden workspace on their monitor.
fn hide_windows(
  windows: &[WindowContainer],
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focused_window = state.focused_container().and_then(|focused| {
    windows
      .iter()
      .find(|window| window.id() == focused.id())
      .cloned()
  });

  let focused_workspace =
    focused_window.as_ref().and_then(CommonGetters::workspace);

  // Keep the last focused window at the end of the list, so that it gets
  // focused when showing the scratchpad.
  if let Some(window) = &focused_window {
    state.scratchpad_window_ids.retain(|id| *id != window.id());
    state.scratchpad_window_ids.push(window.id());
  }

  for window in windows {
    let workspace = window.workspace().context("No workspace.")?;

    if !workspace.is_scratchpad() {
      let scratchpad = hidden_workspace(&workspace, config)?;
      move_window_to_attached_workspace(window, &scratchpad, state)?;
    }
  }

  // Return focus to whichever window had focus before the scratchpad.
  if let Some(workspace) = focused_workspace {
    let container_to_focus = workspace
      .descendant_focus_order()
      .filter_map(|container| container.as_window_container().ok())
      .find(|window| window.state() != WindowState::Minimized)
      .map_or_else(|| workspace.clone().into(), Into::into);

    set_focused_descendant(&container_to_focus, None);

    state
      .pending_sync
      .queue_focus_change()
      .queue_workspace_to_reorder(workspace);
  }

  Ok(())
}

/// Gets or creates the hidden workspace that's on the same monitor as the
/// given workspace.
fn hidden_workspace(
  workspace: &Workspace,
  config: &UserConfig,
) -> anyhow::Result<Workspace> {
  let monitor = workspace.monitor().context("No monitor.")?;

  if let Some(scratchpad) = monitor
    .workspaces()
    .into_iter()
    .find(Workspace::is_scratchpad)
  {
    return Ok(scratchpad);
  }

  let scratchpad = Workspace::new_scratchpad(
    config.value.gaps.clone(),
    TilingDirection::Horizontal,
  );

  attach_container(
    &scratchpad.clone().into(),
    &monitor.clone().into(),
    None,
  )?;

  sort_workspaces(&monitor, config)?;

  Ok(scratchpad)
}

/// Gets the windows of the scratchpad that are on the given workspace.
fn shown_windows(
  workspace: &Workspace,
  state: &mut WmState,
) -> Vec<WindowContainer> {
  state
    .scratchpad_windows()
    .into_iter()
    .filter(|window| {
      window
        .workspace()
        .is_some_and(|other| other.id() == workspace.id())
    })
    .collect()
}

/// Sets a window to be floating above all other windows.
fn set_scratchpad_state(
  window: WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  update_window_state(
    window,
    WindowState::Floating(FloatingStateConfig {
      centered: false,
      shown_on_top: true,
    }),
    state,
    config,
  )
}

/// Gets the placement for windows that weren't floating before they were
/// added to the scratchpad.
///
/// This is centered on the workspace, and takes up 3/4 of its width and
/// height.
fn default_placement(workspace_rect: &Rect) -> Rect {
  Rect::from_xy(
    0,
    0,
    workspace_rect.width() * 3 / 4,
    workspace_rect.height() * 3 / 4,
  )
  .translate_to_center(workspace_rect)
}
