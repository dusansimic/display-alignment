// SPDX-License-Identifier: BSD-2-Clause
//! Logic of the alignment overlays, with no GTK: the geometry of the edge boxes, which boxes are
//! active, the guide line that follows the pointer or the keys, the conversion from local
//! window coordinates to layout coordinates, the texts and the monitor matching.
//!
//! The overlay widgets (`ui/overlay.rs`) only draw this model and forward the input to it.
//! All sizes here are logical pixels of the overlay window, unless a name says `layout`.

use gettextrs::gettext;

use crate::layout::{Axis, Rect, Side};
use crate::preview::RectF;
use crate::viewmodel::fill;

/// Side boxes (left, right): 6 % of the width, 60 % of the height.
pub const SIDE_BOX_WIDTH: f64 = 0.06;
pub const SIDE_BOX_HEIGHT: f64 = 0.60;
/// Top and bottom boxes: 50 % of the width, 8 % of the height.
pub const END_BOX_WIDTH: f64 = 0.50;
pub const END_BOX_HEIGHT: f64 = 0.08;
/// Thickness of a guide line in logical pixels.
pub const LINE_THICKNESS: f64 = 2.0;
/// Thickness in high-contrast mode.
pub const LINE_THICKNESS_HIGH_CONTRAST: f64 = 4.0;
/// How close (logical pixels) the pointer must be to a reference line to grab it.
pub const GRAB_DISTANCE: f64 = 14.0;
/// Step of the arrow keys and of the scroll wheel, in logical pixels. With Shift it is 10 times
/// larger.
pub const STEP: i32 = 1;
pub const STEP_SHIFT: i32 = 10;

/// One of the four edge boxes of the target overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];

    /// The axis of the value that the guide line of this box gives. A side box shows a
    /// horizontal line that follows the pointer height, so its value is `y`.
    pub fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Y,
            Self::Top | Self::Bottom => Axis::X,
        }
    }
}

/// The box rectangle in a window of `w` x `h`. Boxes touch the screen edge and are centered
/// along it.
pub fn edge_rect(edge: Edge, w: f64, h: f64) -> RectF {
    match edge {
        Edge::Left | Edge::Right => {
            let (bw, bh) = (w * SIDE_BOX_WIDTH, h * SIDE_BOX_HEIGHT);
            RectF {
                x: if edge == Edge::Left { 0.0 } else { w - bw },
                y: (h - bh) / 2.0,
                w: bw,
                h: bh,
            }
        }
        Edge::Top | Edge::Bottom => {
            let (bw, bh) = (w * END_BOX_WIDTH, h * END_BOX_HEIGHT);
            RectF {
                x: (w - bw) / 2.0,
                y: if edge == Edge::Top { 0.0 } else { h - bh },
                w: bw,
                h: bh,
            }
        }
    }
}

/// Is the box active for this relation of the target to the reference? Neighbors left or right
/// of each other use the side boxes (the `y` axis changes), neighbors above or below use the
/// top and bottom boxes. Without a relation all four are active.
pub fn edge_active(side: Option<Side>, edge: Edge) -> bool {
    match side {
        None => true,
        Some(side) => side.free_axis() == edge.axis(),
    }
}

/// The box under a point, if any.
pub fn edge_at(w: f64, h: f64, x: f64, y: f64) -> Option<Edge> {
    Edge::ALL.into_iter().find(|&e| {
        let r = edge_rect(e, w, h);
        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    })
}

/// A guide line: the value is the local position on its axis. For `Y` the line is horizontal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub axis: Axis,
    pub value: i32,
}

/// What one box looks like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxView {
    pub edge: Edge,
    pub rect: RectF,
    pub active: bool,
    pub hovered: bool,
}

/// State of the guide line on the target overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetGuide {
    side: Option<Side>,
    width: i32,
    height: i32,
    line: Option<Line>,
    /// The box that the line belongs to. The readout is drawn next to it.
    anchor: Option<Edge>,
    hover: Option<Edge>,
}

impl TargetGuide {
    pub fn new(side: Option<Side>) -> Self {
        Self {
            side,
            width: 0,
            height: 0,
            line: None,
            anchor: None,
            hover: None,
        }
    }

    pub fn side(&self) -> Option<Side> {
        self.side
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    /// Size of the window. A line that is outside of the new size is moved inside.
    pub fn set_size(&mut self, width: i32, height: i32) {
        self.width = width.max(0);
        self.height = height.max(0);
        if let Some(line) = self.line {
            self.line = Some(Line {
                value: self.clamp(line.axis, line.value),
                ..line
            });
        }
    }

    pub fn line(&self) -> Option<Line> {
        self.line
    }

    pub fn hover(&self) -> Option<Edge> {
        self.hover
    }

    pub fn anchor(&self) -> Option<Edge> {
        self.anchor
    }

    pub fn is_active(&self, edge: Edge) -> bool {
        edge_active(self.side, edge)
    }

    /// The axes for which a line can exist.
    pub fn axes(&self) -> impl Iterator<Item = Axis> + '_ {
        [Axis::X, Axis::Y].into_iter().filter(|a| {
            Edge::ALL
                .iter()
                .any(|&e| e.axis() == *a && self.is_active(e))
        })
    }

    pub fn boxes(&self) -> Vec<BoxView> {
        Edge::ALL
            .into_iter()
            .map(|edge| BoxView {
                edge,
                rect: edge_rect(edge, f64::from(self.width), f64::from(self.height)),
                active: self.is_active(edge),
                hovered: self.hover == Some(edge),
            })
            .collect()
    }

