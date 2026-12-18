use wm_common::{ContainerDto, FloatingStateConfig, WindowState};

use super::{
  move_to_scratchpad, move_window_to_workspace, show_scratchpad,
  toggle_scratchpad,
};
use crate::{
  commands::workspace::focus_workspace,
  models::WorkspaceTarget,
  test_wm::TestWm,
  traits::{CommonGetters, WindowGetters},
};

impl TestWm {
  pub fn move_to_scratchpad(&mut self, title: &str) {
    move_to_scratchpad(self.window(title), &mut self.state, &self.config)
      .unwrap();
  }

  pub fn toggle_scratchpad(&mut self) {
    toggle_scratchpad(&mut self.state, &self.config).unwrap();
  }

  pub fn focus_workspace(&mut self, name: &str) {
    focus_workspace(
      WorkspaceTarget::Name(name.to_string()),
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  /// Gets the name of the workspace that a window is shown on. `None` if
  /// the window is hidden.
  fn shown_on(&self, title: &str) -> Option<String> {
    self
      .window(title)
      .workspace()
      .filter(crate::models::Workspace::is_displayed)
      .map(|workspace| workspace.config().name)
  }

  fn focused(&self) -> String {
    self
      .state
      .focused_container()
      .unwrap()
      .as_window_container()
      .map_or_else(
        |_| "workspace".to_string(),
        |window| window.native_properties().title,
      )
  }

  fn has_hidden_workspace(&self) -> bool {
    self
      .state
      .workspaces()
      .iter()
      .any(crate::models::Workspace::is_scratchpad)
  }
}

#[test]
fn toggles_windows_on_focused_workspace() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  assert_eq!(wm.focused(), "C");

  wm.move_to_scratchpad("C");
  assert_eq!(wm.layout(), "H[A B]");
  assert_eq!(wm.focused(), "B");
  assert_eq!(wm.shown_on("C"), None);

  wm.toggle_scratchpad();
  assert_eq!(wm.layout(), "H[A B]");
  assert_eq!(wm.focused(), "C");
  assert_eq!(wm.shown_on("C").as_deref(), Some("1"));
  assert!(!wm.has_hidden_workspace());

  // Centered, and above all other windows.
  assert_eq!(wm.rect("C"), (210, 125, 1260, 750));
  assert!(matches!(
    wm.window("C").state(),
    WindowState::Floating(FloatingStateConfig {
      shown_on_top: true,
      ..
    })
  ));

  wm.toggle_scratchpad();
  assert_eq!(wm.shown_on("C"), None);
  assert_eq!(wm.focused(), "B");
}

#[test]
fn focuses_last_focused_scratchpad_window() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.move_to_scratchpad("C");
  wm.move_to_scratchpad("B");
  wm.toggle_scratchpad();
  assert_eq!(wm.focused(), "B");

  wm.focus("C");
  wm.toggle_scratchpad();
  assert_eq!(wm.focused(), "A");

  wm.toggle_scratchpad();
  assert_eq!(wm.focused(), "C");
  assert_eq!(wm.shown_on("B").as_deref(), Some("1"));
}

#[test]
fn hides_scratchpad_when_switching_workspaces() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  wm.toggle_scratchpad();

  wm.focus_workspace("2");
  assert_eq!(wm.shown_on("B"), None);
  assert_eq!(wm.focused(), "workspace");

  wm.toggle_scratchpad();
  assert_eq!(wm.shown_on("B").as_deref(), Some("2"));
  assert_eq!(wm.focused(), "B");

  wm.toggle_scratchpad();
  assert_eq!(wm.focused(), "workspace");

  wm.focus_workspace("1");
  assert_eq!(wm.focused(), "A");
  assert_eq!(wm.shown_on("B"), None);
}

#[test]
fn hidden_windows_cant_be_reached_via_workspaces() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");

  let workspaces = wm
    .state
    .sorted_workspaces(&wm.config)
    .iter()
    .map(|workspace| workspace.config().name)
    .collect::<Vec<_>>();

  assert_eq!(workspaces, ["1", "2"]);
  assert!(wm.has_hidden_workspace());

  for target in [
    WorkspaceTarget::NextActive,
    WorkspaceTarget::PreviousActive,
    WorkspaceTarget::NextActiveInMonitor,
    WorkspaceTarget::PreviousActiveInMonitor,
  ] {
    let (name, _) = wm
      .state
      .workspace_by_target(&wm.workspace, target, &wm.config)
      .unwrap();
    assert_eq!(name.as_deref(), Some("2"));
  }
}

