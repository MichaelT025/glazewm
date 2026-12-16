use windows::{
  core::{w, PCWSTR},
  Win32::{
    Foundation::BOOL,
    Graphics::{
      Direct2D::{
        Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F},
        ID2D1RenderTarget, ID2D1SolidColorBrush,
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
        D2D1_ROUNDED_RECT,
      },
      DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
        IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS,
        DWRITE_WORD_WRAPPING_NO_WRAP,
      },
    },
  },
};

use crate::{Color, KeybindingViewerSection};

/// Width of the viewer in device-independent pixels (DIPs).
pub(crate) const VIEWER_WIDTH: f32 = 760.0;

/// Maximum height of the viewer in DIPs.
const VIEWER_MAX_HEIGHT: f32 = 720.0;

const PADDING: f32 = 28.0;
const HEADER_HEIGHT: f32 = 72.0;
const FOOTER_HEIGHT: f32 = 44.0;
const SECTION_HEIGHT: f32 = 46.0;
const ROW_HEIGHT: f32 = 36.0;
const KEYS_COLUMN_WIDTH: f32 = 318.0;
const KEY_HEIGHT: f32 = 24.0;
const KEY_PADDING: f32 = 8.0;
const KEY_GAP: f32 = 4.0;
const CORNER_RADIUS: f32 = 8.0;

const BACKGROUND: D2D1_COLOR_F = from_hex(0x001a_1b26);
const KEY_BACKGROUND: D2D1_COLOR_F = from_hex(0x0029_2e42);
const OUTLINE: D2D1_COLOR_F = from_hex(0x003b_4261);
const TEXT: D2D1_COLOR_F = from_hex(0x00c0_caf5);
const MUTED_TEXT: D2D1_COLOR_F = from_hex(0x0084_8db8);

/// Monospace fonts to use, in order of preference. Consolas is available
/// on all versions of Windows.
const FONT_FAMILIES: [PCWSTR; 3] =
  [w!("JetBrains Mono"), w!("Cascadia Mono"), w!("Consolas")];

/// What to draw in a frame. All sizes are in DIPs.
pub(crate) struct Frame<'a> {
  pub(crate) sections: &'a [KeybindingViewerSection],
  pub(crate) query: &'a str,
  pub(crate) accent_color: &'a Color,
  pub(crate) scroll_offset: f32,
  pub(crate) width: f32,
  pub(crate) height: f32,
}

/// Draws the viewer to a Direct2D render target.
pub(crate) struct Renderer {
  dwrite: IDWriteFactory,
  text_format: IDWriteTextFormat,
  search_format: IDWriteTextFormat,
  key_format: IDWriteTextFormat,
  title_format: IDWriteTextFormat,
}

impl Renderer {
  /// Creates a renderer and loads its fonts.
  pub(crate) fn new() -> crate::Result<Self> {
    let dwrite: IDWriteFactory =
      unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;

    let family = font_family(&dwrite)?;

    Ok(Self {
      text_format: text_format(
        &dwrite,
        family,
        13.5,
        DWRITE_FONT_WEIGHT_NORMAL,
      )?,
      search_format: text_format(
        &dwrite,
        family,
        16.0,
        DWRITE_FONT_WEIGHT_NORMAL,
      )?,
      key_format: text_format(
        &dwrite,
        family,
        12.0,
        DWRITE_FONT_WEIGHT_NORMAL,
      )?,
      title_format: text_format(
        &dwrite,
        family,
        13.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
      )?,
      dwrite,
    })
  }

  /// Gets the total height of the list.
  #[allow(clippy::cast_precision_loss)]
  pub(crate) fn list_height(sections: &[KeybindingViewerSection]) -> f32 {
    sections
      .iter()
      .map(|section| {
        SECTION_HEIGHT + ROW_HEIGHT * section.rows.len() as f32
      })
      .sum()
  }

  /// Gets the height of the visible part of the list.
  pub(crate) fn viewport_height(viewer_height: f32) -> f32 {
    viewer_height - HEADER_HEIGHT - FOOTER_HEIGHT
  }

  /// Gets the viewer height that fits the whole list, up to a maximum.
  pub(crate) fn preferred_height(
    sections: &[KeybindingViewerSection],
    max_height: f32,
  ) -> f32 {
    // Add some space below the last row.
    let height =
      HEADER_HEIGHT + Self::list_height(sections) + 12.0 + FOOTER_HEIGHT;

    height.min(max_height).min(VIEWER_MAX_HEIGHT)
  }

