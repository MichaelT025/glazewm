use anyhow::Context;
use uuid::Uuid;

use super::set_focused_descendant;
use crate::{
  commands::window::show_scratchpad, traits::CommonGetters,
  user_config::UserConfig, wm_state::WmState,
};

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

  // Set focus to the target container.
  set_focused_descendant(&focus_target, None);
  state.pending_sync.queue_focus_change().queue_cursor_jump();

  Ok(())
}
