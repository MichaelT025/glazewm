use anyhow::Context;
use wm_common::try_warn;
use wm_platform::DisplayEvent;

use crate::{
  commands::monitor::{
    add_monitor, move_bounded_workspaces_to_new_monitor, remove_monitor,
    sort_monitors, update_monitor,
  },
  models::{Monitor, NativeMonitorProperties},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub fn handle_display_settings_changed(
  event: DisplayEvent,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  // Ignore the event if retrieval of the displays or their properties
  // fails (can happen transiently during sleep/wake).
  let displays = try_warn!(state
    .dispatcher
    .sorted_displays()
    .map_err(anyhow::Error::from)
    .and_then(|displays| {
      displays
        .into_iter()
        .map(|display| {
          let properties = NativeMonitorProperties::try_from(&display)?;
          Ok((display, properties))
        })
        .try_collect::<Vec<_>>()
    }));

  // Ignore device changes that are unrelated to displays (e.g. unplugging
  // a USB device). Other events always need a redraw, since the OS
  // might've moved windows even if the displays are back to how they were.
  if event == DisplayEvent::DeviceChanged
    && is_unchanged(
      &state.monitors(),
      displays.iter().map(|(_, properties)| properties),
    )
  {
    return Ok(());
  }

  tracing::info!("Display settings changed.");

  let mut pending_monitors = state.monitors();
  let mut unmatched_displays = Vec::new();

  // Match each display to an existing monitor and update it.
  for (display, properties) in displays {
    match find_matching_monitor(&pending_monitors, &properties) {
      Some((monitor, index)) => {
        update_monitor(monitor, &display, properties, state)?;
        pending_monitors.remove(index);
      }
      None => unmatched_displays.push((display, properties)),
    }
  }

  let mut new_monitors: Vec<Monitor> = Vec::new();

  // Pair unmatched displays with unmatched monitors, or add new ones.
  for (display, properties) in unmatched_displays {
    if pending_monitors.is_empty() {
      let monitor = add_monitor(display, properties, state)?;
      new_monitors.push(monitor);
    } else {
      let monitor = pending_monitors.remove(0);
      update_monitor(&monitor, &display, properties, state)?;
    }
  }

  // Remove monitors that no longer have a corresponding display and move
  // their workspaces to other monitors.
  //
  // Prevent removal of the last monitor (i.e. for when all monitors are
  // disconnected). This will cause the WM's monitors to temporarily
  // mismatch the OS monitor state, however, it'll be updated correctly
  // when a new monitor is connected again.
  for monitor in pending_monitors {
    if state.monitors().len() > 1 {
      remove_monitor(monitor, state, config)?;
    }
  }

  // Sort monitors by position.
  sort_monitors(&state.root_container)?;

  for new_monitor in new_monitors {
    move_bounded_workspaces_to_new_monitor(&new_monitor, state, config)?;
  }

  for window in state.windows() {
    // Display setting changes can spread windows out sporadically, so mark
    // all windows as needing a DPI adjustment (just in case).
    window.set_has_pending_dpi_adjustment(true);

    // Need to update floating position of moved windows when a monitor is
    // disconnected or if the primary display is changed. The primary
    // display dictates the position of 0,0.
    let workspace = window.workspace().context("No workspace.")?;

    let should_recenter = if window.has_custom_floating_placement() {
      let monitor_rect =
        workspace.monitor().context("No monitor.")?.to_rect()?;

      // Keep the placement if it's still on the monitor. This is compared
      // with the monitor instead of the workspace, since windows can be
      // placed within the outer gaps.
      window.floating_placement().intersection_area(&monitor_rect) == 0
    } else {
      true
    };

    if should_recenter {
      window.set_floating_placement(
        window
          .floating_placement()
          .translate_to_center(&workspace.to_rect()?),
      );
    }
  }

  // Redraw full container tree.
  state
    .pending_sync
    .queue_container_to_redraw(state.root_container.clone());

  Ok(())
}

/// Whether the displays are the same as the existing monitors.
fn is_unchanged<'a>(
  monitors: &[Monitor],
  mut displays: impl ExactSizeIterator<Item = &'a NativeMonitorProperties>,
) -> bool {
  displays.len() == monitors.len()
    && displays.all(|properties| {
      monitors
        .iter()
        .any(|monitor| monitor.native_properties() == *properties)
    })
}

/// Finds the monitor matching the given display properties.
///
/// Returns the monitor and its index within the list of monitors.
fn find_matching_monitor<'a>(
  monitors: &'a [Monitor],
  properties: &NativeMonitorProperties,
) -> Option<(&'a Monitor, usize)> {
  monitors.iter().enumerate().find_map(|(index, monitor)| {
    let existing = monitor.native_properties();

    let is_match = {
      #[cfg(target_os = "macos")]
      {
        existing.device_uuid == properties.device_uuid
      }

      // On Windows, match the monitor by:
      // 1. Its handle
      // 2. Its device path
      // 3. Its hardware ID (if unique)
      //
      // Monitor handles and device paths are unique, but can change over
      // time. The hardware ID is not guaranteed to be unique, so we
      // match against that last.
      #[cfg(target_os = "windows")]
      {
        existing.handle == properties.handle
          || existing.device_path.as_deref().is_some_and(|device_path| {
            properties.device_path.as_deref() == Some(device_path)
          })
          || existing.hardware_id.as_deref().is_some_and(|hardware_id| {
            let is_unique = monitors
              .iter()
              .filter(|other_monitor| {
                other_monitor.native_properties().hardware_id.as_deref()
                  == Some(hardware_id)
              })
              .count()
              == 1;

            is_unique
              && properties.hardware_id.as_deref() == Some(hardware_id)
          })
      }
    };

    is_match.then_some((monitor, index))
  })
}

#[cfg(test)]
mod tests {
  use wm_platform::Rect;

  use super::*;

  fn properties(name: &str, width: i32) -> NativeMonitorProperties {
    NativeMonitorProperties::mock()
      .device_name(name.to_string())
      .working_area(Rect::from_xy(0, 0, width, 1000))
      .call()
  }

  fn monitor(name: &str, width: i32) -> Monitor {
    Monitor::mock()
      .device_name(name.to_string())
      .working_area(Rect::from_xy(0, 0, width, 1000))
      .call()
  }

  #[test]
  fn detects_unchanged_displays() {
    let monitors = [monitor("1", 1680), monitor("2", 1920)];

    let displays = [properties("1", 1680), properties("2", 1920)];
    assert!(is_unchanged(&monitors, displays.iter()));

    // The order of displays is irrelevant.
    let reordered = [properties("2", 1920), properties("1", 1680)];
    assert!(is_unchanged(&monitors, reordered.iter()));
  }

  #[test]
  fn detects_changed_displays() {
    let monitors = [monitor("1", 1680), monitor("2", 1920)];

    let resized = [properties("1", 1680), properties("2", 1800)];
    assert!(!is_unchanged(&monitors, resized.iter()));

    let removed = [properties("1", 1680)];
    assert!(!is_unchanged(&monitors, removed.iter()));

    let added = [
      properties("1", 1680),
      properties("2", 1920),
      properties("3", 1920),
    ];
    assert!(!is_unchanged(&monitors, added.iter()));
  }
}