    fn extent(&self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.width,
            Axis::Y => self.height,
        }
    }

    /// Last pixel on the axis.
    fn clamp(&self, axis: Axis, value: i32) -> i32 {
        value.clamp(0, (self.extent(axis) - 1).max(0))
    }

    /// The pointer is at `(x, y)`. In an active box the line follows it; elsewhere the line stays
    /// where it was. Returns true when something to draw changed.
    pub fn pointer(&mut self, x: f64, y: f64) -> bool {
        let before = (self.line, self.anchor, self.hover);
        let edge = edge_at(f64::from(self.width), f64::from(self.height), x, y);
        self.hover = edge;
        if let Some(edge) = edge.filter(|&e| self.is_active(e)) {
            let pos = match edge.axis() {
                Axis::X => x,
                Axis::Y => y,
            };
            self.line = Some(Line {
                axis: edge.axis(),
                value: self.clamp(edge.axis(), pos.round() as i32),
            });
            self.anchor = Some(edge);
        }
        before != (self.line, self.anchor, self.hover)
    }

    /// Move the line by `delta` pixels along `axis` (arrow keys, scroll). When there is no line
    /// yet, one starts in the middle of the window, but only on an axis that is in use. A line
    /// on the other axis is not touched. Returns true when something changed.
    pub fn nudge(&mut self, axis: Axis, delta: i32) -> bool {
        match self.line {
            Some(line) if line.axis != axis => false,
            Some(line) => {
                let value = self.clamp(axis, line.value.saturating_add(delta));
                self.line = Some(Line { axis, value });
                value != line.value
            }
            None => {
                if !self.axes().any(|a| a == axis) {
                    return false;
                }
                let value = self.clamp(axis, self.extent(axis) / 2 + delta);
                self.line = Some(Line { axis, value });
                self.anchor = Edge::ALL
                    .into_iter()
                    .find(|&e| e.axis() == axis && self.is_active(e));
                true
            }
        }
    }

    /// The line as a rectangle across the window, snapped to device pixels.
    pub fn line_rect(&self, scale: f64, thickness: f64) -> Option<RectF> {
        let line = self.line?;
        Some(line_across(
            line.axis,
            f64::from(line.value),
            f64::from(self.width),
            f64::from(self.height),
            scale,
            thickness,
        ))
    }

    /// Text of the readout and the top-left corner where a box of `text_w` x `text_h` goes: next
    /// to the box of the line, on the inner side, close to the line.
    pub fn readout(&self, text_w: f64, text_h: f64) -> Option<(String, f64, f64)> {
        let line = self.line?;
        let anchor = self.anchor?;
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let value = f64::from(line.value);
        let gap = 16.0;
        let r = edge_rect(anchor, w, h);
        let (x, y) = match anchor {
            Edge::Left => (r.x + r.w + gap, value - text_h - gap / 2.0),
            Edge::Right => (r.x - gap - text_w, value - text_h - gap / 2.0),
            Edge::Top => (value + gap / 2.0, r.y + r.h + gap),
            Edge::Bottom => (value + gap / 2.0, r.y - gap - text_h),
        };
        // Keep the text on the screen. A line near the top has its text below it.
        let y = if y < 0.0 && matches!(anchor, Edge::Left | Edge::Right) {
            value + gap / 2.0
        } else {
            y
        };
        let x = x.clamp(0.0, (w - text_w).max(0.0));
        let y = y.clamp(0.0, (h - text_h).max(0.0));
        Some((readout_text(line.axis, line.value), x, y))
    }
}

/// Thickness of the guide lines: thicker in high-contrast mode.
pub fn line_thickness(high_contrast: bool) -> f64 {
    if high_contrast {
        LINE_THICKNESS_HIGH_CONTRAST
    } else {
        LINE_THICKNESS
    }
}

/// A line of `thickness` across the window, centered on `center` on its axis. The edges are
/// snapped to device pixels, so the line is crisp at fractional scales: at 1.25 the 2 px line
/// is 3 device pixels wide (2.4 logical pixels).
pub fn line_across(axis: Axis, center: f64, w: f64, h: f64, scale: f64, thickness: f64) -> RectF {
    let (start, len) = snap_line(center, thickness, scale);
    match axis {
        Axis::Y => RectF {
            x: 0.0,
            y: start,
            w,
            h: len,
        },
        Axis::X => RectF {
            x: start,
            y: 0.0,
            w: len,
            h,
        },
    }
}

/// Start and length of a line (logical pixels) whose edges fall on device pixels.
pub fn snap_line(center: f64, thickness: f64, scale: f64) -> (f64, f64) {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let device_len = (thickness * scale).round().max(1.0);
    let device_start = (center * scale - device_len / 2.0).round();
    (device_start / scale, device_len / scale)
}

/// State of the reference crosshair. By default both lines are at the center of the display.
/// The user can move a line (drag, arrow keys, wheel) to the height or position that matters
/// most, because two displays of different pixel density are only exactly continuous at one
/// height. A line that was never moved stays at the center and follows the window size.
///
/// Moved positions are kept in local window pixels, like the guide of the target, and are
/// converted to layout coordinates with [`to_layout`] when the capture is made.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceGuide {
    /// Logical size of the display in layout coordinates.
    layout_size: (i32, i32),
    /// Size of the window in local pixels.
    size: (i32, i32),
    /// The relation of the target to the reference. It decides which axis is used.
    side: Option<Side>,
    /// Moved positions: `[x, y]`. `None` is the center.
    custom: [Option<i32>; 2],
}

fn slot(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
    }
}

