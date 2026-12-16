use anyhow::Context;
use wm_common::{TilingDirection, TilingLayout, WmEvent};

use super::{flatten_split_container, wrap_in_split_container};
use crate::{
  models::{Container, DirectionContainer, SplitContainer, TilingWindow},
  traits::{CommonGetters, TilingDirectionGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Changes the tiling direction of a window or workspace.
///
/// In the dwindle layout, this turns the split that the window is part of.
/// Otherwise, it determines where the next tiling window will be added.
pub fn toggle_tiling_direction(
  container: Container,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let direction_container = match container {
    Container::TilingWindow(tiling_window)
      if state.tiling_layout == TilingLayout::Dwindle =>
    {
      let split = nearest_split(&tiling_window)?;
      split.set_tiling_direction(split.tiling_direction().inverse());

      state
        .pending_sync
        .queue_containers_to_redraw(split.tiling_children());

      Ok(split)
    }
    Container::TilingWindow(tiling_window) => {
      toggle_window_direction(tiling_window, config)
    }
    Container::Workspace(workspace) => {
      workspace
        .set_tiling_direction(workspace.tiling_direction().inverse());

      Ok(workspace.into())
    }
    // Can only toggle tiling direction from a tiling window or workspace.
    _ => return Ok(()),
  }?;

  state.emit_event(WmEvent::TilingDirectionChanged {
    direction_container: direction_container.to_dto()?,
    new_tiling_direction: direction_container.tiling_direction(),
  });

  Ok(())
}

/// Gets the closest ancestor that contains more than one tiling container.
///
/// Defaults to the workspace if the window is the only one.
fn nearest_split(
  tiling_window: &TilingWindow,
) -> anyhow::Result<DirectionContainer> {
  tiling_window
    .ancestors()
    .filter_map(|ancestor| ancestor.as_direction_container().ok())
    .find(|ancestor| {
      ancestor.is_workspace() || ancestor.tiling_children().count() > 1
    })
    .context("No direction container.")
}

fn toggle_window_direction(
  tiling_window: TilingWindow,
  config: &UserConfig,
) -> anyhow::Result<DirectionContainer> {
  let parent = tiling_window
    .direction_container()
    .context("No direction container.")?;

  // If the window is an only child, then either change the tiling
  // direction of its parent workspace or flatten its parent split
  // container.
  if tiling_window.tiling_siblings().count() == 0 {
    return match parent {
      DirectionContainer::Workspace(workspace) => {
        workspace
          .set_tiling_direction(workspace.tiling_direction().inverse());

        Ok(workspace.into())
      }
      DirectionContainer::Split(split_container) => {
        flatten_split_container(split_container.clone())?;

        tiling_window
          .direction_container()
          .context("No direction container.")
      }
    };
  }

  // Create a new split container to wrap the window.
  let split_container = SplitContainer::new(
    parent.tiling_direction().inverse(),
    config.value.gaps.clone(),
  );

  wrap_in_split_container(
    &split_container,
    &parent.into(),
    &[tiling_window.into()],
  )?;

  Ok(split_container.into())
}

pub fn set_tiling_direction(
  container: Container,
  state: &mut WmState,
  config: &UserConfig,
  tiling_direction: &TilingDirection,
) -> anyhow::Result<()> {
  let direction_container = match &container {
    Container::TilingWindow(tiling_window)
      if state.tiling_layout == TilingLayout::Dwindle =>
    {
      nearest_split(tiling_window)?
    }
    _ => container
      .direction_container()
      .context("No direction container.")?,
  };

  if direction_container.tiling_direction() == *tiling_direction {
    Ok(())
  } else {
    toggle_tiling_direction(container, state, config)
  }
}
