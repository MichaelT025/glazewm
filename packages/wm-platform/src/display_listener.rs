use tokio::sync::mpsc;

use crate::{platform_impl, Dispatcher};

/// Cause of a potential change to the display settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayEvent {
  /// Displays were connected, disconnected, or rearranged, or their
  /// resolution or working area has changed.
  SettingsChanged,

  /// Any device was connected or disconnected, which isn't necessarily a
  /// display (e.g. a USB device).
  ///
  /// # Platform-specific
  ///
  /// - **macOS**: Never emitted.
  DeviceChanged,
}

/// A listener for system-wide display setting changes.
///
/// Detects changes to display configuration including resolution changes,
/// display connections/disconnections, and working area changes.
pub struct DisplayListener {
  event_rx: mpsc::UnboundedReceiver<DisplayEvent>,

  /// Inner platform-specific display listener.
  inner: platform_impl::DisplayListener,
}

impl DisplayListener {
  /// Creates a new [`DisplayListener`].
  pub fn new(dispatcher: &Dispatcher) -> crate::Result<Self> {
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let inner = platform_impl::DisplayListener::new(event_tx, dispatcher)?;
    Ok(Self { event_rx, inner })
  }

  /// Returns when the next display settings change is detected.
  ///
  /// Returns `None` if the channel has been closed.
  pub async fn next_event(&mut self) -> Option<DisplayEvent> {
    self.event_rx.recv().await
  }

  /// Terminates the display listener.
  pub fn terminate(&mut self) -> crate::Result<()> {
    self.inner.terminate()
  }
}
