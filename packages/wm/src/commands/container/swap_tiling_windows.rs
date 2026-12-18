use anyhow::Context;

use super::set_focused_descendant;
use crate::{
  models::TilingWindow,
  traits::{CommonGetters, TilingSizeGetters},
};

/// Swaps the positions of two tiling windows.
///
/// Each window takes over the size of the other window, so the layout
/// itself stays the same. Focus stays on the window that had it.
pub fn swap_tiling_windows(
  window_a: &TilingWindow,
  window_b: &TilingWindow,
) -> anyhow::Result<()> {
  let parent_a = window_a.parent().context("No parent.")?;
  let parent_b = window_b.parent().context("No parent.")?;

  let index_a = window_a.index();
  let index_b = window_b.index();

  let focused_window = [window_a, window_b]
    .into_iter()
    .find(|window| window.has_focus(None));

  if parent_a == parent_b {
    parent_a.borrow_children_mut().swap(index_a, index_b);
  } else {
    let focus_index_a = window_a.focus_index();
    let focus_index_b = window_b.focus_index();

    parent_a.borrow_children_mut()[index_a] = window_b.clone().into();
    parent_b.borrow_children_mut()[index_b] = window_a.clone().into();

    parent_a.borrow_child_focus_order_mut()[focus_index_a] = window_b.id();
    parent_b.borrow_child_focus_order_mut()[focus_index_b] = window_a.id();

    *window_a.borrow_parent_mut() = Some(parent_b);
    *window_b.borrow_parent_mut() = Some(parent_a);
  }

  let size_a = window_a.tiling_size();
  window_a.set_tiling_size(window_b.tiling_size());
  window_b.set_tiling_size(size_a);

  if let Some(focused_window) = focused_window {
    set_focused_descendant(&focused_window.clone().into(), None);
  }

  Ok(())
}
