// Only the Windows hook drives the tracker so far. On macOS it is unused.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use std::{
  collections::HashSet,
  sync::{Arc, Mutex, PoisonError},
  time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::{platform_impl, Key, MouseButton, Point, WindowId};

/// Minimum time between [`MouseDragEvent::Move`] events when moving a
/// window.
const MOVE_INTERVAL: Duration = Duration::from_millis(7);

/// Minimum time between [`MouseDragEvent::Move`] events when resizing a
/// window. Apps have to redraw on every resize, so this is limited to
/// ~60Hz.
const RESIZE_INTERVAL: Duration = Duration::from_millis(16);

/// Key that has to be held to drag windows with the mouse.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DragModifier {
  Alt,
  Ctrl,
  Shift,
  Win,
}

impl DragModifier {
  /// All available modifiers.
  pub(crate) const ALL: [Self; 4] =
    [Self::Alt, Self::Ctrl, Self::Shift, Self::Win];

  /// Gets whether the modifier is the given key, or its generic variant.
  #[must_use]
  pub(crate) fn matches_key(self, key: Key) -> bool {
    match self {
      Self::Alt => matches!(key, Key::Alt | Key::LAlt | Key::RAlt),
      Self::Ctrl => matches!(key, Key::Ctrl | Key::LCtrl | Key::RCtrl),
      Self::Shift => {
        matches!(key, Key::Shift | Key::LShift | Key::RShift)
      }
      Self::Win => matches!(key, Key::Win | Key::LWin | Key::RWin),
    }
  }
}

/// Events for dragging a window while holding the [`DragModifier`].
#[derive(Clone, Debug)]
pub enum MouseDragEvent {
  /// A mouse button was pressed over a window.
  Start {
    window_id: WindowId,
    button: MouseButton,
    position: Point,
  },

  /// The mouse was moved during the drag.
  Move { position: Point },

  /// The mouse button was released.
  End { position: Point },
}

/// A mouse event received from the platform-specific hook.
#[derive(Clone, Debug)]
pub(crate) enum MouseDragInput {
  ButtonDown(MouseButton),
  ButtonUp(MouseButton),
  Move,
}

/// A listener for dragging windows with the mouse from anywhere inside the
/// window, while a modifier key is held.
///
/// The clicks that start and end a drag aren't received by apps.
///
/// # Platform-specific
///
/// - **macOS**: Not implemented. No events are emitted.
#[derive(Debug)]
pub struct MouseDragListener {
  /// Receiver for outgoing drag events.
  event_rx: mpsc::UnboundedReceiver<MouseDragEvent>,

  /// Sender for drag events. Passed to the hook when it's created.
  event_tx: mpsc::UnboundedSender<MouseDragEvent>,

  /// Event that was received while looking for newer move events.
  next_event: Option<MouseDragEvent>,

  /// Windows that can be dragged.
  draggable_windows: Arc<Mutex<HashSet<WindowId>>>,

  /// Modifier that the hook was created with.
  modifier: Option<DragModifier>,

  /// Platform-specific hook. `None` if there's no modifier.
  hook: Option<platform_impl::MouseDragHook>,
}

impl MouseDragListener {
  /// Creates a listener for the given modifier.
  ///
  /// Nothing is listened for if the modifier is `None`.
  pub fn new(modifier: Option<DragModifier>) -> crate::Result<Self> {
    let (event_tx, event_rx) = mpsc::unbounded_channel();

    let mut listener = Self {
      event_rx,
      event_tx,
      next_event: None,
      draggable_windows: Arc::default(),
      modifier: None,
      hook: None,
    };

    listener.set_modifier(modifier)?;
    Ok(listener)
  }

  /// Returns the next drag event.
  ///
  /// This will block until an event is available. Move events that are
  /// already outdated get skipped.
  pub async fn next_event(&mut self) -> Option<MouseDragEvent> {
    let mut event = match self.next_event.take() {
      Some(event) => event,
      None => self.event_rx.recv().await?,
    };

    while matches!(event, MouseDragEvent::Move { .. }) {
      match self.event_rx.try_recv() {
        Ok(newer @ MouseDragEvent::Move { .. }) => event = newer,
        Ok(other) => {
          self.next_event = Some(other);
          break;
        }
        Err(_) => break,
      }
    }

    Some(event)
  }

  /// Changes the modifier that has to be held.
  pub fn set_modifier(
    &mut self,
    modifier: Option<DragModifier>,
  ) -> crate::Result<()> {
    if self.modifier == modifier {
      return Ok(());
    }

    // Drop the previous hook before creating a new one.
    self.hook = None;
    self.modifier = None;

    if let Some(modifier) = modifier {
      self.hook = Some(platform_impl::MouseDragHook::new(
        modifier,
        MouseDragTracker::new(
          self.draggable_windows.clone(),
          self.event_tx.clone(),
        ),
      )?);
    }

    self.modifier = modifier;
    Ok(())
  }