impl ReferenceGuide {
    pub fn new(layout_size: (i32, i32), side: Option<Side>) -> Self {
        Self {
            layout_size,
            size: (0, 0),
            side,
            custom: [None, None],
        }
    }

    pub fn layout_size(&self) -> (i32, i32) {
        self.layout_size
    }

    /// Size of the window. A moved line that is outside of the new size is moved inside.
    pub fn set_size(&mut self, width: i32, height: i32) {
        self.size = (width.max(0), height.max(0));
        for axis in [Axis::X, Axis::Y] {
            if let Some(value) = self.custom[slot(axis)] {
                self.custom[slot(axis)] = Some(self.clamp(axis, value));
            }
        }
    }

    /// Does the line of this axis count for the target? With a known relation only the line
    /// that the target moves along is used; the other one is only shown.
    pub fn is_used(&self, axis: Axis) -> bool {
        self.side.is_none_or(|side| side.free_axis() == axis)
    }

    /// Has the user moved this line?
    pub fn is_custom(&self, axis: Axis) -> bool {
        self.custom[slot(axis)].is_some()
    }

    fn extent(&self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.size.0,
            Axis::Y => self.size.1,
        }
    }

    fn layout_extent(&self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.layout_size.0,
            Axis::Y => self.layout_size.1,
        }
    }

    fn clamp(&self, axis: Axis, value: i32) -> i32 {
        value.clamp(0, (self.extent(axis) - 1).max(0))
    }

    /// Position of the line in local window pixels.
    pub fn local(&self, axis: Axis) -> f64 {
        match self.custom[slot(axis)] {
            Some(value) => f64::from(value),
            None => reference_center_local(self.layout_extent(axis), self.extent(axis)),
        }
    }

    /// Position of the line in layout coordinates, for the capture.
    pub fn reference_pos(&self, axis: Axis) -> i32 {
        match self.custom[slot(axis)] {
            Some(value) => to_layout(value, self.extent(axis), self.layout_extent(axis)),
            None => reference_center(self.layout_extent(axis)),
        }
    }

    /// Put a line at a local position (drag). Returns true when something changed. A line
    /// that is not used for this relation does not move.
    pub fn set_local(&mut self, axis: Axis, value: f64) -> bool {
        if !self.is_used(axis) {
            return false;
        }
        let value = self.clamp(axis, value.round() as i32);
        let before = self.custom[slot(axis)];
        self.custom[slot(axis)] = Some(value);
        before != Some(value)
    }

    /// Move a line by `delta` pixels (arrow keys, wheel). The first move starts at the
    /// current position, so a step from the center is exactly one step.
    pub fn nudge(&mut self, axis: Axis, delta: i32) -> bool {
        if !self.is_used(axis) {
            return false;
        }
        let start = self.local(axis).round() as i32;
        let value = self.clamp(axis, start.saturating_add(delta));
        let before = self.custom[slot(axis)];
        self.custom[slot(axis)] = Some(value);
        before != Some(value)
    }

    /// Back to the center. Returns true when something changed.
    pub fn reset(&mut self) -> bool {
        let before = self.custom;
        self.custom = [None, None];
        before != self.custom
    }

    /// The line that is under the point, if one is within [`GRAB_DISTANCE`]. When both lines
    /// are near (at the crossing) the nearest wins.
    pub fn hit_line(&self, x: f64, y: f64) -> Option<Axis> {
        let candidates = [
            (Axis::Y, (y - self.local(Axis::Y)).abs()),
            (Axis::X, (x - self.local(Axis::X)).abs()),
        ];
        candidates
            .into_iter()
            .filter(|&(axis, d)| d <= GRAB_DISTANCE && self.is_used(axis))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(axis, _)| axis)
    }

    /// Text of the readout of a moved line and the top-left corner for a box of `text_w` x
    /// `text_h`: beside the line, on the screen. `None` for a line at the center.
    pub fn readout(&self, axis: Axis, text_w: f64, text_h: f64) -> Option<(String, f64, f64)> {
        self.custom[slot(axis)]?;
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        let value = self.local(axis);
        let gap = 10.0;
        let (x, y) = match axis {
            Axis::Y => (24.0, value - text_h - gap),
            Axis::X => (value + gap, h - text_h - 24.0),
        };
        let x = x.clamp(0.0, (w - text_w).max(0.0));
        // A horizontal line close to the top has its text below it.
        let y = if axis == Axis::Y && y < 0.0 {
            value + gap
        } else {
            y
        };
        let y = y.clamp(0.0, (h - text_h).max(0.0));
        Some((reference_readout_text(axis, self.reference_pos(axis)), x, y))
    }
}

/// Which line takes the wheel: the one under the pointer, else the horizontal line for the
/// vertical wheel and the vertical line for the horizontal wheel. Returns the axis and the
/// delta to use, or `None` when there is no delta.
pub fn scroll_axis(hover: Option<Axis>, dx: f64, dy: f64) -> Option<(Axis, f64)> {
    let delta = |primary: f64, other: f64| if primary != 0.0 { primary } else { other };
    match hover {
        Some(Axis::Y) => Some((Axis::Y, delta(dy, dx))),
        Some(Axis::X) => Some((Axis::X, delta(dx, dy))),
        None if dy != 0.0 => Some((Axis::Y, dy)),
        None if dx != 0.0 => Some((Axis::X, dx)),
        None => None,
    }
    .filter(|&(_, d)| d != 0.0)
}

/// Layout coordinate of the center line of the reference display: half of its logical size, the
/// same rule as `--dry-run-align` uses.
pub fn reference_center(layout_size: i32) -> i32 {
    layout_size / 2
}

