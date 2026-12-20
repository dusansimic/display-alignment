// SPDX-License-Identifier: BSD-2-Clause
//! Map a display of the Mutter layout to a `GdkMonitor` for `fullscreen_on_monitor()`.
//!
//! `gdk_monitor_get_connector()` gives the same name as DisplayConfig (`DP-1`, `eDP-1`). If GDK
//! does not know the connector, the geometry is compared. The rules are in
//! `display_alignment::guides::pick_monitor`.

use gtk::{gdk, prelude::*};

use display_alignment::{guides::pick_monitor, layout::Rect};

/// The `GdkMonitor` of the display with these `connectors` (a mirrored group has several) and
/// this layout rectangle.
pub fn find_monitor(
    display: &gdk::Display,
    connectors: &[String],
    rect: &Rect,
) -> Option<gdk::Monitor> {
    let monitors = display.monitors();
    let all: Vec<gdk::Monitor> = (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .collect();
    let described: Vec<(Option<String>, Rect)> = all
        .iter()
        .map(|m| {
            let geo = m.geometry();
            (
                m.connector().map(|c| c.to_string()),
                Rect {
                    x: geo.x(),
                    y: geo.y(),
                    w: geo.width(),
                    h: geo.height(),
                },
            )
        })
        .collect();
    pick_monitor(&described, connectors, rect).map(|i| all[i].clone())
}