  /// Draws a frame. Must be called between `BeginDraw` and `EndDraw`.
  pub(crate) fn draw(
    &self,
    target: &ID2D1RenderTarget,
    frame: &Frame,
  ) -> crate::Result<()> {
    let brushes = Brushes {
      accent: create_brush(target, &to_d2d_color(frame.accent_color))?,
      key_background: create_brush(target, &KEY_BACKGROUND)?,
      outline: create_brush(target, &OUTLINE)?,
      text: create_brush(target, &TEXT)?,
      muted_text: create_brush(target, &MUTED_TEXT)?,
    };

    unsafe { target.Clear(Some(&BACKGROUND)) };

    self.draw_header(target, frame, &brushes)?;
    self.draw_list(target, frame, &brushes)?;
    self.draw_footer(target, frame, &brushes)?;

    // Draw the border last, so that it's above everything else.
    unsafe {
      target.DrawRoundedRectangle(
        &rounded_rect(
          1.0,
          1.0,
          frame.width - 2.0,
          frame.height - 2.0,
          CORNER_RADIUS - 1.0,
        ),
        &brushes.accent,
        2.0,
        None,
      );
    }

    Ok(())
  }

  /// Draws the search field.
  fn draw_header(
    &self,
    target: &ID2D1RenderTarget,
    frame: &Frame,
    brushes: &Brushes,
  ) -> crate::Result<()> {
    let center = HEADER_HEIGHT / 2.0;

    let prompt = self.layout(">", &self.search_format)?;
    let text_x = PADDING
      + draw_text(target, &prompt, PADDING, center, &brushes.accent)?
      + 12.0;

    let caret_x = if frame.query.is_empty() {
      let placeholder =
        self.layout("Search keybindings", &self.search_format)?;

      draw_text(
        target,
        &placeholder,
        text_x + 6.0,
        center,
        &brushes.muted_text,
      )?;

      text_x
    } else {
      let query = self.layout(frame.query, &self.search_format)?;
      text_x
        + draw_text(target, &query, text_x, center, &brushes.text)?
        + 2.0
    };

    unsafe {
      target.FillRectangle(
        &rect(caret_x, center - 10.0, 2.0, 20.0),
        &brushes.accent,
      );
      target.FillRectangle(
        &rect(0.0, HEADER_HEIGHT - 1.0, frame.width, 1.0),
        &brushes.outline,
      );
    }

    Ok(())
  }

  /// Draws the list of keybindings and its scrollbar.
  fn draw_list(
    &self,
    target: &ID2D1RenderTarget,
    frame: &Frame,
    brushes: &Brushes,
  ) -> crate::Result<()> {
    if frame.sections.is_empty() {
      let message =
        self.layout("No matching keybindings", &self.text_format)?;

      draw_text(
        target,
        &message,
        PADDING,
        HEADER_HEIGHT + 34.0,
        &brushes.muted_text,
      )?;

      return Ok(());
    }

    let viewport_height = Self::viewport_height(frame.height);

    unsafe {
      target.PushAxisAlignedClip(
        &rect(0.0, HEADER_HEIGHT, frame.width, viewport_height),
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
      );
    }

    // The clip has to be removed even if drawing the rows fails.
    let result = self.draw_rows(target, frame, brushes);
    unsafe { target.PopAxisAlignedClip() };
    result?;

    // Draw a scrollbar if the list doesn't fit.
    let list_height = Self::list_height(frame.sections);

    if list_height > viewport_height {
      let track_height = viewport_height - 16.0;
      let thumb_height =
        (track_height * viewport_height / list_height).max(32.0);
      let progress = frame.scroll_offset / (list_height - viewport_height);

      unsafe {
        target.FillRoundedRectangle(
          &rounded_rect(
            frame.width - 12.0,
            HEADER_HEIGHT + 8.0 + (track_height - thumb_height) * progress,
            4.0,
            thumb_height,
            2.0,
          ),
          &brushes.outline,
        );
      }
    }

    Ok(())
  }