/// The reference center line in local window coordinates.
pub fn reference_center_local(layout_size: i32, local_size: i32) -> f64 {
    if layout_size <= 0 || local_size <= 0 {
        return f64::from(local_size) / 2.0;
    }
    f64::from(reference_center(layout_size)) * f64::from(local_size) / f64::from(layout_size)
}

/// Convert a local window coordinate to a layout coordinate. In layout mode 1 (logical) the
/// window size and the layout size are equal, so this is the identity. In layout mode 2
/// (physical) the layout is in device pixels, so the value is scaled by the size ratio. It uses
/// the sizes from DisplayConfig, never `GdkMonitor::scale_factor()`, which is an integer.
pub fn to_layout(local: i32, local_size: i32, layout_size: i32) -> i32 {
    if local_size <= 0 || layout_size <= 0 || local_size == layout_size {
        return local;
    }
    (f64::from(local) * f64::from(layout_size) / f64::from(local_size)).round() as i32
}

/// Step of a key press: 1 px, or 10 px with Shift.
pub fn step(shift: bool) -> i32 {
    if shift { STEP_SHIFT } else { STEP }
}

/// Turns scroll deltas into whole steps. A wheel notch is a delta of 1; a touchpad sends many
/// small deltas that add up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollAccum {
    rest: f64,
}

impl ScrollAccum {
    /// Add a delta. Returns the whole number of steps (positive: down or right).
    pub fn push(&mut self, delta: f64) -> i32 {
        // The remainder of an opposite direction does not count.
        if self.rest * delta < 0.0 {
            self.rest = 0.0;
        }
        self.rest += delta;
        let whole = self.rest.trunc();
        self.rest -= whole;
        whole as i32
    }
}

/// Pick the index of the monitor for a display. `monitors` is the connector (if known) and the
/// geometry of each monitor. A connector match wins (for a mirrored group any of its connectors).
/// If no monitor reports a connector, the geometry must be the same as the layout rectangle.
pub fn pick_monitor(
    monitors: &[(Option<String>, Rect)],
    connectors: &[String],
    rect: &Rect,
) -> Option<usize> {
    monitors
        .iter()
        .position(|(c, _)| c.as_ref().is_some_and(|c| connectors.contains(c)))
        .or_else(|| {
            let mut same = monitors
                .iter()
                .enumerate()
                .filter(|(_, (c, geo))| c.is_none() && geo == rect);
            match (same.next(), same.next()) {
                (Some((i, _)), None) => Some(i),
                _ => None,
            }
        })
}

// --- Texts ---------------------------------------------------------------------------------

pub fn reference_title(name: &str) -> String {
    fill(gettext("Reference · {name}"), &[("name", name)])
}

pub fn target_title(name: &str) -> String {
    fill(gettext("Align · {name}"), &[("name", name)])
}

/// Hint of the reference overlay. The line that counts depends on the relation.
pub fn reference_hint(side: Option<Side>) -> String {
    match side.map(Side::free_axis) {
        Some(Axis::Y) => gettext(
            "Drag the line, or use ↑↓ (Shift 10 px), to the height that matters most · Home to reset · Tab to switch display · Esc to cancel",
        ),
        Some(Axis::X) => gettext(
            "Drag the line, or use ←→ (Shift 10 px), to the position that matters most · Home to reset · Tab to switch display · Esc to cancel",
        ),
        None => gettext(
            "Drag a line, or use the arrow keys (Shift 10 px), to the place that matters most · Home to reset · Tab to switch display · Esc to cancel",
        ),
    }
}

pub fn target_hint(side: Option<Side>) -> String {
    match side.map(Side::free_axis) {
        Some(Axis::Y) => gettext(
            "Hover a side box · ↑↓ 1 px (Shift 10 px) · Click or Enter to apply · Tab to switch display · Esc to cancel",
        ),
        Some(Axis::X) => gettext(
            "Hover the top or bottom box · ←→ 1 px (Shift 10 px) · Click or Enter to apply · Tab to switch display · Esc to cancel",
        ),
        None => gettext(
            "Hover a box · Arrow keys 1 px (Shift 10 px) · Click or Enter to apply · Tab to switch display · Esc to cancel",
        ),
    }
}

/// Accessible description of an overlay: what it is for and how to use it.
pub fn reference_description(name: &str) -> String {
    fill(
        gettext(
            "Reference display {name}. Blue lines mark the position on this display that the other display is aligned to.",
        ),
        &[("name", name)],
    )
}

pub fn target_description(name: &str) -> String {
    fill(
        gettext(
            "Display to align {name}. Move the orange guide line to the same place as the blue line on the reference display.",
        ),
        &[("name", name)],
    )
}

/// Accessible text of the state of the target line, for example `Guide line at y = 412 px`.
pub fn line_state_text(line: Option<Line>) -> String {
    match line {
        None => gettext("No guide line yet. Use the arrow keys to start one."),
        Some(line) => fill(
            gettext("Guide line at {axis} = {value} px. Press Enter to apply."),
            &[
                ("axis", axis_name(line.axis)),
                ("value", &line.value.to_string()),
            ],
        ),
    }
}

/// Accessible text of the state of the reference lines.
pub fn reference_state_text(x: i32, y: i32) -> String {
    fill(
        gettext("Reference lines at x = {x} px and y = {y} px."),
        &[("x", &x.to_string()), ("y", &y.to_string())],
    )
}

fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "x",
        Axis::Y => "y",
    }
}

