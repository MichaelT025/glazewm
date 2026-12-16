use std::{cell::RefCell, sync::mpsc, thread::JoinHandle};

use windows::Win32::{
  Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
  System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority,
    THREAD_PRIORITY_HIGHEST,
  },
  UI::{
    Input::KeyboardAndMouse::{
      GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    },
    WindowsAndMessaging::{
      CallNextHookEx, GetAncestor, GetMessageW, PostThreadMessageW,
      SetWindowsHookExW, UnhookWindowsHookEx, WindowFromPoint, GA_ROOT,
      HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL,
      WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
      WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    },
  },
};

use super::KeyboardHook;
use crate::{
  DragModifier, Key, KeyCode, MouseButton, MouseDragInput,
  MouseDragTracker, Point, WindowId,
};

/// Message for adding or removing the mouse hook, depending on whether
/// it's currently needed.
const UPDATE_MOUSE_HOOK: u32 = WM_APP;

thread_local! {
  /// State for the hook procedures on the hook thread.
  static HOOK_STATE: RefCell<Option<HookState>> =
    const { RefCell::new(None) };
}

struct HookState {
  modifier: DragModifier,
  tracker: MouseDragTracker,

  /// Whether the modifier is held, according to the keyboard hook.
  is_modifier_held: bool,

  /// Handle to the mouse hook, which only exists while the modifier is
  /// held or a window is being dragged.
  mouse_hook: Option<HHOOK>,
}

/// Platform-specific hook for [`MouseDragListener`].
///
/// All mouse events on the system are delayed until a low-level mouse hook
/// has handled them. The hooks therefore run on their own thread, and the
/// mouse hook is only added while the modifier is held.
#[derive(Debug)]
pub(crate) struct MouseDragHook {
  thread_id: u32,
  thread: Option<JoinHandle<()>>,
}

impl MouseDragHook {
  /// Starts a thread that forwards mouse events to the given tracker while
  /// the modifier is held.
  pub(crate) fn new(
    modifier: DragModifier,
    tracker: MouseDragTracker,
  ) -> crate::Result<Self> {
    let (result_tx, result_rx) = mpsc::channel();

    let thread = std::thread::Builder::new()
      .name("mouse-drag".to_string())
      .spawn(move || Self::run(modifier, tracker, &result_tx))?;

    let thread_id = result_rx.recv().map_err(|_| {
      crate::Error::Platform("Mouse drag thread has exited.".to_string())
    })??;

    Ok(Self {
      thread_id,
      thread: Some(thread),
    })
  }

  /// Entry point of the hook thread. Blocks until `WM_QUIT` is received.
  fn run(
    modifier: DragModifier,
    tracker: MouseDragTracker,
    result_tx: &mpsc::Sender<crate::Result<u32>>,
  ) {
    HOOK_STATE.with_borrow_mut(|state| {
      *state = Some(HookState {
        modifier,
        tracker,
        is_modifier_held: false,
        mouse_hook: None,
      });
    });

    // Input is delayed by however long it takes to schedule this thread.
    // SAFETY: The pseudo handle to the current thread is always valid.
    let _ = unsafe {
      SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST)
    };

    // SAFETY: `keyboard_proc` has the signature of a hook procedure, and
    // this thread runs a message loop until the hook is removed. Creating
    // the hook also creates the thread's message queue, which is needed
    // for `PostThreadMessageW`.
    let keyboard_hook = match unsafe {
      SetWindowsHookExW(
        WH_KEYBOARD_LL,
        Some(Self::keyboard_proc),
        HINSTANCE::default(),
        0,
      )
    } {
      Ok(keyboard_hook) => keyboard_hook,
      Err(err) => {
        let _ = result_tx.send(Err(err.into()));
        return;
      }
    };

    let _ = result_tx.send(Ok(unsafe { GetCurrentThreadId() }));

    let mut msg = MSG::default();

    // `GetMessageW` returns 0 on `WM_QUIT` and -1 on errors.
    // SAFETY: `msg` is valid for writes.
    while unsafe { GetMessageW(&raw mut msg, HWND::default(), 0, 0) }.0 > 0
    {
      if msg.message == UPDATE_MOUSE_HOOK {
        Self::update_mouse_hook();
      }
    }

    // SAFETY: The handle is from a successful `SetWindowsHookExW` call.
    let _ = unsafe { UnhookWindowsHookEx(keyboard_hook) };