  /// Draws the section titles and rows that are scrolled into view.
  fn draw_rows(
    &self,
    target: &ID2D1RenderTarget,
    frame: &Frame,
    brushes: &Brushes,
  ) -> crate::Result<()> {
    let bottom = frame.height - FOOTER_HEIGHT;
    let is_visible =
      |y: f32, height: f32| y + height > HEADER_HEIGHT && y < bottom;

    let description_x = PADDING + KEYS_COLUMN_WIDTH;
    let description_width = frame.width - description_x - PADDING;

    let mut y = HEADER_HEIGHT - frame.scroll_offset;

    for section in frame.sections {
      if is_visible(y, SECTION_HEIGHT) {
        let title = self.layout(&section.title, &self.title_format)?;
        draw_text(
          target,
          &title,
          PADDING,
          y + SECTION_HEIGHT - 16.0,
          &brushes.accent,
        )?;
      }

      y += SECTION_HEIGHT;

      for row in &section.rows {
        if is_visible(y, ROW_HEIGHT) {
          let center = y + ROW_HEIGHT / 2.0;
          self.draw_keys(target, &row.bindings, center, brushes)?;

          let description =
            self.layout(&row.description, &self.text_format)?;
          unsafe { description.SetMaxWidth(description_width) }?;

          draw_text(
            target,
            &description,
            description_x,
            center,
            &brushes.text,
          )?;
        }

        y += ROW_HEIGHT;
      }
    }

    Ok(())
  }

  /// Draws the key labels of a row.
  fn draw_keys(
    &self,
    target: &ID2D1RenderTarget,
    bindings: &[Vec<String>],
    center: f32,
    brushes: &Brushes,
  ) -> crate::Result<()> {
    const SEPARATOR_WIDTH: f32 = 18.0;

    let max_x = PADDING + KEYS_COLUMN_WIDTH - 12.0;
    let mut x = PADDING;

    for (index, keys) in bindings.iter().enumerate() {
      let labels = keys
        .iter()
        .map(|key| {
          let label = self.layout(key, &self.key_format)?;
          let text_width = text_metrics(&label)?.width;
          let key_width = (text_width + KEY_PADDING * 2.0).max(KEY_HEIGHT);
          Ok((label, text_width, key_width))
        })
        .collect::<crate::Result<Vec<_>>>()?;

      if index > 0 {
        let binding_width = labels
          .iter()
          .map(|(_, _, key_width)| key_width + KEY_GAP)
          .sum::<f32>();

        // Leave out alternatives that don't fit.
        if x + SEPARATOR_WIDTH + binding_width > max_x {
          break;
        }

        let separator = self.layout("/", &self.key_format)?;
        draw_text(
          target,
          &separator,
          x + 4.0,
          center,
          &brushes.muted_text,
        )?;

        x += SEPARATOR_WIDTH;
      }

      for (label, text_width, key_width) in labels {
        // Offset by half a pixel to get a sharp outline.
        let key = rounded_rect(
          x + 0.5,
          center - KEY_HEIGHT / 2.0 + 0.5,
          key_width - 1.0,
          KEY_HEIGHT - 1.0,
          4.0,
        );

        unsafe {
          target
            .FillRoundedRectangle(&raw const key, &brushes.key_background);
          target.DrawRoundedRectangle(
            &raw const key,
            &brushes.outline,
            1.0,
            None,
          );
        }

        draw_text(
          target,
          &label,
          x + (key_width - text_width) / 2.0,
          center,
          &brushes.text,
        )?;

        x += key_width + KEY_GAP;
      }
    }

    Ok(())
  }

  /// Draws the number of keybindings and how to use the viewer.
  fn draw_footer(
    &self,
    target: &ID2D1RenderTarget,
    frame: &Frame,
    brushes: &Brushes,
  ) -> crate::Result<()> {
    let top = frame.height - FOOTER_HEIGHT;
    let center = top + FOOTER_HEIGHT / 2.0;

    unsafe {
      target.FillRectangle(
        &rect(0.0, top, frame.width, 1.0),
        &brushes.outline,
      );
    }

    let count = frame
      .sections
      .iter()
      .map(|section| section.rows.len())
      .sum::<usize>();

    let count_label = self.layout(
      &format!(
        "{count} {}",
        if count == 1 {
          "keybinding"
        } else {
          "keybindings"
        }
      ),
      &self.key_format,
    )?;

    draw_text(target, &count_label, PADDING, center, &brushes.muted_text)?;

    let hint = self.layout("↑↓ scroll   Esc close", &self.key_format)?;
    let hint_x = frame.width - PADDING - text_metrics(&hint)?.width;
    draw_text(target, &hint, hint_x, center, &brushes.muted_text)?;

    Ok(())
  }

  /// Creates a single-line text layout.
  fn layout(
    &self,
    text: &str,
    format: &IDWriteTextFormat,
  ) -> crate::Result<IDWriteTextLayout> {
    let text = text.encode_utf16().collect::<Vec<_>>();

    Ok(unsafe {
      self
        .dwrite
        .CreateTextLayout(&text, format, VIEWER_WIDTH, 100.0)
    }?)
  }
}

