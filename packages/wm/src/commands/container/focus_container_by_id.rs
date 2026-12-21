use anyhow::Context;
use uuid::Uuid;

use super::set_focused_descendant;
use crate::{
  commands::{window::show_scratchpad, workspace::focus_workspace},
  models::WorkspaceTarget,
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::WmState,
};

/// Sets focus to the container with the given ID.
///
/// If the container is on a workspace that isn't displayed, that
/// workspace is switched to first.
pub fn focus_container_by_id(
  container_id: &Uuid,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focus_target = state
    .container_by_id(*container_id)
    .context("No container with given id")?;

  // Windows in the scratchpad first have to be shown.
  if let Ok(window) = focus_target.as_window_container() {
    if window.workspace().is_some_and(|w| w.is_scratchpad()) {
      state.pending_sync.queue_cursor_jump();
      return show_scratchpad(Some(window), state, config);
    }
  }

  // Switch to the target's workspace if it isn't displayed. Otherwise,
  // only the WM's focus state changes: the target's workspace is counted
  // as displayed, but its windows stay hidden and the previous
  // workspace's windows stay shown.
  if let Some(workspace) = focus_target
    .workspace()
    .filter(|workspace| !workspace.is_displayed())
  {
    focus_workspace(
      WorkspaceTarget::Name(workspace.config().name),
      state,
      config,
    )?;
  }

  // Set focus to the target container.
  set_focused_descendant(&focus_target, None);
  state.pending_sync.queue_focus_change().queue_cursor_jump();

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::{FloatingStateConfig, WindowState};

  use super::*;
  use crate::{
    commands::window::move_window_to_workspace, test_wm::TestWm,
  };

  /// Creates a WM where window B is on workspace 2, and workspace 1 with
  /// window A is displayed.
  fn wm_with_window_on_hidden_workspace() -> TestWm {
    let mut wm = TestWm::new(&["A", "B"]);

    move_window_to_workspace(
      &wm.window("B"),
      WorkspaceTarget::Name("2".to_string()),
      &mut wm.state,
      &wm.config,
    )
    .unwrap();
    wm.state.pending_sync.clear();

    wm
  }

  fn focus_by_id(wm: &mut TestWm, title: &str) {
    focus_container_by_id(
      &wm.window(title).id(),
      &mut wm.state,
      &wm.config,
    )
    .unwrap();
  }

  fn is_queued_to_redraw(wm: &TestWm, workspace_name: &str) -> bool {
    let workspace = wm.state.workspace_by_name(workspace_name).unwrap();

    wm.state
      .pending_sync
      .containers_to_redraw()
      .contains_key(&workspace.id())
  }

  #[test]
  fn switches_to_workspace_of_window_on_hidden_workspace() {
    let mut wm = wm_with_window_on_hidden_workspace();
    focus_by_id(&mut wm, "B");

    let workspace = wm.window("B").workspace().unwrap();
    assert_eq!(workspace.config().name, "2");
    assert!(workspace.is_displayed());
    assert_eq!(
      wm.state.focused_container().unwrap().id(),
      wm.window("B").id()
    );

    // Both workspaces get redrawn, so that A is hidden and B is shown.
    assert!(is_queued_to_redraw(&wm, "1"));
    assert!(is_queued_to_redraw(&wm, "2"));
    assert_eq!(wm.state.recent_workspace_name.as_deref(), Some("1"));
  }

  #[test]
  fn switches_to_workspace_of_floating_window_on_hidden_workspace() {
    let mut wm = wm_with_window_on_hidden_workspace();
    wm.set_state(
      "B",
      WindowState::Floating(FloatingStateConfig {
        centered: true,
        shown_on_top: false,
      }),
    );
    focus_by_id(&mut wm, "B");

    assert!(wm.window("B").workspace().unwrap().is_displayed());
    assert!(is_queued_to_redraw(&wm, "1"));
  }

  #[test]
  fn keeps_workspace_when_window_is_displayed() {
    let mut wm = TestWm::new(&["A", "B"]);
    wm.state.pending_sync.clear();
    focus_by_id(&mut wm, "A");

    assert_eq!(
      wm.state.focused_container().unwrap().id(),
      wm.window("A").id()
    );
    assert!(!is_queued_to_redraw(&wm, "1"));
    assert_eq!(wm.state.recent_workspace_name, None);
  }
}
