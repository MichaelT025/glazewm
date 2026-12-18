use std::{collections::HashMap, mem::ManuallyDrop};

use tokio::sync::mpsc;
use wm_common::{GapsConfig, TilingDirection, TilingLayout, WindowState};
use wm_platform::{Direction, Dispatcher, MouseDragEvent, Point};

use crate::{
  commands::{
    container::{
      attach_container, insertion_target_beside, set_focused_descendant,
      toggle_tiling_direction,
    },
    window::{
      swap_window_in_direction, unmanage_window, update_window_state,
    },
  },
  events::{handle_mouse_drag, tiling_resize_operation, MouseDrag},
  models::{Container, Monitor, TilingWindow, WindowContainer, Workspace},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters, WindowGetters,
  },
  user_config::UserConfig,
  wm_state::WmState,
};

/// Workspace area is 1680x1000.
pub struct TestWm {
  /// Dropping the state would reposition the (mock) native windows.
  pub state: ManuallyDrop<WmState>,
  pub config: UserConfig,
  pub workspace: Workspace,
  titles: HashMap<String, uuid::Uuid>,
}

impl TestWm {
  pub fn new(titles: &[&str]) -> Self {
    let (event_tx, _) = mpsc::unbounded_channel();
    let (exit_tx, _) = mpsc::unbounded_channel();
    let mut state = WmState::new(Dispatcher::mock(), event_tx, exit_tx);
    state.tiling_layout = TilingLayout::Dwindle;

    let workspace = Workspace::mock().call();
    let other_workspace = Workspace::mock().name("2".to_string()).call();
    let monitor = Monitor::mock()
      .workspaces(vec![workspace.clone(), other_workspace])
      .call();

    attach_container(
      &monitor.into(),
      &state.root_container.clone().into(),
      None,
    )
    .unwrap();

    let mut config = UserConfig::mock();
    config.value.gaps = GapsConfig::default();

    let mut wm = Self {
      state: ManuallyDrop::new(state),
      config,
      workspace,
      titles: HashMap::new(),
    };

    for title in titles {
      wm.open(title);
    }

    wm
  }

  /// Opens a window in the same way as `manage_window`.
  pub fn open(&mut self, title: &str) {
    let window = TilingWindow::mock().title(title.to_string()).call();

    let sibling = self
      .workspace
      .descendant_focus_order()
      .find_map(|container| container.as_tiling_container().ok());

    let (parent, index) = match sibling {
      Some(sibling) => {
        insertion_target_beside(&sibling, TilingLayout::Dwindle).unwrap()
      }
      None => (self.workspace.clone().into(), 0),
    };

    attach_container(&window.clone().into(), &parent, Some(index))
      .unwrap();
    set_focused_descendant(&window.clone().into(), None);
    self.titles.insert(title.to_string(), window.id());
  }

  pub fn window(&self, title: &str) -> WindowContainer {
    self
      .state
      .container_by_id(self.titles[title])
      .unwrap()
      .as_window_container()
      .unwrap()
  }

  pub fn focus(&self, title: &str) {
    set_focused_descendant(&self.window(title).into(), None);
  }

  pub fn close(&mut self, title: &str) {
    unmanage_window(self.window(title), &mut self.state).unwrap();
  }

  pub fn set_state(&mut self, title: &str, state: WindowState) {
    update_window_state(
      self.window(title),
      state,
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  pub fn toggle_split(&mut self, title: &str) {
    toggle_tiling_direction(
      self.window(title).into(),
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  pub fn swap(&mut self, title: &str, direction: &Direction) {
    swap_window_in_direction(
      self.window(title),
      direction,
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  pub fn start_mouse_resize(&mut self, title: &str, position: (i32, i32)) {
    let window = self.window(title);
    let window = window.as_tiling_window().unwrap();
    let position = to_point(position);

    self.state.mouse_drag = Some(MouseDrag::new(
      window.id(),
      position.clone(),
      tiling_resize_operation(window, &position).unwrap(),
    ));
  }

  pub fn drag_mouse(&mut self, position: (i32, i32)) {
    let event = MouseDragEvent::Move {
      position: to_point(position),
    };
    handle_mouse_drag(&event, &mut self.state, &self.config).unwrap();
  }

  pub fn end_mouse_drag(&mut self, position: (i32, i32)) {
    let event = MouseDragEvent::End {
      position: to_point(position),
    };
    handle_mouse_drag(&event, &mut self.state, &self.config).unwrap();
    assert!(self.state.mouse_drag.is_none());
  }

  pub fn mouse_resize(
    &mut self,
    title: &str,
    from: (i32, i32),
    to: (i32, i32),
  ) {
    self.start_mouse_resize(title, from);
    self.drag_mouse(to);
    self.end_mouse_drag(to);
  }

  /// Gets the layout, e.g. `H[A V[B C]]`.
  pub fn layout(&self) -> String {
    format_container(&self.workspace.clone().into())
  }

  /// Gets the position and size of a window.
  pub fn rect(&self, title: &str) -> (i32, i32, i32, i32) {
    let rect = self.window(title).to_rect().unwrap();
    (rect.x(), rect.y(), rect.width(), rect.height())
  }
}

fn to_point((x, y): (i32, i32)) -> Point {
  Point { x, y }
}

fn format_container(container: &Container) -> String {
  if let Ok(window) = container.as_window_container() {
    return window.native_properties().title;
  }

  let direction = match container
    .as_direction_container()
    .unwrap()
    .tiling_direction()
  {
    TilingDirection::Horizontal => "H",
    TilingDirection::Vertical => "V",
  };

  let children = container
    .tiling_children()
    .map(|child| format_container(&child.into()))
    .collect::<Vec<_>>();

  format!("{direction}[{}]", children.join(" "))
}