/// Brushes used within a frame.
struct Brushes {
  accent: ID2D1SolidColorBrush,
  key_background: ID2D1SolidColorBrush,
  outline: ID2D1SolidColorBrush,
  text: ID2D1SolidColorBrush,
  muted_text: ID2D1SolidColorBrush,
}

/// Gets the first font in [`FONT_FAMILIES`] that's installed.
fn font_family(dwrite: &IDWriteFactory) -> crate::Result<PCWSTR> {
  let mut collection: Option<IDWriteFontCollection> = None;
  unsafe { dwrite.GetSystemFontCollection(&raw mut collection, false) }?;

  let is_installed = |family: &PCWSTR| {
    let (mut index, mut exists) = (0, BOOL::default());

    collection.as_ref().is_some_and(|collection| {
      unsafe {
        collection.FindFamilyName(*family, &raw mut index, &raw mut exists)
      }
      .is_ok()
        && exists.as_bool()
    })
  };

  Ok(
    FONT_FAMILIES
      .into_iter()
      .find(is_installed)
      .unwrap_or(w!("Consolas")),
  )
}

/// Creates a format for single-line text.
fn text_format(
  dwrite: &IDWriteFactory,
  family: PCWSTR,
  size: f32,
  weight: DWRITE_FONT_WEIGHT,
) -> crate::Result<IDWriteTextFormat> {
  let format = unsafe {
    dwrite.CreateTextFormat(
      family,
      None,
      weight,
      DWRITE_FONT_STYLE_NORMAL,
      DWRITE_FONT_STRETCH_NORMAL,
      size,
      w!("en-us"),
    )
  }?;

  unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) }?;
  Ok(format)
}

/// Draws a text layout that's vertically centered around `center`.
///
/// Returns the width of the text.
fn draw_text(
  target: &ID2D1RenderTarget,
  layout: &IDWriteTextLayout,
  x: f32,
  center: f32,
  brush: &ID2D1SolidColorBrush,
) -> crate::Result<f32> {
  let metrics = text_metrics(layout)?;
  unsafe { layout.SetMaxHeight(metrics.height) }?;

  unsafe {
    target.DrawTextLayout(
      D2D_POINT_2F {
        x,
        y: center - metrics.height / 2.0,
      },
      layout,
      brush,
      D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
  }

  Ok(metrics.widthIncludingTrailingWhitespace)
}

/// Gets the size of a text layout.
fn text_metrics(
  layout: &IDWriteTextLayout,
) -> crate::Result<DWRITE_TEXT_METRICS> {
  let mut metrics = DWRITE_TEXT_METRICS::default();
  unsafe { layout.GetMetrics(&raw mut metrics) }?;
  Ok(metrics)
}

/// Creates a brush with a solid color.
fn create_brush(
  target: &ID2D1RenderTarget,
  color: &D2D1_COLOR_F,
) -> crate::Result<ID2D1SolidColorBrush> {
  Ok(unsafe { target.CreateSolidColorBrush(color, None) }?)
}

/// Creates a rectangle from its position and size.
fn rect(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
  D2D_RECT_F {
    left: x,
    top: y,
    right: x + width,
    bottom: y + height,
  }
}

/// Creates a rounded rectangle from its position, size and corner radius.
fn rounded_rect(
  x: f32,
  y: f32,
  width: f32,
  height: f32,
  radius: f32,
) -> D2D1_ROUNDED_RECT {
  D2D1_ROUNDED_RECT {
    rect: rect(x, y, width, height),
    radiusX: radius,
    radiusY: radius,
  }
}

/// Converts a color in `0xRRGGBB` format.
#[allow(clippy::cast_precision_loss)]
const fn from_hex(hex: u32) -> D2D1_COLOR_F {
  D2D1_COLOR_F {
    r: ((hex >> 16) & 0xff) as f32 / 255.0,
    g: ((hex >> 8) & 0xff) as f32 / 255.0,
    b: (hex & 0xff) as f32 / 255.0,
    a: 1.0,
  }
}

/// Converts a color from the user config.
fn to_d2d_color(color: &Color) -> D2D1_COLOR_F {
  D2D1_COLOR_F {
    r: f32::from(color.r) / 255.0,
    g: f32::from(color.g) / 255.0,
    b: f32::from(color.b) / 255.0,
    a: 1.0,
  }
}
