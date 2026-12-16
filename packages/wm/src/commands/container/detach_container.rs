use anyhow::Context;

use super::{distribute_tiling_size, flatten_single_child_parents};
use crate::{
  models::Container,
  traits::{CommonGetters, TilingSizeGetters},
};

/// Removes a container from the tree.
///
/// If the container is a tiling container, the siblings will be resized to
/// fill the freed up space. Will flatten empty parent split containers.
#[allow(clippy::needless_pass_by_value)]
pub fn detach_container(child_to_remove: Container) -> anyhow::Result<()> {
  // Flatten parent split containers that'll be empty after removing the
  // child.
  flatten_single_child_parents(&child_to_remove)?;

  let parent = child_to_remove.parent().context("No parent.")?;

  parent
    .borrow_children_mut()
    .retain(|c| c.id() != child_to_remove.id());

  parent
    .borrow_child_focus_order_mut()
    .retain(|id| *id != child_to_remove.id());

  *child_to_remove.borrow_parent_mut() = None;

  // Resize the siblings if it is a tiling container.
  if let Ok(child_to_remove) = child_to_remove.as_tiling_container() {
    let tiling_siblings = parent.tiling_children().collect::<Vec<_>>();

    // Adjust size of the siblings based on the freed up space.
    distribute_tiling_size(
      &tiling_siblings,
      child_to_remove.tiling_size(),
    );
  }

  Ok(())
}
