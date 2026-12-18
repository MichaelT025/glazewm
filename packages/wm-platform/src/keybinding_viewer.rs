use crate::{Color, Rect};

/// Content to display in a [`KeybindingViewer`].
#[derive(Clone, Debug, PartialEq)]
pub struct KeybindingViewerContent {
  /// Color of the window's border and highlights.
  pub accent_color: Color,

  /// Groups of keybindings, in the order that they're displayed.
  pub sections: Vec<KeybindingViewerSection>,
}

impl KeybindingViewerContent {
  /// Gets the sections and rows that match a search query.
  ///
  /// Every word in the query has to appear in a row's keys, description or
  /// section title. Sections without any matching rows are left out.
  #[must_use]
  pub fn filter(&self, query: &str) -> Vec<KeybindingViewerSection> {
    let query = query.to_lowercase();
    let words = query.split_whitespace().collect::<Vec<_>>();

    self
      .sections
      .iter()
      .filter_map(|section| {
        let rows = section
          .rows
          .iter()
          .filter(|row| {
            let keys = row
              .bindings
              .iter()
              .map(|keys| format!("{} {}", keys.join(" "), keys.join("+")))
              .collect::<Vec<_>>()
              .join(" ");

            let text =
              format!("{keys} {} {}", row.description, section.title)
                .to_lowercase();

            words.iter().all(|word| text.contains(word))
          })
          .cloned()
          .collect::<Vec<_>>();

        (!rows.is_empty()).then(|| KeybindingViewerSection {
          title: section.title.clone(),
          rows,
        })
      })
      .collect()
  }
}

/// Group of related keybindings.
#[derive(Clone, Debug, PartialEq)]
pub struct KeybindingViewerSection {
  pub title: String,
  pub rows: Vec<KeybindingViewerRow>,
}

/// Single keybinding.
#[derive(Clone, Debug, PartialEq)]
pub struct KeybindingViewerRow {
  /// Alternative key combinations that trigger the keybinding. Each one
  /// is a list of key labels (e.g. `["Alt", "Shift", "H"]`).
  pub bindings: Vec<Vec<String>>,

  /// Human-readable description of what the keybinding does.
  pub description: String,
}

/// Searchable overlay window that lists keybindings.
///
/// # Platform-specific
///
/// - **macOS**: Not implemented yet. [`KeybindingViewer::toggle`] does
///   nothing.
#[derive(Debug, Default)]
pub struct KeybindingViewer {
  #[cfg(target_os = "windows")]
  inner: crate::platform_impl::keybinding_viewer::KeybindingViewer,
}

impl KeybindingViewer {
  /// Creates a viewer. No window is shown until
  /// [`KeybindingViewer::toggle`] is called.
  #[must_use]
  pub fn new() -> Self {
    Self::default()
  }

  /// Shows the viewer centered within `monitor_rect`, or closes it if it's
  /// already open.
  // LINT: The arguments are only used on Windows.
  #[cfg_attr(
    not(target_os = "windows"),
    allow(
      unused_variables,
      clippy::unused_self,
      clippy::unnecessary_wraps,
      clippy::needless_pass_by_value
    )
  )]
  pub fn toggle(
    &mut self,
    content: KeybindingViewerContent,
    monitor_rect: &Rect,
    scale_factor: f32,
  ) -> crate::Result<()> {
    #[cfg(target_os = "windows")]
    self.inner.toggle(content, monitor_rect, scale_factor)?;

    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn row(keys: &[&str], description: &str) -> KeybindingViewerRow {
    KeybindingViewerRow {
      bindings: vec![keys.iter().map(ToString::to_string).collect()],
      description: description.to_string(),
    }
  }

  fn content() -> KeybindingViewerContent {
    KeybindingViewerContent {
      accent_color: "#8dbcff".parse().unwrap(),
      sections: vec![
        KeybindingViewerSection {
          title: "Windows".to_string(),
          rows: vec![
            row(&["Alt", "H"], "Focus left"),
            row(&["Alt", "Shift", "H"], "Move window left"),
          ],
        },
        KeybindingViewerSection {
          title: "Layout".to_string(),
          rows: vec![row(&["Alt", "V"], "Change split direction")],
        },
      ],
    }
  }

  #[test]
  fn empty_query_matches_everything() {
    assert_eq!(content().filter("  "), content().sections);
  }

  #[test]
  fn query_matches_keys_and_description() {
    let sections = content().filter("SHIFT left");
    assert_eq!(sections.len(), 1);
    assert_eq!(
      sections[0].rows,
      vec![row(&["Alt", "Shift", "H"], "Move window left")]
    );

    assert_eq!(content().filter("alt+v")[0].title, "Layout");
    assert!(content().filter("workspace").is_empty());
  }
}