/// The readout of a moved reference line, for example `y = 612 px · Home to reset`.
pub fn reference_readout_text(axis: Axis, value: i32) -> String {
    fill(
        gettext("{axis} = {value} px · Home to reset"),
        &[("axis", axis_name(axis)), ("value", &value.to_string())],
    )
}

pub fn inactive_box_text() -> String {
    gettext("Not used for this layout")
}

/// The readout near the line, for example `y = 412 px · Click to apply`.
pub fn readout_text(axis: Axis, value: i32) -> String {
    fill(
        gettext("{axis} = {value} px · Click to apply"),
        &[("axis", axis_name(axis)), ("value", &value.to_string())],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn guide(side: Option<Side>) -> TargetGuide {
        let mut g = TargetGuide::new(side);
        g.set_size(1000, 500);
        g
    }

    #[test]
    fn box_geometry_follows_the_plan() {
        let left = edge_rect(Edge::Left, 1000.0, 500.0);
        assert_eq!((left.x, left.y, left.w, left.h), (0.0, 100.0, 60.0, 300.0));
        let right = edge_rect(Edge::Right, 1000.0, 500.0);
        assert_eq!((right.x, right.w), (940.0, 60.0));
        let top = edge_rect(Edge::Top, 1000.0, 500.0);
        assert_eq!((top.x, top.y, top.w, top.h), (250.0, 0.0, 500.0, 40.0));
        let bottom = edge_rect(Edge::Bottom, 1000.0, 500.0);
        assert_eq!((bottom.y, bottom.h), (460.0, 40.0));
    }

    #[test]
    fn hit_test_finds_boxes() {
        assert_eq!(edge_at(1000.0, 500.0, 10.0, 250.0), Some(Edge::Left));
        assert_eq!(edge_at(1000.0, 500.0, 990.0, 250.0), Some(Edge::Right));
        assert_eq!(edge_at(1000.0, 500.0, 500.0, 5.0), Some(Edge::Top));
        assert_eq!(edge_at(1000.0, 500.0, 500.0, 495.0), Some(Edge::Bottom));
        assert_eq!(edge_at(1000.0, 500.0, 500.0, 250.0), None);
        // Above the side box (it is 60 % high, centered).
        assert_eq!(edge_at(1000.0, 500.0, 10.0, 50.0), None);
        // The right edge of a box is not in it.
        assert_eq!(edge_at(1000.0, 500.0, 60.0, 250.0), None);
    }

    #[test]
    fn active_boxes_per_relation() {
        let active = |side| Edge::ALL.map(|e| edge_active(side, e));
        // Order: left, right, top, bottom.
        assert_eq!(active(Some(Side::Left)), [true, true, false, false]);
        assert_eq!(active(Some(Side::Right)), [true, true, false, false]);
        assert_eq!(active(Some(Side::Above)), [false, false, true, true]);
        assert_eq!(active(Some(Side::Below)), [false, false, true, true]);
        assert_eq!(active(None), [true; 4]);
    }

    #[test]
    fn line_follows_pointer_in_active_box_only() {
        let mut g = guide(Some(Side::Right));
        assert!(g.pointer(20.0, 200.4));
        assert_eq!(
            g.line(),
            Some(Line {
                axis: Axis::Y,
                value: 200
            })
        );
        assert_eq!(g.anchor(), Some(Edge::Left));
        // Leaving the box keeps the line.
        assert!(g.pointer(500.0, 300.0));
        assert_eq!(g.line().unwrap().value, 200);
        assert_eq!(g.hover(), None);
        // An inactive box does not move it.
        g.pointer(500.0, 10.0);
        assert_eq!(g.hover(), Some(Edge::Top));
        assert_eq!(g.line().unwrap().value, 200);
        // The right box moves it again; the readout moves to that box.
        g.pointer(990.0, 123.6);
        assert_eq!(g.line().unwrap().value, 124);
        assert_eq!(g.anchor(), Some(Edge::Right));
    }

    #[test]
    fn enter_without_motion_works_like_motion() {
        // `enter` and `motion` call the same method; an unchanged pointer reports no change.
        let mut g = guide(Some(Side::Left));
        assert!(g.pointer(30.0, 100.0));
        assert!(!g.pointer(30.0, 100.0));
    }

    #[test]
    fn vertical_line_in_top_box() {
        let mut g = guide(Some(Side::Below));
        g.pointer(400.0, 10.0);
        assert_eq!(
            g.line(),
            Some(Line {
                axis: Axis::X,
                value: 400
            })
        );
        // A side box is inactive for this relation.
        g.pointer(10.0, 250.0);
        assert_eq!(g.line().unwrap().value, 400);
    }

    #[test]
    fn nudge_moves_and_clamps() {
        let mut g = guide(Some(Side::Left));
        g.pointer(10.0, 100.0);
        assert!(g.nudge(Axis::Y, 1));
        assert_eq!(g.line().unwrap().value, 101);
        assert!(g.nudge(Axis::Y, -10));
        assert_eq!(g.line().unwrap().value, 91);
        // Other axis: ignored.
        assert!(!g.nudge(Axis::X, 1));
        assert_eq!(g.line().unwrap().value, 91);
        // Clamped to the window.
        g.nudge(Axis::Y, -1000);
        assert_eq!(g.line().unwrap().value, 0);
        assert!(!g.nudge(Axis::Y, -1));
        g.nudge(Axis::Y, 5000);
        assert_eq!(g.line().unwrap().value, 499);
    }

    #[test]
    fn keys_start_a_line_in_the_middle_on_a_used_axis() {
        let mut g = guide(Some(Side::Right));
        assert!(!g.nudge(Axis::X, 1), "x is not used for a side relation");
        assert_eq!(g.line(), None);
        assert!(g.nudge(Axis::Y, 1));
        assert_eq!(g.line().unwrap().value, 251);
        assert_eq!(g.anchor(), Some(Edge::Left));

        let mut g = guide(Some(Side::Above));
        assert!(g.nudge(Axis::X, -1));
        assert_eq!(g.line().unwrap().value, 499);
        assert_eq!(g.anchor(), Some(Edge::Top));

        // No relation: both axes work; the first one decides.
        let mut g = guide(None);
        assert!(g.nudge(Axis::X, 0));
        assert!(!g.nudge(Axis::Y, 1));
    }

    #[test]
    fn resize_keeps_the_line_inside() {
        let mut g = guide(Some(Side::Left));
        g.pointer(10.0, 390.0);
        g.set_size(1000, 300);
        assert_eq!(g.line().unwrap().value, 299);
        assert_eq!(g.size(), (1000, 300));
    }

    #[test]
    fn scroll_accumulates_small_deltas() {
        let mut a = ScrollAccum::default();
        assert_eq!(a.push(1.0), 1);
        assert_eq!(a.push(-1.0), -1);
        assert_eq!(a.push(0.4), 0);
        assert_eq!(a.push(0.4), 0);
        assert_eq!(a.push(0.4), 1);
        assert_eq!(a.push(-0.5), 0);
        assert_eq!(a.push(-0.6), -1);
        assert_eq!(a.push(3.0), 3);
    }

    #[test]
    fn step_sizes() {
        assert_eq!(step(false), 1);
        assert_eq!(step(true), 10);
    }

    #[test]
    fn snapping_is_crisp_at_fractional_scales() {
        // Scale 1: 2 px, from center - 1.
        assert_eq!(snap_line(412.0, 2.0, 1.0), (411.0, 2.0));
        // Scale 2: 4 device pixels.
        assert_eq!(snap_line(412.0, 2.0, 2.0), (411.0, 2.0));
        // Scale 1.25: 3 device pixels, edges on whole device pixels.
        for center in [0, 1, 7, 412, 863] {
            let (start, len) = snap_line(f64::from(center), 2.0, 1.25);
            let (ds, dl) = (start * 1.25, len * 1.25);
            assert!((ds - ds.round()).abs() < 1e-9, "start {ds}");
            assert!((dl - 3.0).abs() < 1e-9, "len {dl}");
            // The line stays within one device pixel of the true center.
            assert!((start + len / 2.0 - f64::from(center)).abs() <= 0.5 / 1.25 + 1e-9);
        }
        // A bad scale falls back to 1.
        assert_eq!(snap_line(10.0, 2.0, 0.0), (9.0, 2.0));
    }

    #[test]
    fn line_rect_spans_the_window() {
        let mut g = guide(Some(Side::Left));
        assert_eq!(g.line_rect(1.0, 2.0), None);
        g.pointer(10.0, 200.0);
        let h = g.line_rect(1.0, 2.0).unwrap();
        assert_eq!((h.x, h.y, h.w, h.h), (0.0, 199.0, 1000.0, 2.0));
        let mut g = guide(Some(Side::Above));
        g.pointer(300.0, 10.0);
        let v = g.line_rect(1.0, 2.0).unwrap();
        assert_eq!((v.x, v.y, v.w, v.h), (299.0, 0.0, 2.0, 500.0));
    }

    #[test]
    fn local_to_layout_conversion() {
        // Layout mode 1: the sizes are equal.
        assert_eq!(to_layout(412, 960, 960), 412);
        // Layout mode 2: layout in device pixels, window in logical pixels (scale 1.25).
        assert_eq!(to_layout(412, 960, 1200), 515);
        assert_eq!(to_layout(0, 960, 1200), 0);
        // Bad sizes: no conversion.
        assert_eq!(to_layout(5, 0, 100), 5);
        assert_eq!(to_layout(5, 100, 0), 5);
    }

    #[test]
    fn reference_center_matches_dry_run() {
        assert_eq!(reference_center(960), 480);
        assert_eq!(reference_center(1537), 768);
        assert_eq!(reference_center_local(960, 960), 480.0);
        assert_eq!(reference_center_local(1200, 960), 480.0);
        assert_eq!(reference_center_local(0, 960), 480.0);
    }

    #[test]
    fn readout_is_next_to_the_box_and_on_screen() {
        let mut g = guide(Some(Side::Right));
        g.pointer(10.0, 250.0);
        let (text, x, y) = g.readout(100.0, 20.0).unwrap();
        assert_eq!(text, "y = 250 px · Click to apply");
        assert_eq!(x, 60.0 + 16.0);
        assert!(y < 250.0);
        // Close to the top: below the line.
        g.nudge(Axis::Y, -245);
        let (_, _, y) = g.readout(100.0, 20.0).unwrap();
        assert!((5.0..=480.0).contains(&y));
        // Right box: the text ends before the box.
        g.pointer(990.0, 250.0);
        let (_, x, _) = g.readout(100.0, 20.0).unwrap();
        assert_eq!(x, 940.0 - 16.0 - 100.0);
        // No line, no readout.
        assert_eq!(guide(None).readout(1.0, 1.0), None);
    }

    #[test]
    fn readout_for_a_vertical_line() {
        let mut g = guide(Some(Side::Below));
        g.pointer(700.0, 10.0);
        let (text, x, y) = g.readout(100.0, 20.0).unwrap();
        assert_eq!(text, "x = 700 px · Click to apply");
        assert_eq!((x, y), (708.0, 40.0 + 16.0));
        g.pointer(990.0, 10.0);
        // 990 is outside the top box (250..750), so the line stays at 700.
        assert_eq!(g.line().unwrap().value, 700);
        g.pointer(500.0, 495.0);
        let (_, _, y) = g.readout(100.0, 20.0).unwrap();
        assert_eq!(y, 460.0 - 16.0 - 20.0);
    }

    #[test]
    fn monitor_matching_prefers_the_connector() {
        let monitors = vec![
            (Some("DP-1".to_owned()), r(0, 0, 100, 100)),
            (Some("DP-2".to_owned()), r(100, 0, 100, 100)),
        ];
        let rect = r(100, 0, 100, 100);
        assert_eq!(
            pick_monitor(&monitors, &["DP-1".to_owned()], &rect),
            Some(0)
        );
        // A mirrored group: any connector.
        assert_eq!(
            pick_monitor(&monitors, &["HDMI-1".to_owned(), "DP-2".to_owned()], &rect),
            Some(1)
        );
        // A connector that is not there, and no monitor without a connector.
        assert_eq!(pick_monitor(&monitors, &["X".to_owned()], &rect), None);
    }

    #[test]
    fn monitor_matching_falls_back_to_geometry() {
        let monitors = vec![
            (None, r(0, 0, 100, 100)),
            (None, r(100, 0, 100, 100)),
            (Some("DP-9".to_owned()), r(100, 0, 100, 100)),
        ];
        assert_eq!(
            pick_monitor(&monitors, &["DP-1".to_owned()], &r(100, 0, 100, 100)),
            Some(1)
        );
        assert_eq!(
            pick_monitor(&monitors, &["DP-1".to_owned()], &r(5, 0, 100, 100)),
            None
        );
        // Two identical monitors without a connector: no safe answer.
        let twins = vec![(None, r(0, 0, 10, 10)), (None, r(0, 0, 10, 10))];
        assert_eq!(
            pick_monitor(&twins, &["a".to_owned()], &r(0, 0, 10, 10)),
            None
        );
    }

    #[test]
    fn texts_are_filled() {
        assert_eq!(reference_title("Built-in"), "Reference · Built-in");
        assert_eq!(target_title("DELL"), "Align · DELL");
        assert!(reference_hint(Some(Side::Left)).contains("↑↓"));
        assert!(reference_hint(Some(Side::Above)).contains("←→"));
        assert!(reference_hint(None).contains("arrow keys"));
        assert!(reference_hint(None).contains("Esc to cancel"));
        assert!(target_hint(Some(Side::Left)).starts_with("Hover a side box"));
        assert!(target_hint(Some(Side::Below)).contains("←→"));
        assert!(target_hint(None).contains("Arrow keys"));
        assert_eq!(inactive_box_text(), "Not used for this layout");
    }

    #[test]
    fn high_contrast_lines_are_thicker() {
        assert!(line_thickness(true) > line_thickness(false));
        let mut g = guide(Some(Side::Left));
        g.pointer(10.0, 200.0);
        let thin = g.line_rect(1.0, line_thickness(false)).unwrap();
        let thick = g.line_rect(1.0, line_thickness(true)).unwrap();
        assert_eq!((thin.h, thick.h), (2.0, 4.0));
        // Both stay centered on the line.
        assert_eq!(thin.y + thin.h / 2.0, thick.y + thick.h / 2.0);
    }

    fn reference(side: Option<Side>) -> ReferenceGuide {
        // Layout 1536 x 960 (a 1920 x 1200 display at 1.25) shown in a 1536 x 960 window.
        let mut g = ReferenceGuide::new((1536, 960), side);
        g.set_size(1536, 960);
        g
    }

    #[test]
    fn reference_defaults_to_the_center() {
        let g = reference(None);
        assert_eq!((g.local(Axis::X), g.local(Axis::Y)), (768.0, 480.0));
        assert_eq!(
            (g.reference_pos(Axis::X), g.reference_pos(Axis::Y)),
            (768, 480)
        );
        assert!(!g.is_custom(Axis::X) && !g.is_custom(Axis::Y));
        assert_eq!(g.readout(Axis::Y, 100.0, 20.0), None);
    }

    #[test]
    fn reference_line_moves_and_gives_a_layout_position() {
        let mut g = reference(Some(Side::Right));
        assert!(g.set_local(Axis::Y, 612.4));
        assert_eq!(g.local(Axis::Y), 612.0);
        assert_eq!(g.reference_pos(Axis::Y), 612);
        assert!(g.is_custom(Axis::Y));
        // The same value is no change.
        assert!(!g.set_local(Axis::Y, 612.0));
        // The first key step starts at the center: one step, not a jump.
        let mut g = reference(Some(Side::Right));
        assert!(g.nudge(Axis::Y, 1));
        assert_eq!(g.reference_pos(Axis::Y), 481);
        assert!(g.nudge(Axis::Y, -10));
        assert_eq!(g.reference_pos(Axis::Y), 471);
        // Clamped to the window.
        g.nudge(Axis::Y, -5000);
        assert_eq!(g.local(Axis::Y), 0.0);
        assert!(!g.nudge(Axis::Y, -1));
        g.nudge(Axis::Y, 5000);
        assert_eq!(g.local(Axis::Y), 959.0);
    }

    #[test]
    fn reference_position_is_converted_in_physical_layout_mode() {
        // Layout in device pixels (1200 high), window in logical pixels (960).
        let mut g = ReferenceGuide::new((1920, 1200), None);
        g.set_size(1536, 960);
        assert_eq!(g.local(Axis::Y), 480.0);
        assert_eq!(g.reference_pos(Axis::Y), 600);
        g.set_local(Axis::Y, 412.0);
        assert_eq!(g.reference_pos(Axis::Y), 515);
    }

    #[test]
    fn only_the_used_axis_moves_for_a_known_relation() {
        let mut g = reference(Some(Side::Left));
        assert!(g.is_used(Axis::Y) && !g.is_used(Axis::X));
        assert!(!g.set_local(Axis::X, 100.0));
        assert!(!g.nudge(Axis::X, 5));
        assert!(!g.is_custom(Axis::X));
        let g = reference(Some(Side::Below));
        assert!(g.is_used(Axis::X) && !g.is_used(Axis::Y));
        let g = reference(None);
        assert!(g.is_used(Axis::X) && g.is_used(Axis::Y));
    }

    #[test]
    fn reference_reset_and_resize() {
        let mut g = reference(None);
        g.set_local(Axis::Y, 900.0);
        g.set_local(Axis::X, 50.0);
        g.set_size(1536, 500);
        assert_eq!(g.local(Axis::Y), 499.0);
        assert_eq!(g.local(Axis::X), 50.0);
        assert!(g.reset());
        assert!(!g.reset());
        assert_eq!(g.local(Axis::X), 768.0);
        assert_eq!(g.local(Axis::Y), 250.0);
    }

    #[test]
    fn reference_lines_are_grabbed_near_the_pointer() {
        let mut g = reference(None);
        // Lines at x = 768 and y = 480.
        assert_eq!(g.hit_line(100.0, 485.0), Some(Axis::Y));
        assert_eq!(g.hit_line(770.0, 100.0), Some(Axis::X));
        assert_eq!(g.hit_line(100.0, 100.0), None);
        assert_eq!(g.hit_line(100.0, 480.0 + GRAB_DISTANCE + 1.0), None);
        // At the crossing the nearer line wins.
        assert_eq!(g.hit_line(770.0, 490.0), Some(Axis::X));
        assert_eq!(g.hit_line(760.0, 482.0), Some(Axis::Y));
        // An unused line cannot be grabbed.
        g = reference(Some(Side::Right));
        assert_eq!(g.hit_line(770.0, 100.0), None);
        assert_eq!(g.hit_line(100.0, 480.0), Some(Axis::Y));
    }

    #[test]
    fn reference_readout_shows_only_a_moved_line() {
        let mut g = reference(None);
        g.set_local(Axis::Y, 300.0);
        let (text, x, y) = g.readout(Axis::Y, 120.0, 24.0).unwrap();
        assert_eq!(text, "y = 300 px · Home to reset");
        assert_eq!((x, y), (24.0, 300.0 - 24.0 - 10.0));
        assert_eq!(g.readout(Axis::X, 120.0, 24.0), None);
        // Near the top the text goes below the line.
        g.set_local(Axis::Y, 5.0);
        let (_, _, y) = g.readout(Axis::Y, 120.0, 24.0).unwrap();
        assert_eq!(y, 15.0);
        g.set_local(Axis::X, 1530.0);
        let (text, x, y) = g.readout(Axis::X, 120.0, 24.0).unwrap();
        assert_eq!(text, "x = 1530 px · Home to reset");
        assert_eq!((x, y), (1536.0 - 120.0, 960.0 - 24.0 - 24.0));
    }

    #[test]
    fn wheel_picks_a_line() {
        // Hovering a line: it takes the wheel, whichever direction.
        assert_eq!(scroll_axis(Some(Axis::X), 0.0, 1.0), Some((Axis::X, 1.0)));
        assert_eq!(scroll_axis(Some(Axis::Y), 2.0, 0.0), Some((Axis::Y, 2.0)));
        // Else the vertical wheel moves the horizontal line, the horizontal wheel the other.
        assert_eq!(scroll_axis(None, 0.0, -1.0), Some((Axis::Y, -1.0)));
        assert_eq!(scroll_axis(None, 1.0, 0.0), Some((Axis::X, 1.0)));
        assert_eq!(scroll_axis(None, 0.0, 0.0), None);
        assert_eq!(scroll_axis(Some(Axis::Y), 0.0, 0.0), None);
    }

    #[test]
    fn accessible_texts_are_filled() {
        assert!(reference_description("DELL").contains("DELL"));
        assert!(target_description("Built-in").contains("Built-in"));
        assert_eq!(
            line_state_text(Some(Line {
                axis: Axis::Y,
                value: 412
            })),
            "Guide line at y = 412 px. Press Enter to apply."
        );
        assert!(line_state_text(None).starts_with("No guide line"));
        assert_eq!(
            reference_state_text(768, 480),
            "Reference lines at x = 768 px and y = 480 px."
        );
    }

    #[test]
    fn boxes_report_state() {
        let mut g = guide(Some(Side::Left));
        g.pointer(10.0, 250.0);
        let boxes = g.boxes();
        assert_eq!(boxes.len(), 4);
        let left = boxes.iter().find(|b| b.edge == Edge::Left).unwrap();
        assert!(left.active && left.hovered);
        let top = boxes.iter().find(|b| b.edge == Edge::Top).unwrap();
        assert!(!top.active && !top.hovered);
        assert_eq!(g.axes().collect::<Vec<_>>(), [Axis::Y]);
        assert_eq!(guide(None).axes().collect::<Vec<_>>(), [Axis::X, Axis::Y]);
    }
}
