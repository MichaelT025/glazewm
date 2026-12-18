use std::{collections::HashMap, mem::ManuallyDrop};

use tokio::sync::mpsc;
use wm_common::{
  FloatingStateConfig, GapsConfig, TilingDirection, TilingLayout,
  WindowState,
};
use wm_platform::{
  Direction, Dispatcher, LengthValue, MouseDragEvent, Point,
};

use super::{
  attach_container, insertion_target_beside, set_focused_descendant,
  toggle_tiling_direction,
};
use crate::{
  commands::window::{
    move_window_in_direction, move_window_to_workspace, resize_window,
    swap_window_in_direction, unmanage_window, update_window_state,
  },
  events::{handle_mouse_drag, tiling_resize_operation, MouseDrag},
  models::{
    Container, Monitor, TilingWindow, WindowContainer, Workspace,
    WorkspaceTarget,
  },
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters, WindowGetters,
  },
  user_config::UserConfig,
  wm_state::WmState,
};

/// Workspace area is 1680x1000.
struct TestWm {
  /// Dropping the state would reposition the (mock) native windows.
  state: ManuallyDrop<WmState>,
  config: UserConfig,
  workspace: Workspace,
  titles: HashMap<String, uuid::Uuid>,
}

impl TestWm {
  fn new(titles: &[&str]) -> Self {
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
  fn open(&mut self, title: &str) {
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

  fn window(&self, title: &str) -> WindowContainer {
    self
      .state
      .container_by_id(self.titles[title])
      .unwrap()
      .as_window_container()
      .unwrap()
  }

  fn focus(&self, title: &str) {
    set_focused_descendant(&self.window(title).into(), None);
  }

  fn close(&mut self, title: &str) {
    unmanage_window(self.window(title), &mut self.state).unwrap();
  }

  fn set_state(&mut self, title: &str, state: WindowState) {
    update_window_state(
      self.window(title),
      state,
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  fn toggle_split(&mut self, title: &str) {
    toggle_tiling_direction(
      self.window(title).into(),
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  fn swap(&mut self, title: &str, direction: &Direction) {
    swap_window_in_direction(
      self.window(title),
      direction,
      &mut self.state,
      &self.config,
    )
    .unwrap();
  }

  fn start_mouse_resize(&mut self, title: &str, position: (i32, i32)) {
    let window = self.window(title);
    let window = window.as_tiling_window().unwrap();
    let position = to_point(position);

    self.state.mouse_drag = Some(MouseDrag::new(
      window.id(),
      position.clone(),
      tiling_resize_operation(window, &position).unwrap(),
    ));
  }

  fn drag_mouse(&mut self, position: (i32, i32)) {
    let event = MouseDragEvent::Move {
      position: to_point(position),
    };
    handle_mouse_drag(&event, &mut self.state, &self.config).unwrap();
  }

  fn end_mouse_drag(&mut self, position: (i32, i32)) {
    let event = MouseDragEvent::End {
      position: to_point(position),
    };
    handle_mouse_drag(&event, &mut self.state, &self.config).unwrap();
    assert!(self.state.mouse_drag.is_none());
  }

  fn mouse_resize(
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
  fn layout(&self) -> String {
    format_container(&self.workspace.clone().into())
  }

  /// Gets the position and size of a window.
  fn rect(&self, title: &str) -> (i32, i32, i32, i32) {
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

#[test]
fn new_windows_split_longest_side_of_focused_window() {
  let mut wm = TestWm::new(&["A", "B", "C", "D"]);

  assert_eq!(wm.layout(), "H[A V[B H[C D]]]");
  assert_eq!(wm.rect("A"), (0, 0, 840, 1000));
  assert_eq!(wm.rect("B"), (840, 0, 840, 500));
  assert_eq!(wm.rect("C"), (840, 500, 420, 500));
  assert_eq!(wm.rect("D"), (1260, 500, 420, 500));

  wm.focus("A");
  wm.open("E");

  assert_eq!(wm.layout(), "H[V[A E] V[B H[C D]]]");
  assert_eq!(wm.rect("E"), (0, 500, 840, 500));
}

#[test]
fn closing_window_returns_space_to_other_half() {
  let mut wm = TestWm::new(&["A", "B", "C", "D"]);

  wm.close("D");
  assert_eq!(wm.layout(), "H[A V[B C]]");
  assert_eq!(wm.rect("C"), (840, 500, 840, 500));

  wm.close("A");
  assert_eq!(wm.layout(), "V[B C]");
  assert_eq!(wm.rect("B"), (0, 0, 1680, 500));

  wm.close("B");
  wm.close("C");
  wm.open("E");
  wm.open("F");
  assert_eq!(wm.layout(), "H[E F]");
}

#[test]
fn closing_window_keeps_nested_splits_with_same_direction() {
  let mut wm = TestWm::new(&["A", "B", "C", "D"]);
  wm.toggle_split("B");
  assert_eq!(wm.layout(), "H[A H[B H[C D]]]");

  wm.close("D");
  assert_eq!(wm.layout(), "H[A H[B C]]");
  assert_eq!(wm.rect("A"), (0, 0, 840, 1000));
  assert_eq!(wm.rect("C"), (1260, 0, 420, 1000));

  wm.close("C");
  assert_eq!(wm.layout(), "H[A B]");
  assert_eq!(wm.rect("B"), (840, 0, 840, 1000));
}

#[test]
fn toggling_direction_turns_split_and_is_reversible() {
  let mut wm = TestWm::new(&["A", "B", "C"]);

  wm.toggle_split("C");
  assert_eq!(wm.rect("B"), (840, 0, 420, 1000));
  assert_eq!(wm.rect("C"), (1260, 0, 420, 1000));

  wm.toggle_split("C");
  assert_eq!(wm.layout(), "H[A V[B C]]");

  wm.toggle_split("A");
  assert_eq!(wm.layout(), "V[A V[B C]]");
  assert_eq!(wm.rect("A"), (0, 0, 1680, 500));
}

#[test]
fn swap_keeps_layout_and_focus() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.focus("A");

  // The last focused window on the right is C.
  wm.swap("A", &Direction::Right);
  assert_eq!(wm.layout(), "H[C V[B A]]");
  assert_eq!(wm.rect("A"), (840, 500, 840, 500));
  assert!(wm.window("A").has_focus(None));

  wm.swap("A", &Direction::Up);
  assert_eq!(wm.layout(), "H[C V[A B]]");
  assert!(wm.window("A").has_focus(None));

  wm.swap("A", &Direction::Left);
  assert_eq!(wm.layout(), "H[A V[C B]]");
  assert!(wm.window("A").has_focus(None));

  // There's nothing further to the left.
  wm.swap("A", &Direction::Left);
  assert_eq!(wm.layout(), "H[A V[C B]]");
}

#[test]
fn swapped_windows_take_over_sizes() {
  let mut wm = TestWm::new(&["A", "B"]);

  resize_window(
    &wm.window("A"),
    Some(LengthValue::from_px(200)),
    None,
    &mut wm.state,
  )
  .unwrap();
  assert_eq!(wm.rect("A"), (0, 0, 1040, 1000));

  wm.swap("A", &Direction::Right);
  assert_eq!(wm.layout(), "H[B A]");
  assert_eq!(wm.rect("B"), (0, 0, 1040, 1000));
  assert_eq!(wm.rect("A"), (1040, 0, 640, 1000));
}

#[test]
fn resizes_nearest_split_in_resize_direction() {
  let mut wm = TestWm::new(&["A", "B", "C"]);

  // B and C are stacked, so their width is shared with A.
  resize_window(
    &wm.window("C"),
    Some(LengthValue::from_px(-100)),
    Some(LengthValue::from_px(100)),
    &mut wm.state,
  )
  .unwrap();
  assert_eq!(wm.rect("A"), (0, 0, 940, 1000));
  assert_eq!(wm.rect("C"), (940, 399, 740, 600));

  // Height isn't shared with any window if all are side by side.
  wm.toggle_split("C");
  let rect = wm.rect("C");
  resize_window(
    &wm.window("C"),
    None,
    Some(LengthValue::from_px(-100)),
    &mut wm.state,
  )
  .unwrap();
  assert_eq!(wm.rect("C"), rect);
}

#[test]
fn floating_window_returns_to_its_position() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  let floating = WindowState::Floating(FloatingStateConfig::default());

  for title in ["A", "B", "C"] {
    wm.set_state(title, floating.clone());
    wm.set_state(title, WindowState::Tiling);
    assert_eq!(wm.layout(), "H[A V[B C]]", "{title}");
    assert_eq!(wm.rect("A"), (0, 0, 840, 1000), "{title}");
    assert_eq!(wm.rect("C"), (840, 500, 840, 500), "{title}");
  }
}

#[test]
fn floating_window_splits_focused_window_if_position_is_taken() {
  let mut wm = TestWm::new(&["A", "B"]);
  let floating = WindowState::Floating(FloatingStateConfig::default());

  wm.set_state("B", floating);
  wm.focus("A");
  wm.open("C");
  assert_eq!(wm.layout(), "H[A C]");

  wm.focus("A");
  wm.set_state("B", WindowState::Tiling);
  assert_eq!(wm.layout(), "H[V[A B] C]");
  assert_eq!(wm.rect("B"), (0, 500, 840, 500));
}

#[test]
fn all_windows_can_become_tiling_one_by_one() {
  let mut wm = TestWm::new(&["A", "B", "C", "D"]);
  let floating = WindowState::Floating(FloatingStateConfig::default());

  for title in ["A", "B", "C", "D"] {
    wm.set_state(title, floating.clone());
  }
  assert_eq!(wm.workspace.tiling_children().count(), 0);

  for title in ["D", "A", "C", "B"] {
    wm.focus(title);
    wm.set_state(title, WindowState::Tiling);
  }

  let mut area = 0;
  for title in ["A", "B", "C", "D"] {
    let (_, _, width, height) = wm.rect(title);
    area += width * height;
  }
  assert_eq!(area, 1680 * 1000, "{}", wm.layout());
}

#[test]
fn moving_to_workspace_splits_last_focused_window() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  let target = wm.state.workspace_by_name("2").unwrap();

  for title in ["C", "B", "A"] {
    let window = wm.window(title);
    move_window_to_workspace(
      window,
      WorkspaceTarget::Name("2".to_string()),
      &mut wm.state,
      &wm.config,
    )
    .unwrap();
  }

  assert_eq!(wm.workspace.tiling_children().count(), 0);
  let total = target
    .descendants()
    .filter(Container::is_tiling_window)
    .count();
  assert_eq!(total, 3);
  assert_eq!(wm.rect("C"), (0, 0, 840, 1000));
}

/// Checks that there are no empty split containers, that the sizes within
/// every container add up, and that focus orders match the children.
fn assert_valid(container: &Container, history: &[String]) {
  let children = container.children();
  let tiling_children = container.tiling_children().collect::<Vec<_>>();

  let focus_order = container.borrow_child_focus_order().clone();
  assert_eq!(focus_order.len(), children.len(), "{history:?}");

  if container.is_split() {
    assert!(!children.is_empty(), "Empty split: {history:?}");
  }

  if !tiling_children.is_empty() {
    let total_size = tiling_children
      .iter()
      .map(TilingSizeGetters::tiling_size)
      .sum::<f32>();

    assert!((total_size - 1.).abs() < 0.01, "{total_size} {history:?}");
  }

  for child in children {
    assert!(focus_order.contains(&child.id()), "{history:?}");
    assert_eq!(child.parent().as_ref(), Some(container), "{history:?}");

    if child.is_split() {
      assert_valid(&child, history);
    }
  }
}

#[test]
fn random_operations_keep_tree_valid() {
  for seed in 1..=60_u32 {
    let mut wm = TestWm::new(&[]);
    wm.state.tiling_layout = if seed % 2 == 0 {
      TilingLayout::Manual
    } else {
      TilingLayout::Dwindle
    };

    let mut history = Vec::new();
    let mut open = Vec::new();
    let mut random = seed;

    // Xorshift, so that failures are reproducible.
    let mut next = |max: usize| {
      random ^= random << 13;
      random ^= random >> 17;
      random ^= random << 5;
      random as usize % max
    };

    for step in 0..60 {
      if open.len() < 2 || (open.len() < 8 && next(4) == 0) {
        let title = format!("W{step}");
        history.push(format!("open {title}"));
        wm.open(&title);
        open.push(title);
      } else {
        let index = next(open.len());
        let title = open[index].clone();
        let direction = [
          Direction::Left,
          Direction::Right,
          Direction::Up,
          Direction::Down,
        ][next(4)]
        .clone();

        let operation = next(8);
        history.push(format!("{operation} {title} {direction:?}"));

        match operation {
          0 => {
            wm.close(&title);
            open.remove(index);
          }
          1 => wm.set_state(
            &title,
            WindowState::Floating(FloatingStateConfig::default()),
          ),
          2 | 3 => wm.set_state(&title, WindowState::Tiling),
          4 => wm.toggle_split(&title),
          5 if wm.window(&title).is_tiling_window() => {
            wm.swap(&title, &direction);
          }
          6 => resize_window(
            &wm.window(&title),
            Some(LengthValue::from_px(80)),
            Some(LengthValue::from_px(-80)),
            &mut wm.state,
          )
          .unwrap(),
          7 if wm.window(&title).is_tiling_window() => {
            move_window_in_direction(
              wm.window(&title),
              &direction,
              &mut wm.state,
              &wm.config,
            )
            .unwrap_or_else(|err| panic!("{err} {history:?}"));
          }
          _ => wm.focus(&title),
        }
      }

      assert_valid(&wm.workspace.clone().into(), &history);
    }
  }
}

#[test]
fn mouse_resize_moves_divider_next_to_grabbed_corner() {
  let mut wm = TestWm::new(&["A", "B", "C", "D"]);
  assert_eq!(wm.layout(), "H[A V[B H[C D]]]");
  assert_eq!(wm.rect("C"), (840, 500, 420, 500));

  // Grabbed at the bottom left, so the divider between A and B is moved.
  // There's nothing below, so the divider above is moved vertically.
  wm.mouse_resize("C", (850, 990), (750, 890));
  assert_eq!(wm.rect("A"), (0, 0, 740, 1000));
  assert_eq!(wm.rect("B"), (740, 0, 940, 400));
  assert_eq!(wm.rect("C"), (740, 400, 470, 600));

  // Grabbed on the right, so the divider between C and D is moved.
  wm.mouse_resize("C", (1200, 410), (1250, 410));
  assert_eq!(wm.rect("A"), (0, 0, 740, 1000));
  assert_eq!(wm.rect("C"), (740, 400, 520, 600));
  assert_eq!(wm.rect("D"), (1260, 400, 420, 600));
}

#[test]
fn mouse_resize_only_affects_windows_beside_divider() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.toggle_split("C");
  assert_eq!(wm.layout(), "H[A H[B C]]");

  wm.mouse_resize("B", (1250, 10), (1150, 10));
  assert_eq!(wm.rect("A"), (0, 0, 840, 1000));
  assert_eq!(wm.rect("B"), (840, 0, 320, 1000));
  assert_eq!(wm.rect("C"), (1160, 0, 520, 1000));
}

#[test]
fn mouse_resize_keeps_minimum_size() {
  let mut wm = TestWm::new(&["A", "B"]);

  wm.mouse_resize("B", (850, 10), (5000, 10));
  assert_eq!(wm.rect("B"), (1580, 0, 100, 1000));

  wm.mouse_resize("B", (1600, 10), (-5000, 10));
  assert_eq!(wm.rect("A"), (0, 0, 100, 1000));
}

#[test]
fn mouse_resize_stops_when_layout_changes() {
  let mut wm = TestWm::new(&["A", "B", "C"]);
  wm.start_mouse_resize("B", (850, 10));
  wm.drag_mouse((750, 10));
  assert_eq!(wm.rect("A"), (0, 0, 740, 1000));

  wm.close("A");
  wm.drag_mouse((650, 10));
  wm.end_mouse_drag((650, 10));
  assert_eq!(wm.layout(), "V[B C]");
  assert_eq!(wm.rect("B"), (0, 0, 1680, 500));
}
