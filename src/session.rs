// SPDX-License-Identifier: BSD-2-Clause
//! Alignment session. P3 has only the entry point: the overlays (P4) and the apply flow (P5)
//! come later and will own the state machine here.

use gtk::glib;

use crate::ui::DaWindow;

/// Start an alignment of `target` against `reference` (connector names of the displays).
///
/// Stub: it only logs the request.
pub fn start_alignment(_window: &DaWindow, target: &str, reference: &str) {
    glib::g_message!(
        "display-alignment",
        "start alignment: target {target}, reference {reference} (not implemented yet)"
    );
}