#[test]
fn child_focus_order_returns_every_child_once() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  let monitor = wm.workspace.monitor().unwrap();

  let names = monitor
    .child_focus_order()
    .take(10)
    .map(|child| child.as_workspace().unwrap().config().name)
    .collect::<Vec<_>>();

  assert_eq!(names.len(), 3, "{names:?}");
  assert_eq!(names[0], "1");
}

#[test]
fn scratchpad_is_never_displayed() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  let monitor = wm.workspace.monitor().unwrap();

  // Put the scratchpad first in the focus order.
  monitor
    .borrow_child_focus_order_mut()
    .make_contiguous()
    .reverse();

  let displayed = monitor.displayed_workspace().unwrap();
  assert!(!displayed.is_scratchpad());

  monitor.move_scratchpad_to_focus_end();
  assert!(!wm.state.focused_container().unwrap().is_detached());
  assert_eq!(monitor.child_focus_order().count(), 3);
}

#[test]
fn hidden_workspace_is_excluded_from_queries() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  let monitor = wm.workspace.monitor().unwrap();

  let ContainerDto::Monitor(dto) = monitor.to_dto().unwrap() else {
    panic!("Not a monitor.");
  };

  assert_eq!(dto.children.len(), 2);
  assert_eq!(dto.child_focus_order.len(), 2);
}

#[test]
fn moving_to_workspace_removes_window_from_scratchpad() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  wm.toggle_scratchpad();

  move_window_to_workspace(
    &wm.window("B"),
    WorkspaceTarget::Name("2".to_string()),
    &mut wm.state,
    &wm.config,
  )
  .unwrap();

  assert_eq!(wm.state.scratchpad_windows(), vec![]);
  assert!(matches!(
    wm.window("B").state(),
    WindowState::Floating(FloatingStateConfig {
      shown_on_top: false,
      ..
    })
  ));

  // Nothing to toggle.
  wm.toggle_scratchpad();
  assert_eq!(wm.window("B").workspace().unwrap().config().name, "2");
}

#[test]
fn tiling_removes_window_from_scratchpad() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  wm.toggle_scratchpad();
  wm.set_state("B", WindowState::Tiling);

  assert_eq!(wm.layout(), "H[A B]");
  assert_eq!(wm.state.scratchpad_windows(), vec![]);
}

#[test]
fn hidden_window_can_be_shown_after_window_rule_tiles_it() {
  let mut wm = TestWm::new(&["A", "B"]);
  wm.move_to_scratchpad("B");
  wm.set_state("B", WindowState::Tiling);

  wm.toggle_scratchpad();
  assert_eq!(wm.layout(), "H[A B]");
  assert_eq!(wm.focused(), "B");
}

#[test]
fn closed_windows_are_removed_from_scratchpad() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.move_to_scratchpad("B");
  wm.move_to_scratchpad("C");
  wm.close("B");
  wm.toggle_scratchpad();

  assert_eq!(wm.focused(), "C");
  assert_eq!(wm.state.scratchpad_windows().len(), 1);
}

#[test]
fn can_show_specific_window() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.move_to_scratchpad("B");
  wm.move_to_scratchpad("C");

  let window = wm.window("B");
  show_scratchpad(Some(window), &mut wm.state, &wm.config).unwrap();
  assert_eq!(wm.focused(), "B");
  assert_eq!(wm.shown_on("C").as_deref(), Some("1"));
}

#[test]
fn last_window_on_workspace_can_be_moved() {
  let mut wm = TestWm::new(&["A"]);
  wm.move_to_scratchpad("A");
  assert_eq!(wm.layout(), "H[]");
  assert_eq!(wm.focused(), "workspace");
  assert!(wm.workspace.is_displayed());

  wm.toggle_scratchpad();
  assert_eq!(wm.focused(), "A");
}