  /// Gets whether a modifier is set.
  #[must_use]
  pub fn is_enabled(&self) -> bool {
    self.modifier.is_some()
  }

  /// Updates which windows can be dragged.
  ///
  /// Clicks on all other windows are left untouched.
  pub fn set_draggable_windows(&self, window_ids: HashSet<WindowId>) {
    *self
      .draggable_windows
      .lock()
      .unwrap_or_else(PoisonError::into_inner) = window_ids;
  }
}

/// A drag that's in progress.
#[derive(Debug)]
struct TrackedDrag {
  button: MouseButton,
  last_move: Option<Instant>,
}

/// Decides which mouse events are part of a drag and emits the
/// corresponding [`MouseDragEvent`]s.
#[derive(Debug)]
pub(crate) struct MouseDragTracker {
  draggable_windows: Arc<Mutex<HashSet<WindowId>>>,
  event_tx: mpsc::UnboundedSender<MouseDragEvent>,
  drag: Option<TrackedDrag>,

  /// Buttons whose press was intercepted. Their release has to be
  /// intercepted as well, since apps would otherwise react to it (e.g. by
  /// opening a context menu).
  intercepted_buttons: Vec<MouseButton>,
}

impl MouseDragTracker {
  pub(crate) fn new(
    draggable_windows: Arc<Mutex<HashSet<WindowId>>>,
    event_tx: mpsc::UnboundedSender<MouseDragEvent>,
  ) -> Self {
    Self {
      draggable_windows,
      event_tx,
      drag: None,
      intercepted_buttons: Vec::new(),
    }
  }

  /// Gets whether there are still mouse events to wait for, even if the
  /// modifier is no longer held.
  pub(crate) fn is_active(&self) -> bool {
    self.drag.is_some() || !self.intercepted_buttons.is_empty()
  }

  /// Gets whether a drag is in progress.
  pub(crate) fn is_dragging(&self) -> bool {
    self.drag.is_some()
  }

  /// Handles a mouse event.
  ///
  /// `window_to_drag` is called to get the window under the cursor. It
  /// should return `None` if the modifier isn't held.
  ///
  /// Returns `true` if the event should be intercepted.
  pub(crate) fn handle_input(
    &mut self,
    input: MouseDragInput,
    position: Point,
    window_to_drag: impl FnOnce() -> Option<WindowId>,
  ) -> bool {
    match input {
      MouseDragInput::ButtonDown(button) => {
        // The button can't be pressed twice in a row, so its release was
        // missed (e.g. because of a UAC prompt).
        self.intercepted_buttons.retain(|other| *other != button);
        if self.drag.as_ref().is_some_and(|drag| drag.button == button) {
          self.end_drag(position.clone());
        }

        // Ignore other buttons until the drag has ended.
        if self.drag.is_some() {
          self.intercepted_buttons.push(button);
          return true;
        }

        let Some(window_id) = window_to_drag().filter(|window_id| {
          self
            .draggable_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(window_id)
        }) else {
          return false;
        };

        self.intercepted_buttons.push(button.clone());
        self.drag = Some(TrackedDrag {
          button: button.clone(),
          last_move: None,
        });

        let _ = self.event_tx.send(MouseDragEvent::Start {
          window_id,
          button,
          position,
        });

        true
      }
      MouseDragInput::ButtonUp(button) => {
        if self.drag.as_ref().is_some_and(|drag| drag.button == button) {
          self.end_drag(position);
        }

        let was_intercepted = self.intercepted_buttons.contains(&button);
        self.intercepted_buttons.retain(|other| *other != button);
        was_intercepted
      }
      MouseDragInput::Move => {
        if let Some(drag) = &mut self.drag {
          let interval = match drag.button {
            MouseButton::Left => MOVE_INTERVAL,
            MouseButton::Right => RESIZE_INTERVAL,
          };

          if drag
            .last_move
            .is_none_or(|last_move| last_move.elapsed() >= interval)
          {
            drag.last_move = Some(Instant::now());
            let _ = self.event_tx.send(MouseDragEvent::Move { position });
          }
        }

        // Intercepting the event would prevent the cursor from moving.
        false
      }
    }
  }

