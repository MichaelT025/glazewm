use wm_common::TilingLayout;

use super::flatten_split_container;
use crate::{
  models::{Container, DirectionContainer, TilingContainer},
  traits::{CommonGetters, TilingDirectionGetters},
};

/// Flattens any redundant split containers at the top-level of the given
/// parent container.
///
/// For example:
/// ```ignore,compile_fail
/// H[1 H[V[2, 3]]] -> H[1, 2, 3]
/// H[1 H[2, 3]] -> H[1, 2, 3]
/// H[V[1]] -> V[1]
/// ```
///
/// In the dwindle layout, nested split containers with the same tiling
/// direction are kept, since every split container represents a window
/// that got split in half. Closing a window should then only resize the
/// other half. Only split containers without a second half are flattened.
pub fn flatten_child_split_containers(
  parent: &Container,
  tiling_layout: TilingLayout,
) -> anyhow::Result<()> {
  if let Ok(parent) = parent.as_direction_container() {
    if tiling_layout == TilingLayout::Dwindle {
      return flatten_single_child_splits(&parent);
    }

    // Get children that are either tiling windows or split containers.
    let tiling_children = parent
      .children()
      .into_iter()
      .filter(|child| child.is_tiling_window() || child.is_split())
      .collect::<Vec<_>>();

    if tiling_children.len() == 1 {
      // Handle case where the parent is a split container and has a
      // single split container child.
      if let Some(split_child) = tiling_children[0].as_split() {
        flatten_split_container(split_child.clone())?;
        parent.set_tiling_direction(split_child.tiling_direction());
      }
    } else {
      let split_children = tiling_children
        .into_iter()
        .filter_map(|child| child.as_split().cloned())
        .collect::<Vec<_>>();

      for split_child in split_children.iter().filter(|split_child| {
        split_child.tiling_direction() == parent.tiling_direction()
      }) {
        // Additionally flatten redundant top-level split containers in
        // the child.
        if split_child.child_count() == 1 {
          if let Some(split_grandchild) =
            split_child.children()[0].as_split()
          {
            flatten_split_container(split_grandchild.clone())?;
          }
        }

        flatten_split_container(split_child.clone())?;
      }
    }
  }

  Ok(())
}

/// Flattens all split containers with a single child within the given
/// parent container.
fn flatten_single_child_splits(
  parent: &DirectionContainer,
) -> anyhow::Result<()> {
  let find_single_child_split = || {
    parent
      .descendants()
      .filter_map(|descendant| descendant.as_split().cloned())
      .find(|split| split.child_count() == 1)
  };

  while let Some(split) = find_single_child_split() {
    flatten_split_container(split)?;
  }

  // The parent itself doesn't split anything if its only tiling child is a
  // split container, so let it take over that split.
  let mut tiling_children = parent.tiling_children();

  if let (Some(TilingContainer::Split(split)), None) =
    (tiling_children.next(), tiling_children.next())
  {
    flatten_split_container(split.clone())?;
    parent.set_tiling_direction(split.tiling_direction());
  }

  Ok(())
}
