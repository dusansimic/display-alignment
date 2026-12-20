// SPDX-License-Identifier: BSD-2-Clause
//! D-Bus layer: the `org.gnome.Mutter.DisplayConfig` proxy and the typed state model.

// Some items are used only by the UI phases that come after this one.
#![allow(dead_code)]

pub mod display_config;
pub mod model;

pub use display_config::{DisplayConfigProxy, read_state};
pub use model::{LogicalMonitor, Mode, Monitor, MonitorSpec, State};
