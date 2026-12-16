use crate::{DragModifier, MouseDragTracker};

/// Platform-specific hook for [`MouseDragListener`].
///
/// TODO: Not implemented on macOS.
#[derive(Debug)]
pub(crate) struct MouseDragHook;

impl MouseDragHook {
  #[allow(clippy::unnecessary_wraps)]
  pub(crate) fn new(
    _modifier: DragModifier,
    _tracker: MouseDragTracker,
  ) -> crate::Result<Self> {
    tracing::warn!("Dragging windows with a modifier isn't supported.");
    Ok(Self)
  }
}
