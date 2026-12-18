use anyhow::Context;

use crate::{
  keybinding_descriptions::keybinding_viewer_content,
  traits::CommonGetters, user_config::UserConfig, wm_state::WmState,
};

/// Toggles the keybinding viewer overlay on the focused monitor.
pub fn toggle_keybinding_viewer(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let monitor = state
    .focused_container()
    .and_then(|container| container.monitor())
    .context("No focused monitor.")?;

  let native_properties = monitor.native_properties();
  let accent_color = config
    .value
    .window_effects
    .focused_window
    .border
    .color
    .clone();

  let content = keybinding_viewer_content(&config.value, accent_color);

  state.keybinding_viewer.toggle(
    content,
    &native_properties.working_area,
    native_properties.scale_factor,
  )?;

  Ok(())
}