    if let Some(state) = HOOK_STATE.take() {
      if let Some(mouse_hook) = state.mouse_hook {
        // SAFETY: Same as for the keyboard hook.
        let _ = unsafe { UnhookWindowsHookEx(mouse_hook) };
      }
    }
  }

  /// Adds or removes the mouse hook, depending on whether it's needed.
  fn update_mouse_hook() {
    HOOK_STATE.with_borrow_mut(|state| {
      let Some(state) = state else {
        return;
      };

      let is_needed = state.is_modifier_held || state.tracker.is_active();

      if is_needed && state.mouse_hook.is_none() {
        // SAFETY: `mouse_proc` has the signature of a hook procedure, and
        // this thread runs a message loop until the hook is removed.
        match unsafe {
          SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(Self::mouse_proc),
            HINSTANCE::default(),
            0,
          )
        } {
          Ok(mouse_hook) => state.mouse_hook = Some(mouse_hook),
          Err(err) => tracing::warn!("Failed to add mouse hook: {}", err),
        }
      } else if !is_needed {
        if let Some(mouse_hook) = state.mouse_hook.take() {
          // SAFETY: The handle is from a successful `SetWindowsHookExW`
          // call and is only used once.
          let _ = unsafe { UnhookWindowsHookEx(mouse_hook) };
        }
      }
    });
  }

  /// Requests the mouse hook to be updated once the current hook procedure
  /// has returned.
  fn queue_mouse_hook_update() {
    // SAFETY: Only called on the hook thread, which has a message queue.
    let _ = unsafe {
      PostThreadMessageW(
        GetCurrentThreadId(),
        UPDATE_MOUSE_HOOK,
        WPARAM(0),
        LPARAM(0),
      )
    };
  }

  /// Hook procedure for keyboard events. Tracks whether the modifier is
  /// held and never intercepts any events.
  extern "system" fn keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    if code == 0 {
      // SAFETY: `lparam` points to a `KBDLLHOOKSTRUCT` if the code is 0.
      let input = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };

      #[allow(clippy::cast_possible_truncation)]
      let key = Key::try_from(KeyCode(input.vkCode as u16));
      #[allow(clippy::cast_possible_truncation)]
      let is_keypress =
        matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);

      if let Ok(key) = key {
        HOOK_STATE.with(|state| {
          // The state is only borrowed already if the hook is called while
          // adding or removing the mouse hook.
          let Ok(mut state) = state.try_borrow_mut() else {
            return;
          };

          if let Some(state) = state.as_mut() {
            if state.modifier.matches_key(key)
              && state.is_modifier_held != is_keypress
            {
              state.is_modifier_held = is_keypress;
              Self::queue_mouse_hook_update();
            }
          }
        });
      }
    }

    // SAFETY: The arguments are passed on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
  }

  /// Hook procedure for mouse events.
  extern "system" fn mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    #[allow(clippy::cast_possible_truncation)]
    let input = match wparam.0 as u32 {
      WM_LBUTTONDOWN => {
        Some(MouseDragInput::ButtonDown(MouseButton::Left))
      }
      WM_RBUTTONDOWN => {
        Some(MouseDragInput::ButtonDown(MouseButton::Right))
      }
      WM_LBUTTONUP => Some(MouseDragInput::ButtonUp(MouseButton::Left)),
      WM_RBUTTONUP => Some(MouseDragInput::ButtonUp(MouseButton::Right)),
      WM_MOUSEMOVE => Some(MouseDragInput::Move),
      _ => None,
    };

    let should_intercept = match input {
      Some(input) if code == 0 => {
        // SAFETY: `lparam` points to a `MSLLHOOKSTRUCT` if the code is 0.
        let point = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
        Self::handle_mouse_input(input, point)
      }
      _ => false,
    };

    if should_intercept {
      return LRESULT(1);
    }

    // SAFETY: The arguments are passed on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
  }

  /// Forwards a mouse event to the tracker.
  ///
  /// Returns whether the event should be intercepted.
  fn handle_mouse_input(input: MouseDragInput, point: POINT) -> bool {
    HOOK_STATE.with(|state| {
      let Ok(mut state) = state.try_borrow_mut() else {
        return false;
      };

      let Some(state) = state.as_mut() else {
        return false;
      };

      // The release of the modifier is missed if it happens on the lock
      // screen or a UAC prompt.
      if state.is_modifier_held && !Self::is_held(state.modifier) {
        state.is_modifier_held = false;
        Self::queue_mouse_hook_update();
      }

      let modifier = state.modifier;
      let was_dragging = state.tracker.is_dragging();

      let should_intercept = state.tracker.handle_input(
        input,
        Point {
          x: point.x,
          y: point.y,
        },
        || {
          let is_only_modifier = DragModifier::ALL
            .into_iter()
            .all(|other| Self::is_held(other) == (other == modifier));

          is_only_modifier.then(|| Self::window_at(point)).flatten()
        },
      );

      if !was_dragging && state.tracker.is_dragging() {
        // Apps don't know about the intercepted click, so they'd open
        // their menu bar (or the start menu) on release of the modifier.
        KeyboardHook::press_unassigned_key();
      }

      if !state.is_modifier_held && !state.tracker.is_active() {
        Self::queue_mouse_hook_update();
      }

      should_intercept
    })
  }

  /// Gets whether a modifier is currently held.
  fn is_held(modifier: DragModifier) -> bool {
    let keys: &[_] = match modifier {
      DragModifier::Alt => &[VK_MENU],
      DragModifier::Ctrl => &[VK_CONTROL],
      DragModifier::Shift => &[VK_SHIFT],
      DragModifier::Win => &[VK_LWIN, VK_RWIN],
    };

    // High-order bit set indicates the key is currently down.
    keys
      .iter()
      .any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
  }

  /// Gets the top-level window at the given point.
  fn window_at(point: POINT) -> Option<WindowId> {
    // SAFETY: Both functions accept any point/handle and return a null
    // handle on failure.
    let root = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
    (root.0 != 0).then_some(WindowId(root.0))
  }
}

impl Drop for MouseDragHook {
  fn drop(&mut self) {
    // SAFETY: The thread had a message queue before its ID was sent.
    let result = unsafe {
      PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0))
    };

    // Only wait for the thread if it'll exit.
    if let (Ok(()), Some(thread)) = (result, self.thread.take()) {
      let _ = thread.join();
    }
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use super::*;

  #[test]
  fn hook_thread_exits_on_drop() {
    let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
    let tracker = MouseDragTracker::new(Arc::default(), event_tx);

    // Dropping the hook waits for the thread to exit.
    drop(MouseDragHook::new(DragModifier::Alt, tracker).unwrap());
  }
}
