use wm_common::WmEvent;
use wm_platform::Direction;

use super::{move_to_workspace_in_direction, move_window_in_direction};
use crate::{
  commands::container::{swap_tiling_windows, tiling_focus_target},
  models::{Container, WindowContainer},
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::WmState,
};

/// Swaps a tiling window with the nearest one in the given direction.
///
/// If there's no window to swap with, the window is moved to the monitor
/// in that direction instead. Windows that aren't tiling are moved in the
/// same way as with the `move` command.
pub fn swap_window_in_direction(
  window: WindowContainer,
  direction: &Direction,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let WindowContainer::TilingWindow(tiling_window) = &window else {
    return move_window_in_direction(window, direction, state, config);
  };

  let Some(Container::TilingWindow(target)) =
    tiling_focus_target(&tiling_window.clone().into(), direction)?
  else {
    return move_to_workspace_in_direction(&window, direction, state);
  };

  swap_tiling_windows(tiling_window, &target)?;

  state
    .pending_sync
    .queue_container_to_redraw(tiling_window.clone())
    .queue_container_to_redraw(target);

  if window.has_focus(None) {
    state.emit_event(WmEvent::FocusedContainerMoved {
      focused_container: window.to_dto()?,
    });
  }

  Ok(())
}
