use anyhow::Context;
use uuid::Uuid;
use wm_common::{try_warn, TilingDirection, WindowState};
#[cfg(target_os = "windows")]
use wm_platform::NativeWindowWindowsExt;
use wm_platform::{MouseButton, MouseDragEvent, Point, Rect, WindowId};

use crate::{
  commands::container::set_focused_descendant,
  events::{handle_window_moved_or_resized, update_drag_state},
  models::{TilingContainer, TilingWindow, WindowContainer},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters, WindowGetters, MIN_TILING_SIZE,
  },
  user_config::UserConfig,
  wm_state::WmState,
};

/// Distance in pixels that the mouse has to move before a window is moved.
/// Avoids moving the window when only clicking on it.
const MOVE_THRESHOLD: f32 = 5.;

/// Minimum width and height when resizing a tiling window.
const MIN_TILING_LENGTH: i32 = 100;

/// Minimum width and height when resizing a floating window.
const MIN_FLOATING_WIDTH: i32 = 250;
const MIN_FLOATING_HEIGHT: i32 = 140;

/// A window that's being dragged with the mouse while holding the
/// `mouse_drag_modifier`.
#[derive(Clone, Debug)]
pub struct MouseDrag {
  window_id: Uuid,

  /// Position of the cursor when the drag started.
  start_position: Point,

  operation: MouseDragOperation,
}

impl MouseDrag {
  pub fn new(
    window_id: Uuid,
    start_position: Point,
    operation: MouseDragOperation,
  ) -> Self {
    Self {
      window_id,
      start_position,
      operation,
    }
  }
}

#[derive(Clone, Debug)]
pub enum MouseDragOperation {
  Move {
    /// Position of the window when it started moving. `None` if the
    /// cursor hasn't moved past the threshold yet.
    start: Option<MoveStart>,
  },
  ResizeTiling {
    /// Divider that's moved horizontally.
    width: Option<Divider>,

    /// Divider that's moved vertically.
    height: Option<Divider>,
  },
  ResizeFloating {
    start_rect: Rect,

    /// Whether the left edge of the window is moved rather than the right
    /// edge.
    is_left: bool,

    /// Whether the top edge of the window is moved rather than the bottom
    /// edge.
    is_top: bool,
  },
}

/// Position of a window when it started moving.
#[derive(Clone, Debug)]
pub struct MoveStart {
  frame: Rect,

  /// Top-left corner of the window, including its shadows.
  corner: Point,
}

/// Divider between two adjacent tiling containers.
#[derive(Clone, Debug)]
pub struct Divider {
  /// Containers to the left and right (or top and bottom) of the divider.
  container_ids: (Uuid, Uuid),

  /// Tiling sizes of the containers when the drag started.
  start_sizes: (f32, f32),

  /// Length in pixels that's shared by all siblings.
  available_length: i32,
}

/// Handles events for moving and resizing windows with the mouse from
/// anywhere inside the window.
pub fn handle_mouse_drag(
  event: &MouseDragEvent,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  match event {
    MouseDragEvent::Start {
      window_id,
      button,
      position,
    } => {
      // The end of the previous drag is missed if the config is reloaded
      // in the meantime.
      end_drag(state, config)?;
      start_drag(*window_id, button, position, state)
    }
    MouseDragEvent::Move { position } => {
      update_drag(position, state, config)
    }
    MouseDragEvent::End { position } => {
      update_drag(position, state, config)?;
      end_drag(state, config)
    }
  }
}

