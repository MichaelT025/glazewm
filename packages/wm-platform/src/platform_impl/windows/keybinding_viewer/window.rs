use std::{
  cell::RefCell,
  sync::{
    atomic::{AtomicIsize, Ordering},
    Arc,
  },
  thread::JoinHandle,
};

use windows::{
  core::{w, ComInterface, PCWSTR},
  Win32::{
    Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, WPARAM},
    Graphics::{
      Direct2D::{
        Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT, D2D_SIZE_U},
        D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget,
        ID2D1RenderTarget, D2D1_FACTORY_TYPE_SINGLE_THREADED,
        D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
      },
      Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
      Gdi::{InvalidateRect, ValidateRect},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
      Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
        KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LWIN, VK_NEXT,
        VK_PRIOR, VK_RWIN, VK_UP,
      },
      WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetForegroundWindow, GetMessageW, LoadCursorW, PostMessageW,
        PostQuitMessage, RegisterClassW, ShowWindow, TranslateMessage,
        IDC_ARROW, MSG, SW_SHOW, WA_INACTIVE, WHEEL_DELTA, WM_ACTIVATE,
        WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
        WM_MOUSEWHEEL, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
      },
    },
  },
};

use super::renderer::{Frame, Renderer, VIEWER_WIDTH};
use crate::{
  platform_impl::NativeWindow, CornerStyle, KeybindingViewerContent,
  KeybindingViewerSection, Rect,
};

const CLASS_NAME: PCWSTR = w!("GlazeWMKeybindingViewer");

/// Custom message for closing the window without moving focus.
const WM_DESTROY_REQUEST: u32 = WM_APP + 1;

/// Distance in DIPs to scroll per arrow key press or mouse wheel notch.
const SCROLL_STEP: f32 = 72.0;

/// Margin in DIPs between the viewer and the edges of the monitor.
const MONITOR_MARGIN: f32 = 48.0;

/// Unassigned key code. Pressing it has no effect in any app.
const UNASSIGNED_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);

thread_local! {
  /// State of the viewer's window. Only set on the window's own thread.
  static STATE: RefCell<Option<WindowState>> = const { RefCell::new(None) };
}

/// Platform-specific implementation of [`crate::KeybindingViewer`].
///
/// The window has its own thread, so that drawing can't delay the event
/// loop that handles keyboard and window events.
#[derive(Debug, Default)]
pub(crate) struct KeybindingViewer {
  open_window: Option<OpenWindow>,
}

/// Window that's been opened by a [`KeybindingViewer`].
#[derive(Debug)]
struct OpenWindow {
  /// Handle of the window, or 0 if it hasn't been created yet.
  handle: Arc<AtomicIsize>,
  thread: JoinHandle<()>,
}

impl KeybindingViewer {
  /// Implements [`crate::KeybindingViewer::toggle`].
  pub(crate) fn toggle(
    &mut self,
    content: KeybindingViewerContent,
    monitor_rect: &Rect,
    scale_factor: f32,
  ) -> crate::Result<()> {
    if let Some(open_window) = &self.open_window {
      if !open_window.thread.is_finished() {
        let handle = open_window.handle.load(Ordering::Acquire);

        if handle != 0 {
          unsafe {
            PostMessageW(HWND(handle), WM_CLOSE, WPARAM(0), LPARAM(0))
          }?;
        }

        return Ok(());
      }
    }

    let handle = Arc::new(AtomicIsize::new(0));
    let thread = std::thread::Builder::new()
      .name("keybinding-viewer".to_string())
      .spawn({
        let handle = handle.clone();
        let monitor_rect = monitor_rect.clone();

        move || {
          if let Err(err) =
            run_window(content, &monitor_rect, scale_factor, &handle)
          {
            tracing::warn!("Failed to show keybinding viewer: {}", err);
          }
        }
      })?;

    self.open_window = Some(OpenWindow { handle, thread });
    Ok(())
  }
}

/// State that's needed for handling window messages.
struct WindowState {
  content: KeybindingViewerContent,

  /// Sections that match the search query.
  sections: Vec<KeybindingViewerSection>,
  query: String,
  scroll_offset: f32,
  width: f32,
  height: f32,
  scale_factor: f32,
  renderer: Renderer,
  factory: ID2D1Factory,
  target: Option<ID2D1HwndRenderTarget>,

  /// Window that had focus before the viewer was opened.
  prev_foreground: HWND,
}

impl WindowState {
  /// Updates the list after the search query has changed.
  fn update_query(&mut self) {
    self.sections = self.content.filter(&self.query);
    self.scroll_offset = 0.0;
  }

  /// Scrolls the list, without going past either end.
  fn scroll_by(&mut self, delta: f32) {
    let max_offset = (Renderer::list_height(&self.sections)
      - Renderer::viewport_height(self.height))
    .max(0.0);

    self.scroll_offset =
      (self.scroll_offset + delta).clamp(0.0, max_offset);
  }

