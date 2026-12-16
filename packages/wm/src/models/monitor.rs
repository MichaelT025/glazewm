use std::{
  cell::{Ref, RefCell, RefMut},
  collections::VecDeque,
  rc::Rc,
};

use anyhow::Context;
use uuid::Uuid;
use wm_common::{ContainerDto, MonitorDto};
use wm_platform::{Display, Rect};

use crate::{
  impl_common_getters, impl_container_debug,
  models::{
    Container, DirectionContainer, NativeMonitorProperties,
    TilingContainer, WindowContainer, Workspace,
  },
  traits::{CommonGetters, PositionGetters},
};

#[derive(Clone)]
pub struct Monitor(Rc<RefCell<MonitorInner>>);

struct MonitorInner {
  id: Uuid,
  parent: Option<Container>,
  children: VecDeque<Container>,
  child_focus_order: VecDeque<Uuid>,
  native: Display,
  native_properties: NativeMonitorProperties,
}

impl Monitor {
  pub fn new(
    native_display: Display,
    native_properties: NativeMonitorProperties,
  ) -> Self {
    let monitor = MonitorInner {
      id: Uuid::new_v4(),
      parent: None,
      children: VecDeque::new(),
      child_focus_order: VecDeque::new(),
      native: native_display,
      native_properties,
    };

    Self(Rc::new(RefCell::new(monitor)))
  }

  pub fn native(&self) -> Display {
    self.0.borrow().native.clone()
  }

  pub fn set_native(&self, native: Display) {
    self.0.borrow_mut().native = native;
  }

  pub fn native_properties(&self) -> NativeMonitorProperties {
    self.0.borrow().native_properties.clone()
  }

  pub fn set_native_properties(
    &self,
    native_properties: NativeMonitorProperties,
  ) {
    self.0.borrow_mut().native_properties = native_properties;
  }

  pub fn displayed_workspace(&self) -> Option<Workspace> {
    self
      .child_focus_order()
      .filter_map(|child| child.as_workspace().cloned())
      .find(|workspace| !workspace.is_scratchpad())
  }

  pub fn workspaces(&self) -> Vec<Workspace> {
    self
      .children()
      .into_iter()
      .filter_map(|container| container.as_workspace().cloned())
      .collect()
  }

  /// Moves the scratchpad to the end of the focus order.
  ///
  /// Otherwise, a hidden window could be seen as focused after the
  /// displayed workspace is removed from the monitor.
  pub fn move_scratchpad_to_focus_end(&self) {
    let scratchpad_ids = self
      .workspaces()
      .iter()
      .filter(|workspace| workspace.is_scratchpad())
      .map(CommonGetters::id)
      .collect::<Vec<_>>();

    let mut focus_order = self.borrow_child_focus_order_mut();
    focus_order.retain(|id| !scratchpad_ids.contains(id));
    focus_order.extend(scratchpad_ids);
  }

  /// Whether there is a difference in DPI between this monitor and the
  /// parent monitor of another container.
  pub fn has_dpi_difference(
    &self,
    other: &Container,
  ) -> anyhow::Result<bool> {
    let dpi = self.native_properties().dpi;

    let other_dpi = other
      .monitor()
      .map(|monitor| monitor.native_properties().dpi)
      .context("Failed to get DPI of other monitor.")?;

    Ok(dpi != other_dpi)
  }

  pub fn to_dto(&self) -> anyhow::Result<ContainerDto> {
    let rect = self.to_rect()?;

    // The scratchpad is internal, so status bars shouldn't show it.
    let is_visible = |child: &Container| {
      child
        .as_workspace()
        .is_none_or(|workspace| !workspace.is_scratchpad())
    };

    let children = self
      .children()
      .iter()
      .filter(|child| is_visible(child))
      .map(CommonGetters::to_dto)
      .try_collect()?;

    let child_focus_order = self
      .child_focus_order()
      .filter(is_visible)
      .map(|child| child.id())
      .collect();

    Ok(ContainerDto::Monitor(MonitorDto {
      id: self.id(),
      parent_id: self.parent().map(|parent| parent.id()),
      children,
      child_focus_order,
      has_focus: self.has_focus(None),
      width: rect.width(),
      height: rect.height(),
      x: rect.x(),
      y: rect.y(),
      dpi: self.native_properties().dpi,
      scale_factor: self.native_properties().scale_factor,
      #[cfg(target_os = "windows")]
      handle: Some(self.native_properties().handle),
      #[cfg(not(target_os = "windows"))]
      handle: None,
      device_name: self.native_properties().device_name,
      #[cfg(target_os = "windows")]
      device_path: self.native_properties().device_path,
      #[cfg(not(target_os = "windows"))]
      device_path: None,
      #[cfg(target_os = "windows")]
      hardware_id: self.native_properties().hardware_id,
      #[cfg(not(target_os = "windows"))]
      hardware_id: None,
      working_rect: self.native_properties().working_area,
    }))
  }
}

impl_container_debug!(Monitor);
impl_common_getters!(Monitor);

impl PositionGetters for Monitor {
  fn to_rect(&self) -> anyhow::Result<Rect> {
    Ok(self.0.borrow().native_properties.bounds.clone())
  }
}

impl std::fmt::Display for Monitor {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(
      f,
      "Monitor(device_name={})",
      self.native_properties().device_name,
    )
  }
}