fn start_drag(
  window_id: WindowId,
  button: &MouseButton,
  position: &Point,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let Some(window) = state
    .windows()
    .into_iter()
    .find(|window| window.native().id() == window_id)
    .filter(|window| !state.is_paused && is_draggable(window))
  else {
    return Ok(());
  };

  let is_focused = state
    .focused_container()
    .is_some_and(|focused| focused.id() == window.id());

  // The click isn't received by the window, so focus it manually.
  if !is_focused || !state.is_focus_synced {
    set_focused_descendant(&window.clone().into(), None);
    state.pending_sync.queue_focus_change();
  }

  let operation = match (button, &window) {
    (MouseButton::Left, _) => {
      Some(MouseDragOperation::Move { start: None })
    }
    (MouseButton::Right, WindowContainer::TilingWindow(window)) => {
      Some(tiling_resize_operation(window, position)?)
    }
    (MouseButton::Right, WindowContainer::NonTilingWindow(_)) => window
      .native()
      .is_resizable()
      .unwrap_or(false)
      .then(|| window.to_rect())
      .transpose()?
      .map(|rect| floating_resize_operation(rect, position)),
  };

  state.mouse_drag = operation.map(|operation| {
    MouseDrag::new(window.id(), position.clone(), operation)
  });

  Ok(())
}

/// Gets whether a window can be dragged in its current state.
pub fn is_draggable(window: &WindowContainer) -> bool {
  matches!(
    window.state(),
    WindowState::Tiling | WindowState::Floating(_)
  )
}

/// Moves or resizes the dragged window to match the cursor position.
fn update_drag(
  position: &Point,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let Some(mouse_drag) = state.mouse_drag.clone() else {
    return Ok(());
  };

  let window = state
    .container_by_id(mouse_drag.window_id)
    .and_then(|container| container.as_window_container().ok())
    .filter(|window| !state.is_paused && is_draggable(window));

  // Window might've been closed or fullscreened during the drag.
  let Some(window) = window else {
    return end_drag(state, config);
  };

  let delta_x = position.x - mouse_drag.start_position.x;
  let delta_y = position.y - mouse_drag.start_position.y;

  match mouse_drag.operation {
    MouseDragOperation::Move { start } => {
      let MoveStart { frame, corner } = if let Some(start) = start {
        start
      } else {
        if position.distance_between(&mouse_drag.start_position)
          < MOVE_THRESHOLD
        {
          return Ok(());
        }

        try_warn!(start_move(&window, state, config))
      };

      // Fails if the window belongs to an app that's running as admin.
      let native = window.native().clone();
      if let Err(err) =
        native.reposition(corner.x + delta_x, corner.y + delta_y)
      {
        tracing::warn!("Failed to move window: {}", err);
        return end_drag(state, config);
      }

      // Take tiling windows out of the layout. This would also happen once
      // the app has moved its window, but that can take a while.
      update_drag_state(
        &window,
        &frame.translate_to_coordinates(
          frame.x() + delta_x,
          frame.y() + delta_y,
        ),
        state,
        config,
      )?;
    }
    MouseDragOperation::ResizeTiling { width, height } => {
      if let Some(divider) = width {
        move_divider(&divider, delta_x, state)?;
      }

      if let Some(divider) = height {
        move_divider(&divider, delta_y, state)?;
      }
    }
    MouseDragOperation::ResizeFloating {
      start_rect,
      is_left,
      is_top,
    } => {
      let (left, right) = resize_edges(
        (start_rect.left, start_rect.right),
        is_left,
        delta_x,
        MIN_FLOATING_WIDTH,
      );

      let (top, bottom) = resize_edges(
        (start_rect.top, start_rect.bottom),
        is_top,
        delta_y,
        MIN_FLOATING_HEIGHT,
      );

      let rect = Rect::from_ltrb(left, top, right, bottom);

      if rect != window.floating_placement() {
        window.set_floating_placement(rect);
        window.set_has_custom_floating_placement(true);
        state.pending_sync.queue_container_to_redraw(window);
      }
    }
  }

  Ok(())
}