  /// Handles a key press. Returns whether the key is used by the viewer.
  fn handle_key(&mut self, key: VIRTUAL_KEY) -> bool {
    let page = Renderer::viewport_height(self.height) * 0.9;

    match key {
      VK_UP => self.scroll_by(-SCROLL_STEP),
      VK_DOWN => self.scroll_by(SCROLL_STEP),
      VK_PRIOR => self.scroll_by(-page),
      VK_NEXT => self.scroll_by(page),
      VK_HOME => self.scroll_by(f32::MIN),
      VK_END => self.scroll_by(f32::MAX),
      VK_BACK => {
        self.query.pop();
        self.update_query();
      }
      _ => return false,
    }

    true
  }

  /// Draws the window.
  fn paint(&mut self, hwnd: HWND) -> crate::Result<()> {
    let target = if let Some(target) = &self.target {
      target.clone()
    } else {
      let target = self.create_target(hwnd)?;
      self.target.insert(target).clone()
    };

    unsafe { target.BeginDraw() };

    let draw_result = self.renderer.draw(
      &target.cast::<ID2D1RenderTarget>()?,
      &Frame {
        sections: &self.sections,
        query: &self.query,
        accent_color: &self.content.accent_color,
        scroll_offset: self.scroll_offset,
        width: self.width,
        height: self.height,
      },
    );

    if let Err(err) = unsafe { target.EndDraw(None, None) } {
      // The target is lost when the graphics device changes. A new one is
      // created on the next paint.
      self.target = None;

      if err.code() != D2DERR_RECREATE_TARGET {
        return Err(err.into());
      }
    }

    draw_result
  }

  /// Creates a target for drawing to the window.
  #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
  fn create_target(
    &self,
    hwnd: HWND,
  ) -> crate::Result<ID2D1HwndRenderTarget> {
    let target_properties = D2D1_RENDER_TARGET_PROPERTIES {
      pixelFormat: D2D1_PIXEL_FORMAT {
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        alphaMode: D2D1_ALPHA_MODE_IGNORE,
      },
      dpiX: 96.0 * self.scale_factor,
      dpiY: 96.0 * self.scale_factor,
      ..Default::default()
    };

    let window_properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
      hwnd,
      pixelSize: D2D_SIZE_U {
        width: (self.width * self.scale_factor) as u32,
        height: (self.height * self.scale_factor) as u32,
      },
      ..Default::default()
    };

    Ok(unsafe {
      self.factory.CreateHwndRenderTarget(
        &raw const target_properties,
        &raw const window_properties,
      )
    }?)
  }
}

/// Opens the window and handles its messages until it's closed.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn run_window(
  content: KeybindingViewerContent,
  monitor_rect: &Rect,
  scale_factor: f32,
  handle: &AtomicIsize,
) -> crate::Result<()> {
  let sections = content.filter("");
  let monitor_width = monitor_rect.width() as f32 / scale_factor;
  let monitor_height = monitor_rect.height() as f32 / scale_factor;

  let width = VIEWER_WIDTH.min(monitor_width - MONITOR_MARGIN * 2.0);
  let height = Renderer::preferred_height(
    &sections,
    monitor_height - MONITOR_MARGIN * 2.0,
  );

  let window_rect = Rect::from_xy(
    0,
    0,
    (width * scale_factor) as i32,
    (height * scale_factor) as i32,
  )
  .translate_to_center(monitor_rect);

  let state = WindowState {
    sections,
    content,
    query: String::new(),
    scroll_offset: 0.0,
    width,
    height,
    scale_factor,
    renderer: Renderer::new()?,
    factory: unsafe {
      D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
    }?,
    target: None,
    prev_foreground: unsafe { GetForegroundWindow() },
  };

  STATE.with_borrow_mut(|current| *current = Some(state));

  let hwnd = create_window(&window_rect)?;
  handle.store(hwnd.0, Ordering::Release);

  // Rounded corners are only supported on Windows 11.
  let window = NativeWindow::new(hwnd.0);
  let _ = window.set_corner_style(&CornerStyle::Rounded);

  suppress_start_menu();
  unsafe { ShowWindow(hwnd, SW_SHOW) };

  if let Err(err) = window.focus() {
    tracing::warn!("Failed to focus keybinding viewer: {}", err);
  }

  let mut message = MSG::default();
  while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
    unsafe {
      TranslateMessage(&raw const message);
      DispatchMessageW(&raw const message);
    }
  }

  Ok(())
}

