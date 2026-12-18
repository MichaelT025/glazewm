use crate::{
  models::TilingContainer,
  traits::{CommonGetters, TilingSizeGetters, MIN_TILING_SIZE},
};

pub fn resize_tiling_container(
  container_to_resize: &TilingContainer,
  target_size: f32,
) {
  let tiling_siblings =
    container_to_resize.tiling_siblings().collect::<Vec<_>>();

  // Ignore cases where the container is the only child.
  if tiling_siblings.is_empty() {
    container_to_resize.set_tiling_size(1.);
    return;
  }

  // Prevent the container from being smaller than the minimum size, and
  // larger than the space available from sibling containers.
  #[allow(clippy::cast_precision_loss)]
  let clamped_target_size = target_size.clamp(
    MIN_TILING_SIZE,
    1. - (tiling_siblings.len() as f32 * MIN_TILING_SIZE),
  );

  let size_delta = clamped_target_size - container_to_resize.tiling_size();
  container_to_resize.set_tiling_size(clamped_target_size);

  distribute_tiling_size(&tiling_siblings, -size_delta);
}

/// Grows or shrinks containers by a total of `size_delta`.
///
/// Containers are resized in proportion to their current size (i.e. larger
/// containers are shrunk more).
pub fn distribute_tiling_size(
  containers: &[TilingContainer],
  size_delta: f32,
) {
  // Get available tiling size amongst the containers.
  let available_size = containers.iter().fold(0.0, |sum, container| {
    sum + container.tiling_size() - MIN_TILING_SIZE
  });

  for container in containers {
    // Get percentage of resize that affects this container. This can't be
    // based on the current size if all containers have the minimum size.
    #[allow(clippy::cast_precision_loss)]
    let resize_factor = if available_size > f32::EPSILON {
      (container.tiling_size() - MIN_TILING_SIZE) / available_size
    } else {
      1. / containers.len() as f32
    };

    container.set_tiling_size(
      container.tiling_size() + resize_factor * size_delta,
    );
  }
}