  fn end_drag(&mut self, position: Point) {
    self.drag = None;
    let _ = self.event_tx.send(MouseDragEvent::End { position });
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const WINDOW: WindowId = WindowId(1);
  const OTHER_WINDOW: WindowId = WindowId(2);

  fn tracker(
  ) -> (MouseDragTracker, mpsc::UnboundedReceiver<MouseDragEvent>) {
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let windows = Arc::new(Mutex::new(HashSet::from([WINDOW])));
    (MouseDragTracker::new(windows, event_tx), event_rx)
  }

  fn point(x: i32) -> Point {
    Point { x, y: 0 }
  }

  #[test]
  fn intercepts_clicks_that_start_and_end_a_drag() {
    let (mut tracker, mut event_rx) = tracker();
    let left = MouseButton::Left;

    assert!(tracker.handle_input(
      MouseDragInput::ButtonDown(left.clone()),
      point(1),
      || Some(WINDOW),
    ));
    assert!(tracker.is_dragging());
    assert!(!tracker.handle_input(MouseDragInput::Move, point(2), || None));
    assert!(tracker.handle_input(
      MouseDragInput::ButtonUp(left),
      point(3),
      || None
    ));
    assert!(!tracker.is_active());

    assert!(matches!(
      event_rx.try_recv(),
      Ok(MouseDragEvent::Start {
        window_id: WINDOW,
        button: MouseButton::Left,
        position: Point { x: 1, .. },
      })
    ));
    assert!(matches!(
      event_rx.try_recv(),
      Ok(MouseDragEvent::Move {
        position: Point { x: 2, .. }
      })
    ));
    assert!(matches!(
      event_rx.try_recv(),
      Ok(MouseDragEvent::End {
        position: Point { x: 3, .. }
      })
    ));
  }

  #[test]
  fn leaves_other_clicks_untouched() {
    let (mut tracker, mut event_rx) = tracker();

    // Modifier isn't held or there's no draggable window.
    for window in [None, Some(OTHER_WINDOW)] {
      for button in [MouseButton::Left, MouseButton::Right] {
        assert!(!tracker.handle_input(
          MouseDragInput::ButtonDown(button.clone()),
          point(1),
          || window,
        ));
        assert!(!tracker.handle_input(
          MouseDragInput::Move,
          point(1),
          || window
        ));
        assert!(!tracker.handle_input(
          MouseDragInput::ButtonUp(button),
          point(1),
          || window
        ));
      }
    }

    assert!(event_rx.try_recv().is_err());
  }

  #[test]
  fn intercepts_other_button_during_drag() {
    let (mut tracker, _event_rx) = tracker();
    let (left, right) = (MouseButton::Left, MouseButton::Right);
    let window = || Some(WINDOW);

    tracker.handle_input(
      MouseDragInput::ButtonDown(left.clone()),
      point(1),
      window,
    );
    assert!(tracker.handle_input(
      MouseDragInput::ButtonDown(right.clone()),
      point(1),
      window,
    ));
    tracker.handle_input(MouseDragInput::ButtonUp(left), point(1), window);

    // The drag is over, but the release of the other button would open a
    // context menu.
    assert!(!tracker.is_dragging());
    assert!(tracker.is_active());
    assert!(tracker.handle_input(
      MouseDragInput::ButtonUp(right),
      point(1),
      window
    ));
    assert!(!tracker.is_active());
  }

  #[test]
  fn recovers_from_missed_button_release() {
    let (mut tracker, mut event_rx) = tracker();
    let left = MouseButton::Left;

    tracker.handle_input(
      MouseDragInput::ButtonDown(left.clone()),
      point(1),
      || Some(WINDOW),
    );

    // Next click is without the modifier.
    assert!(!tracker.handle_input(
      MouseDragInput::ButtonDown(left.clone()),
      point(2),
      || None,
    ));
    assert!(!tracker.handle_input(
      MouseDragInput::ButtonUp(left),
      point(2),
      || None,
    ));
    assert!(!tracker.is_active());

    assert!(event_rx.try_recv().is_ok());
    assert!(matches!(
      event_rx.try_recv(),
      Ok(MouseDragEvent::End { .. })
    ));
    assert!(event_rx.try_recv().is_err());
  }

  #[tokio::test]
  async fn skips_outdated_move_events() {
    let mut listener = MouseDragListener::new(None).unwrap();

    for event in [
      MouseDragEvent::Move { position: point(1) },
      MouseDragEvent::Move { position: point(2) },
      MouseDragEvent::End { position: point(3) },
    ] {
      listener.event_tx.send(event).unwrap();
    }

    assert!(matches!(
      listener.next_event().await,
      Some(MouseDragEvent::Move {
        position: Point { x: 2, .. }
      })
    ));
    assert!(matches!(
      listener.next_event().await,
      Some(MouseDragEvent::End { .. })
    ));
  }
}