/// Creates the window without showing it.
fn create_window(rect: &Rect) -> crate::Result<HWND> {
  let instance = unsafe { GetModuleHandleW(None) }?;

  let class = WNDCLASSW {
    lpszClassName: CLASS_NAME,
    hInstance: instance.into(),
    hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }?,
    lpfnWndProc: Some(window_proc),
    ..Default::default()
  };

  // Registering fails if the class still exists from the last time that
  // the viewer was opened. This can be ignored, since creating the window
  // fails if there's an actual issue.
  unsafe { RegisterClassW(&raw const class) };

  let hwnd = unsafe {
    CreateWindowExW(
      WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
      CLASS_NAME,
      w!("GlazeWM keybindings"),
      WS_POPUP,
      rect.x(),
      rect.y(),
      rect.width(),
      rect.height(),
      None,
      None,
      instance,
      None,
    )
  };

  if hwnd.0 == 0 {
    return Err(windows::core::Error::from_win32().into());
  }

  Ok(hwnd)
}

/// Prevents the start menu from opening if the viewer was opened with a
/// keybinding that includes the Windows key.
///
/// Windows opens the start menu when the Windows key is released without
/// another key being pressed. It doesn't know about the other key in the
/// keybinding, since that gets intercepted.
fn suppress_start_menu() {
  let is_win_down = [VK_LWIN, VK_RWIN]
    .iter()
    .any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0);

  if !is_win_down {
    return;
  }

  let key_input = |flags| INPUT {
    r#type: INPUT_KEYBOARD,
    Anonymous: INPUT_0 {
      ki: KEYBDINPUT {
        wVk: UNASSIGNED_KEY,
        dwFlags: flags,
        ..Default::default()
      },
    },
  };

  let input = [
    key_input(KEYBD_EVENT_FLAGS::default()),
    key_input(KEYEVENTF_KEYUP),
  ];

  #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
  unsafe {
    SendInput(&input, std::mem::size_of::<INPUT>() as i32)
  };
}

/// Closes the window and returns focus to the previously focused window.
fn close_window(hwnd: HWND) {
  let prev_foreground = STATE.with_borrow(|state| {
    state.as_ref().map(|state| state.prev_foreground.0)
  });

  if let Some(prev_foreground) =
    prev_foreground.filter(|handle| *handle != 0)
  {
    let _ = NativeWindow::new(prev_foreground).focus();
  }

  let _ = unsafe { DestroyWindow(hwnd) };
}

/// Runs a callback with the window's state and redraws the window if the
/// callback returns `true`.
fn update_state(
  hwnd: HWND,
  callback: impl FnOnce(&mut WindowState) -> bool,
) {
  let should_redraw =
    STATE.with_borrow_mut(|state| state.as_mut().is_some_and(callback));

  if should_redraw {
    unsafe { InvalidateRect(hwnd, None, false) };
  }
}

/// Window procedure of the viewer.
#[allow(clippy::cast_possible_truncation)]
extern "system" fn window_proc(
  hwnd: HWND,
  message: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match message {
    WM_PAINT => {
      unsafe { ValidateRect(hwnd, None) };

      update_state(hwnd, |state| {
        if let Err(err) = state.paint(hwnd) {
          tracing::warn!("Failed to draw keybinding viewer: {}", err);
          return false;
        }

        // Paint again if the target was lost.
        state.target.is_none()
      });

      LRESULT(0)
    }
    // The whole window is drawn on paint, so erasing would only flicker.
    WM_ERASEBKGND => LRESULT(1),
    WM_KEYDOWN => {
      let key = VIRTUAL_KEY(wparam.0 as u16);

      if key == VK_ESCAPE {
        close_window(hwnd);
      } else {
        update_state(hwnd, |state| state.handle_key(key));
      }

      LRESULT(0)
    }
    WM_CHAR => {
      let character = char::from_u32(wparam.0 as u32)
        .filter(|character| !character.is_control());

      if let Some(character) = character {
        update_state(hwnd, |state| {
          state.query.push(character);
          state.update_query();
          true
        });
      }

      LRESULT(0)
    }
    WM_MOUSEWHEEL => {
      // The scroll distance is the signed high word of `wparam`.
      #[allow(clippy::cast_possible_wrap, clippy::cast_precision_loss)]
      let notches =
        f32::from((wparam.0 >> 16) as u16 as i16) / WHEEL_DELTA as f32;

      update_state(hwnd, |state| {
        state.scroll_by(-notches * SCROLL_STEP);
        true
      });

      LRESULT(0)
    }
    // Close the window when another window gets focus. This is posted,
    // since a window can't be destroyed while it's being deactivated.
    WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
      let _ = unsafe {
        PostMessageW(hwnd, WM_DESTROY_REQUEST, WPARAM(0), LPARAM(0))
      };

      LRESULT(0)
    }
    WM_DESTROY_REQUEST => {
      let _ = unsafe { DestroyWindow(hwnd) };
      LRESULT(0)
    }
    WM_CLOSE => {
      close_window(hwnd);
      LRESULT(0)
    }
    WM_DESTROY => {
      unsafe { PostQuitMessage(0) };
      LRESULT(0)
    }
    _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
  }
}