/// Starts moving a window in the same way as if it was dragged by its
/// title bar.
fn start_move(
  window: &WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<MoveStart> {
  let native = window.native().clone();

  let frame = native.frame()?;

  #[cfg(target_os = "windows")]
  let outer_frame = native.frame_with_shadows()?;
  #[cfg(not(target_os = "windows"))]
  let outer_frame = frame.clone();

  let move_start = MoveStart {
    frame,
    corner: Point {
      x: outer_frame.x(),
      y: outer_frame.y(),
    },
  };

  handle_window_moved_or_resized(&native, true, false, state, config)?;

  if let Some(MouseDrag {
    operation: MouseDragOperation::Move { start },
    ..
  }) = &mut state.mouse_drag
  {
    *start = Some(move_start.clone());
  }

  Ok(move_start)
}

/// Ends the current drag. Windows that were moved out of the tiling layout
/// are dropped at the cursor position.
fn end_drag(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let Some(mouse_drag) = state.mouse_drag.take() else {
    return Ok(());
  };

  let window = state
    .container_by_id(mouse_drag.window_id)
    .and_then(|container| container.as_window_container().ok())
    .filter(|window| window.active_drag().is_some());

  let Some(window) = window else {
    return Ok(());
  };

  if state.is_paused {
    window.set_active_drag(None);
    return Ok(());
  }

  if window.is_tiling_window() {
    // Window wasn't moved far enough to leave the layout, so snap it back.
    window.set_active_drag(None);
    state.pending_sync.queue_container_to_redraw(window);
    return Ok(());
  }

  let native = window.native().clone();
  handle_window_moved_or_resized(&native, false, true, state, config)
}

/// Gets the dividers to move when resizing a tiling window that's grabbed
/// at the given position.
pub fn tiling_resize_operation(
  window: &TilingWindow,
  position: &Point,
) -> anyhow::Result<MouseDragOperation> {
  let center = window.to_rect()?.center_point();

  Ok(MouseDragOperation::ResizeTiling {
    width: nearest_divider(
      window,
      &TilingDirection::Horizontal,
      position.x < center.x,
    )?,
    height: nearest_divider(
      window,
      &TilingDirection::Vertical,
      position.y < center.y,
    )?,
  })
}

fn floating_resize_operation(
  rect: Rect,
  position: &Point,
) -> MouseDragOperation {
  let center = rect.center_point();

  MouseDragOperation::ResizeFloating {
    start_rect: rect,
    is_left: position.x < center.x,
    is_top: position.y < center.y,
  }
}

/// Finds the divider to move when resizing a tiling window.
///
/// This is the closest divider on the side of the window that was grabbed.
/// If the window is at the edge of the workspace on that side, then it's
/// the closest divider on the opposite side.
fn nearest_divider(
  window: &TilingWindow,
  direction: &TilingDirection,
  is_before: bool,
) -> anyhow::Result<Option<Divider>> {
  let mut container: TilingContainer = window.clone().into();
  let mut opposite_divider = None;

  loop {
    let parent = container
      .parent()
      .and_then(|parent| parent.as_direction_container().ok())
      .context("No parent.")?;

    if parent.tiling_direction() == *direction {
      let prev_sibling = container
        .prev_siblings()
        .find_map(|sibling| sibling.as_tiling_container().ok());

      let next_sibling = container
        .next_siblings()
        .find_map(|sibling| sibling.as_tiling_container().ok());

      let before = prev_sibling
        .map(|sibling| Divider::new(&sibling, &container, direction))
        .transpose()?;

      let after = next_sibling
        .map(|sibling| Divider::new(&container, &sibling, direction))
        .transpose()?;

      let (grabbed, opposite) = if is_before {
        (before, after)
      } else {
        (after, before)
      };

      if grabbed.is_some() {
        return Ok(grabbed);
      }

      opposite_divider = opposite_divider.or(opposite);
    }

    match parent.as_split() {
      Some(split) => container = split.clone().into(),
      None => return Ok(opposite_divider),
    }
  }
}

impl Divider {
  fn new(
    first: &TilingContainer,
    second: &TilingContainer,
    direction: &TilingDirection,
  ) -> anyhow::Result<Self> {
    let parent_rect = first.parent().context("No parent.")?.to_rect()?;
    let (horizontal_gap, vertical_gap) = first.inner_gaps()?;

    let (parent_length, gap) = match direction {
      TilingDirection::Horizontal => (parent_rect.width(), horizontal_gap),
      TilingDirection::Vertical => (parent_rect.height(), vertical_gap),
    };

    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let total_gap = gap * first.tiling_siblings().count() as i32;

    Ok(Self {
      container_ids: (first.id(), second.id()),
      start_sizes: (first.tiling_size(), second.tiling_size()),
      available_length: parent_length - total_gap,
    })
  }
}

/// Moves a divider by the given distance from its start position. Only
/// affects the containers on both sides of the divider.
fn move_divider(
  divider: &Divider,
  delta_px: i32,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let get_container = |id| {
    state
      .container_by_id(id)
      .and_then(|container| container.as_tiling_container().ok())
  };

  // Layout might've changed during the drag.
  let (Some(first), Some(second)) = (
    get_container(divider.container_ids.0),
    get_container(divider.container_ids.1),
  ) else {
    return Ok(());
  };

  let (first_size, second_size) = divider.sizes_after_move(delta_px);

  let is_same_layout = first
    .next_siblings()
    .find_map(|sibling| sibling.as_tiling_container().ok())
    .is_some_and(|sibling| sibling.id() == second.id())
    && (first.tiling_size() + second.tiling_size()
      - first_size
      - second_size)
      .abs()
      < 0.001;

  if !is_same_layout
    || (first.tiling_size() - first_size).abs() < f32::EPSILON
  {
    return Ok(());
  }

  first.set_tiling_size(first_size);
  second.set_tiling_size(second_size);

  state
    .pending_sync
    .queue_containers_to_redraw([first, second]);

  Ok(())
}

impl Divider {
  /// Gets the tiling sizes of the containers after moving the divider.
  #[allow(clippy::cast_precision_loss)]
  fn sizes_after_move(&self, delta_px: i32) -> (f32, f32) {
    let (first_size, second_size) = self.start_sizes;
    let available_length = self.available_length.max(1) as f32;

    // Containers that are already smaller than the minimum can't be shrunk
    // any further.
    let min_size =
      (MIN_TILING_LENGTH as f32 / available_length).max(MIN_TILING_SIZE);
    let min_first_size = min_size.min(first_size);
    let min_second_size = min_size.min(second_size);

    let delta = (delta_px as f32 / available_length)
      .max(min_first_size - first_size)
      .min(second_size - min_second_size);

    (first_size + delta, second_size - delta)
  }
}

/// Moves either the start or end edge by the given distance, without going
/// below the minimum length.
fn resize_edges(
  (start, end): (i32, i32),
  is_start: bool,
  delta: i32,
  min_length: i32,
) -> (i32, i32) {
  // Windows that are already smaller than the minimum can't be shrunk any
  // further.
  let min_length = min_length.min(end - start);

  if is_start {
    ((start + delta).min(end - min_length), end)
  } else {
    (start, (end + delta).max(start + min_length))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn resizes_grabbed_edge() {
    assert_eq!(resize_edges((100, 700), true, 50, 250), (150, 700));
    assert_eq!(resize_edges((100, 700), false, 50, 250), (100, 750));
  }

  #[test]
  fn keeps_opposite_edge_at_minimum_length() {
    assert_eq!(resize_edges((100, 700), true, 900, 250), (450, 700));
    assert_eq!(resize_edges((100, 700), false, -900, 250), (100, 350));
  }

  #[test]
  fn keeps_size_of_edges_below_minimum_length() {
    assert_eq!(resize_edges((100, 200), true, 50, 250), (100, 200));
    assert_eq!(resize_edges((100, 200), true, -50, 250), (50, 200));
  }
}
