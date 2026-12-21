use anyhow::Context;
use tracing::info;
use wm_common::{DisplayState, WindowRuleEvent, WindowState, WmEvent};
use wm_platform::NativeWindow;

use crate::{
  commands::{
    container::set_focused_descendant,
    window::{run_window_rules, show_scratchpad},
    workspace::focus_workspace,
  },
  models::{Container, WorkspaceTarget},
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub fn handle_window_focused(
  native_window: &NativeWindow,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let found_window = state.window_from_native(native_window);
  let focused_container =
    state.focused_container().context("No focused container.")?;

  // Update the focus sync state. If the OS focused window is not same as
  // the WM's focused container, then the focus is not synced.
  state.is_focus_synced = match focused_container.as_window_container() {
    Ok(window) => *window.native() == *native_window,
    _ => native_window.is_desktop_window().unwrap_or(false),
  };

  // Handle overriding focus on close/minimize. After a window is closed
  // or minimized, the OS or the closed application might automatically
  // switch focus to a different window. To force focus to go to the WM's
  // target focus container, we reassign any focus events 100ms after
  // close/minimize. This will cause focus to briefly flicker to the OS
  // focus target and then to the WM's focus target.
  if should_override_focus(state) {
    state.pending_sync.queue_focus_change();
    return Ok(());
  }

  let has_closed_popup = state
    .popup_closed_timestamp
    .take()
    .is_some_and(|time| time.elapsed().as_millis() < 100);

  // Handle overriding focus after a popup (e.g. an app launcher) is closed
  // on an empty workspace. The OS then focuses a window on another
  // workspace, which is also where the launched app would get opened.
  //
  // Only a single focus event is overridden, so that the popup can still
  // switch to a window by itself.
  if has_closed_popup
    && found_window.is_some()
    && has_no_visible_focus(&focused_container)
  {
    info!("Retaining focus on empty workspace after popup was closed.");
    state.pending_sync.queue_focus_change();
    return Ok(());
  }

  state.focused_popup = (found_window.is_none()
    && !native_window.is_desktop_window().unwrap_or(false)
    && !is_shell_window(native_window))
  .then(|| native_window.clone());

  // Ignore the focus event if window is being hidden by the WM.
  if let Some(window) = &found_window {
    if window.display_state() == DisplayState::Hiding {
      return Ok(());
    }
  }

  // Focus effect should be updated for any change in focus that shouldn't
  // be overwritten. The incoming focus event at this point is either:
  //  1. WM's focus container (window or workspace). This is the desktop
  //     window in the case of a workspace.
  //  2. An ignored window.
  //  3. A window that received manual focus.
  state.pending_sync.queue_focused_effect_update();

  if let Some(window) = found_window {
    let workspace = window.workspace().context("No workspace")?;

    // Native focus has been synced to the WM's focused container.
    if focused_container == window.clone().into() {
      state.is_focus_synced = true;
      state.pending_sync.queue_workspace_to_reorder(workspace);
      return Ok(());
    }

    info!("Window manually focused: {window}");

    // Handle focus events from windows on hidden workspaces. For example,
    // if Discord is forcefully shown by the OS when it's on a hidden
    // workspace, switch focus to Discord's workspace.
    if window.display_state() == DisplayState::Hidden {
      info!("Focusing off-screen window: {window}");

      if workspace.is_scratchpad() {
        show_scratchpad(Some(window.clone()), state, config)?;
      } else {
        focus_workspace(
          WorkspaceTarget::Name(workspace.config().name),
          state,
          config,
        )?;
      }
    }

    // Update the WM's focus state.
    set_focused_descendant(&window.clone().into(), None);

    // Run window rules for focus events.
    run_window_rules(
      window.clone(),
      &WindowRuleEvent::Focus,
      state,
      config,
    )?;

    state.is_focus_synced = true;

    // The window might've been moved to a different workspace.
    if let Some(workspace) = window.workspace() {
      state.pending_sync.queue_workspace_to_reorder(workspace);
    }

    // Broadcast the focus change event.
    state.emit_event(WmEvent::FocusChanged {
      focused_container: window.to_dto()?,
    });
  }

  Ok(())
}

/// Whether the window belongs to the Windows shell (e.g. the taskbar,
/// start menu, or Alt+Tab).
///
/// These are used for switching between windows, so a focus change after
/// they're closed is intentional.
fn is_shell_window(native_window: &NativeWindow) -> bool {
  const SHELL_PROCESSES: [&str; 4] = [
    "explorer",
    "SearchHost",
    "ShellExperienceHost",
    "StartMenuExperienceHost",
  ];

  native_window.process_name().is_ok_and(|process_name| {
    SHELL_PROCESSES.iter().any(|shell_process| {
      process_name.eq_ignore_ascii_case(shell_process)
    })
  })
}

/// Whether the WM's focus is on an empty workspace, or on a workspace
/// where all windows are minimized.
fn has_no_visible_focus(focused_container: &Container) -> bool {
  match focused_container.as_window_container() {
    Ok(window) => window.state() == WindowState::Minimized,
    Err(_) => focused_container.is_workspace(),
  }
}

/// Returns true if focus should be reassigned to the WM's focus container.
fn should_override_focus(state: &WmState) -> bool {
  let has_recent_unmanage = state
    .unmanaged_or_minimized_timestamp
    .is_some_and(|time| time.elapsed().as_millis() < 100);

  has_recent_unmanage && !state.is_focus_synced
}

// LINT: The tests tell windows apart by handles, which only exist on
// Windows.
#[cfg(all(test, target_os = "windows"))]
mod tests {
  use super::*;
  use crate::{
    commands::container::attach_container,
    events::{handle_window_destroyed, handle_window_hidden},
    models::{Monitor, TilingWindow, Workspace},
    test_wm::TestWm,
  };

  const LAUNCHER_HANDLE: isize = 0x7fff_fff1;
  const OTHER_WINDOW_HANDLE: isize = 0x7fff_fff2;

  /// Creates a WM where an empty workspace has focus, and a window is open
  /// on a second monitor.
  fn wm_with_empty_workspace() -> (TestWm, NativeWindow, NativeWindow) {
    let wm = TestWm::new(&[]);

    let other_window = TilingWindow::mock()
      .native(NativeWindow::mock_with_handle(OTHER_WINDOW_HANDLE))
      .call();
    let other_monitor = Monitor::mock()
      .workspaces(vec![Workspace::mock()
        .name("3".to_string())
        .tiling_containers(vec![other_window.into()])
        .call()])
      .call();

    attach_container(
      &other_monitor.into(),
      &wm.state.root_container.clone().into(),
      None,
    )
    .unwrap();
    set_focused_descendant(&wm.workspace.clone().into(), None);

    (
      wm,
      NativeWindow::mock_with_handle(LAUNCHER_HANDLE),
      NativeWindow::mock_with_handle(OTHER_WINDOW_HANDLE),
    )
  }

  fn focus_event(wm: &mut TestWm, window: &NativeWindow) {
    handle_window_focused(window, &mut wm.state, &mut wm.config).unwrap();
  }

  fn has_focused_empty_workspace(wm: &TestWm) -> bool {
    wm.state.focused_container() == Some(wm.workspace.clone().into())
  }

  #[test]
  fn retains_focus_on_empty_workspace_when_launcher_is_hidden() {
    let (mut wm, launcher, other) = wm_with_empty_workspace();

    focus_event(&mut wm, &launcher);
    handle_window_hidden(&launcher, &mut wm.state, &wm.config).unwrap();
    focus_event(&mut wm, &other);

    assert!(has_focused_empty_workspace(&wm));
    assert!(wm.state.pending_sync.needs_focus_update());
  }

  #[test]
  fn retains_focus_on_empty_workspace_when_launcher_is_destroyed() {
    let (mut wm, launcher, other) = wm_with_empty_workspace();

    focus_event(&mut wm, &launcher);
    handle_window_destroyed(launcher.id(), &mut wm.state).unwrap();
    focus_event(&mut wm, &other);

    assert!(has_focused_empty_workspace(&wm));
  }

  #[test]
  fn follows_focus_when_launcher_switches_to_a_window() {
    let (mut wm, launcher, other) = wm_with_empty_workspace();

    // The launcher is hidden, and only then activates the window.
    focus_event(&mut wm, &launcher);
    handle_window_hidden(&launcher, &mut wm.state, &wm.config).unwrap();
    focus_event(&mut wm, &other);
    focus_event(&mut wm, &other);

    assert!(!has_focused_empty_workspace(&wm));
  }

  #[test]
  fn follows_focus_when_window_is_clicked_while_launcher_is_open() {
    let (mut wm, launcher, other) = wm_with_empty_workspace();

    // The launcher closes itself after losing focus.
    focus_event(&mut wm, &launcher);
    focus_event(&mut wm, &other);
    handle_window_hidden(&launcher, &mut wm.state, &wm.config).unwrap();

    assert!(!has_focused_empty_workspace(&wm));
    assert!(wm.state.popup_closed_timestamp.is_none());
  }

  #[test]
  fn ignores_unfocused_popups_that_are_closed() {
    let (mut wm, launcher, other) = wm_with_empty_workspace();

    handle_window_hidden(&launcher, &mut wm.state, &wm.config).unwrap();
    focus_event(&mut wm, &other);

    assert!(!has_focused_empty_workspace(&wm));
  }
}
