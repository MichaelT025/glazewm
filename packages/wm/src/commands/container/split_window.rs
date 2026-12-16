use anyhow::Context;
use wm_common::{TilingDirection, TilingLayout};

use super::wrap_in_split_container;
use crate::{
  models::{Container, SplitContainer, TilingContainer},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters,
  },
};

/// Which half of a split window is left free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitHalf {
  /// Left or top half.
  First,

  /// Right or bottom half.
  Second,
}

/// Prepares a position in the tree for a window that should take up half
/// of an existing tiling container. This is how windows get placed in the
/// dwindle layout.
///
/// The existing container is wrapped in a split container, unless it's the
/// only tiling container within its parent. In that case, the tiling
/// direction of the parent is changed instead.
///
/// Returns a tuple of the parent and index to insert the new window at.
pub fn split_in_half(
  container: &TilingContainer,
  tiling_direction: TilingDirection,
  free_half: SplitHalf,
) -> anyhow::Result<(Container, usize)> {
  let parent = container
    .parent()
    .and_then(|parent| parent.as_direction_container().ok())
    .context("No direction container.")?;

  let offset = match free_half {
    SplitHalf::First => 0,
    SplitHalf::Second => 1,
  };

  if container.tiling_siblings().count() == 0 {
    parent.set_tiling_direction(tiling_direction);
    return Ok((parent.into(), container.index() + offset));
  }

  let split_container =
    SplitContainer::new(tiling_direction, container.gaps_config().clone());

  wrap_in_split_container(
    &split_container,
    &parent.into(),
    std::slice::from_ref(container),
  )?;

  Ok((split_container.into(), offset))
}

/// Gets where to insert a new tiling window that opens beside an existing
/// one.
///
/// Returns a tuple of the parent and index to insert the new window at.
pub fn insertion_target_beside(
  sibling: &TilingContainer,
  tiling_layout: TilingLayout,
) -> anyhow::Result<(Container, usize)> {
  match tiling_layout {
    TilingLayout::Manual => {
      Ok((sibling.parent().context("No parent.")?, sibling.index() + 1))
    }
    TilingLayout::Dwindle => {
      let rect = sibling.to_rect()?;

      let tiling_direction = if rect.width() > rect.height() {
        TilingDirection::Horizontal
      } else {
        TilingDirection::Vertical
      };

      split_in_half(sibling, tiling_direction, SplitHalf::Second)
    }
  }
}
