// SPDX-License-Identifier: BSD-2-Clause
//! The apply flow behind a captured guide line, with no GTK.
//!
//! Pipeline: [`align()`] (which normalizes) -> [`Layout::validate`] -> read the state again ->
//! compare the layout with the one at the start -> verify (`ApplyMonitorsConfig` method 0) ->
//! apply (method 2, persistent). GNOME Shell then shows its own "Keep these display settings?"
//! dialog, which is the safety net: this app has no confirm dialog.
//!
//! [`undo()`] re-applies the layout from before the change, with the same checks. [`LastChange`]
//! remembers what was applied and tells later if it was kept or reverted by the Shell.

use tracing::{debug, info, warn};
use zbus::fdo;

use crate::dbus::display_config::{DisplayConfigProxy, Method, read_state};
use crate::dbus::{LogicalMonitor, State};
use crate::layout::{Axis, Capture, Layout, LayoutError, align, target_position};
use crate::viewmodel::{WindowModel, fill};
use gettextrs::gettext;

/// What went wrong in the flow. [`ApplyError::message`] is the text for the user (Mockup E).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// A display would not touch the others any more (local check or Mutter).
    NotAdjacent { display: String },
    /// Two displays would overlap (local check only: Mutter has no separate message).
    Overlap { a: String, b: String },
    /// The layout does not start at 0,0.
    Origin,
    /// The layout has no or more than one primary display.
    Primary,
    /// `ApplyMonitorsConfigAllowed` is false or Mutter answered AccessDenied.
    Locked,
    /// The layout is not the one that the alignment started with, or the serial is stale.
    DisplaysChanged,
    /// Mutter refused the layout. Holds the raw text.
    Rejected(String),
    /// Anything else (no connection, unexpected state). Holds the raw text.
    Failed(String),
}

/// The text of the "displays changed" message. It is also used when the session is cancelled.
pub fn displays_changed_text() -> String {
    gettext("Displays changed. A display was connected or removed. The alignment was cancelled.")
}

impl ApplyError {
    /// Text for the user.
    pub fn message(&self) -> String {
        match self {
            Self::NotAdjacent { display } => fill(
                gettext(
                    "Cannot align. With this offset, {display} would no longer touch the other displays. Move it closer in Settings first, or pick a smaller offset or another side.",
                ),
                &[("display", display)],
            ),
            Self::Overlap { a, b } => fill(
                gettext(
                    "Cannot align. With this offset, {a} would overlap {b}. Pick a different offset or another side.",
                ),
                &[("a", a), ("b", b)],
            ),
            Self::Origin => gettext(
                "Cannot align. The new layout does not start at the top-left corner. Nothing was changed.",
            ),
            Self::Primary => gettext(
                "Cannot align. The layout needs exactly one primary display. Nothing was changed.",
            ),
            Self::Locked => WindowModel::locked_text(),
            Self::DisplaysChanged => displays_changed_text(),
            Self::Rejected(error) => fill(
                gettext(
                    "The display service did not accept the new layout: {error}. Nothing was changed.",
                ),
                &[("error", error)],
            ),
            Self::Failed(error) => fill(
                gettext("Could not change the layout: {error}"),
                &[("error", error)],
            ),
        }
    }

    /// Map a local validation error. `names[i]` is the name of logical monitor `i`.
    pub fn from_layout(error: &LayoutError, names: &[String]) -> Self {
        let name = |i: usize| names.get(i).cloned().unwrap_or_else(|| format!("#{i}"));
        match error {
            LayoutError::NotConnected { index } => Self::NotAdjacent {
                display: name(*index),
            },
            LayoutError::Overlap { a, b } => Self::Overlap {
                a: name(*a),
                b: name(*b),
            },
            LayoutError::NotAtOrigin { .. } => Self::Origin,
            LayoutError::Primary { .. } => Self::Primary,
            other => Self::Failed(other.to_string()),
        }
    }

    /// Map an error of the D-Bus call. `display` is the display that moves.
    pub fn from_dbus(error: &zbus::Error, display: &str) -> Self {
        let (name, text) = match error {
            zbus::Error::MethodError(name, description, _) => (
                name.as_str().to_owned(),
                description.clone().unwrap_or_default(),
            ),
            zbus::Error::FDO(inner) => match &**inner {
                fdo::Error::InvalidArgs(t) => {
                    ("org.freedesktop.DBus.Error.InvalidArgs".into(), t.clone())
                }
                fdo::Error::AccessDenied(t) => {
                    ("org.freedesktop.DBus.Error.AccessDenied".into(), t.clone())
                }
                other => (String::new(), other.to_string()),
            },
            other => (String::new(), other.to_string()),
        };
        let lower = text.to_lowercase();
        match name.rsplit('.').next().unwrap_or_default() {
            "AccessDenied" if lower.contains("stale") => Self::DisplaysChanged,
            "AccessDenied" => Self::Locked,
            "InvalidArgs" if lower.contains("not adjacent") => Self::NotAdjacent {
                display: display.to_owned(),
            },
            "InvalidArgs"
                if lower.contains("offset") || lower.contains("logical monitor position") =>
            {
                Self::Origin
            }
            "InvalidArgs" if lower.contains("primary") => Self::Primary,
            "InvalidArgs" => Self::Rejected(text),
            _ => Self::Failed(error.to_string()),
        }
    }
}

/// Name of each logical monitor, in the order of the state.
fn names_of(state: &State) -> Vec<String> {
    state
        .logical_monitors
        .iter()
        .map(|lm| {
            lm.connectors()
                .map(|c| state.monitor(c).map_or(c, |m| m.display_name()))
                .collect::<Vec<_>>()
                .join(" + ")
        })
        .collect()
}

/// One logical monitor as it matters for "is it the same layout".
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    connectors: Vec<String>,
    modes: Vec<String>,
    x: i32,
    y: i32,
    scale: f64,
    transform: u32,
    primary: bool,
}

/// The layout of a state: positions, modes, scales, transforms and primary of all logical
/// monitors. It has no serial: Mutter changes the serial only on hotplug, not when the layout
/// changes, so the serial alone says nothing about the layout. Order does not matter.
#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint(Vec<Entry>);

impl Fingerprint {
    pub fn of(state: &State) -> Self {
        let entry = |lm: &LogicalMonitor| {
            let mut pairs: Vec<(String, String)> = lm
                .connectors()
                .map(|c| {
                    let mode = state
                        .monitor(c)
                        .and_then(|m| m.current_mode())
                        .map(|m| m.id.clone())
                        .unwrap_or_default();
                    (c.to_owned(), mode)
                })
                .collect();
            pairs.sort();
            Entry {
                connectors: pairs.iter().map(|p| p.0.clone()).collect(),
                modes: pairs.into_iter().map(|p| p.1).collect(),
                x: lm.x,
                y: lm.y,
                scale: lm.scale,
                transform: lm.transform,
                primary: lm.primary,
            }
        };
        let mut entries: Vec<Entry> = state.logical_monitors.iter().map(entry).collect();
        entries.sort_by(|a, b| a.connectors.cmp(&b.connectors));
        Self(entries)
    }

    /// Position of the logical monitor that has exactly these connectors.
    fn position_of(&self, lm: &LogicalMonitor) -> Option<(i32, i32)> {
        let mut connectors: Vec<String> = lm.connectors().map(str::to_owned).collect();
        connectors.sort();
        self.0
            .iter()
            .find(|e| e.connectors == connectors)
            .map(|e| (e.x, e.y))
    }
}

/// True when both states have the same layout, whatever their serials.
pub fn same_layout(a: &State, b: &State) -> bool {
    Fingerprint::of(a) == Fingerprint::of(b)
}

/// What a [`LastChange`] is now, compared with the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeStatus {
    /// The applied layout is active. Undo is possible.
    Applied,
    /// The layout from before is active again: the Shell revert (button or timeout).
    Reverted,
    /// Something else: a hotplug or another change. The record is no longer true.
    Changed,
}

/// A change that was applied, with what is needed to show it and to undo it.
#[derive(Debug, Clone, PartialEq)]
pub struct LastChange {
    /// Name of the display that moved.
    pub target: String,
    /// The free axis of the capture: the one that is shown when no position changed.
    pub axis: Axis,
    /// Position `(x, y)` of the target before and after, before normalization.
    pub old: (i32, i32),
    pub new: (i32, i32),
    /// How far the other displays moved in the normalization, `(x, y)`: positive is right or
    /// down, negative is left or up. `new + shift` is the final position of the target.
    pub shift: (i32, i32),
    before: Fingerprint,
    applied: Fingerprint,
}

/// Minus sign, as in the mockup.
fn signed(n: i32) -> String {
    if n < 0 {
        format!("\u{2212}{}", n.unsigned_abs())
    } else {
        n.to_string()
    }
}

impl LastChange {
    /// "DP-2: y 0 → −212 (normalized: the other displays moved down 212 px)". Both axes:
    /// "DP-2: x 0 → 4096, y 0 → 220 (normalized: the other displays moved left 2560 px and
    /// down 220 px)".
    pub fn summary(&self) -> String {
        let part = |axis: &str, old: i32, new: i32| {
            fill(
                gettext("{axis} {old} \u{2192} {new}"),
                &[("axis", axis), ("old", &signed(old)), ("new", &signed(new))],
            )
        };
        let mut parts: Vec<String> = [("x", self.old.0, self.new.0), ("y", self.old.1, self.new.1)]
            .into_iter()
            .filter(|(_, old, new)| old != new)
            .map(|(axis, old, new)| part(axis, old, new))
            .collect();
        if parts.is_empty() {
            let (axis, old, new) = match self.axis {
                Axis::X => ("x", self.old.0, self.new.0),
                Axis::Y => ("y", self.old.1, self.new.1),
            };
            parts.push(part(axis, old, new));
        }
        let base = fill(
            gettext("{display}: {changes}"),
            &[("display", &self.target), ("changes", &parts.join(", "))],
        );
        let n = |v: i32| v.unsigned_abs().to_string();
        let moves: Vec<String> = [
            (
                self.shift.0,
                gettext("right {n} px"),
                gettext("left {n} px"),
            ),
            (self.shift.1, gettext("down {n} px"), gettext("up {n} px")),
        ]
        .into_iter()
        .filter(|(v, _, _)| *v != 0)
        .map(|(v, positive, negative)| {
            fill(if v > 0 { positive } else { negative }, &[("n", &n(v))])
        })
        .collect();
        let moved = match moves.as_slice() {
            [] => return base,
            [one] => one.clone(),
            [x, y, ..] => fill(gettext("{x} and {y}"), &[("x", x), ("y", y)]),
        };
        let note = fill(
            gettext("normalized: the other displays moved {moved}"),
            &[("moved", &moved)],
        );
        format!("{base} ({note})")
    }

    /// Text of the result row for a status. `None` when the row must go.
    pub fn row_text(&self, status: ChangeStatus) -> Option<String> {
        match status {
            ChangeStatus::Applied => Some(self.summary()),
            ChangeStatus::Reverted => Some(fill(
                gettext("Change was reverted. The layout is as before. ({change})"),
                &[("change", &self.summary())],
            )),
            ChangeStatus::Changed => None,
        }
    }

    pub fn status(&self, state: &State) -> ChangeStatus {
        let now = Fingerprint::of(state);
        if now == self.applied {
            ChangeStatus::Applied
        } else if now == self.before {
            ChangeStatus::Reverted
        } else {
            ChangeStatus::Changed
        }
    }
}

struct Plan {
    after: Layout,
    old: (i32, i32),
    new: (i32, i32),
    shift: (i32, i32),
}

/// The local part: align, normalize and validate. No D-Bus.
fn plan(
    state: &State,
    target: &str,
    reference: &str,
    capture: Capture,
) -> Result<Plan, ApplyError> {
    let failed = |e: LayoutError| ApplyError::Failed(e.to_string());
    let before = Layout::from_state(state).map_err(failed)?;
    let after = align(state, target, reference, capture).map_err(failed)?;
    after
        .validate()
        .map_err(|e| ApplyError::from_layout(&e, &names_of(state)))?;
    let index = |c: &str| {
        state
            .logical_index_of(c)
            .ok_or_else(|| ApplyError::Failed(format!("unknown display {c}")))
    };
    let (t, r) = (index(target)?, index(reference)?);
    let raw =
        target_position(&before.items[r].rect, &before.items[t].rect, capture).map_err(failed)?;
    let normalized = after.items[t].rect;
    let shift = |normalized: i32, raw: i32| {
        i32::try_from(i64::from(normalized) - i64::from(raw)).unwrap_or(i32::MAX)
    };
    let old = before.items[t].rect;
    Ok(Plan {
        old: (old.x, old.y),
        new: raw,
        shift: (shift(normalized.x, raw.0), shift(normalized.y, raw.1)),
        after,
    })
}

/// Send one `ApplyMonitorsConfig` call. Raw D-Bus errors go to the log.
async fn send(
    proxy: &DisplayConfigProxy<'_>,
    state: &State,
    layout: &Layout,
    method: Method,
    display: &str,
) -> Result<(), ApplyError> {
    let args = state
        .apply_args(layout)
        .map_err(|e| ApplyError::Failed(e.to_string()))?;
    debug!(?method, serial = state.serial, "ApplyMonitorsConfig");
    proxy.apply(state.serial, method, args).await.map_err(|e| {
        warn!(?method, error = %e, raw = ?e, "ApplyMonitorsConfig failed");
        ApplyError::from_dbus(&e, display)
    })
}

/// Read the state again just before an apply and check that it can be used.
async fn fresh_state(
    proxy: &DisplayConfigProxy<'_>,
    expected: &Fingerprint,
) -> Result<State, ApplyError> {
    let fresh = read_state(proxy).await.map_err(|e| {
        warn!(error = %e, raw = ?e, "GetCurrentState failed");
        ApplyError::Failed(e.to_string())
    })?;
    if &Fingerprint::of(&fresh) != expected {
        info!("the layout changed since the start: nothing is applied");
        return Err(ApplyError::DisplaysChanged);
    }
    if fresh.apply_monitors_config_allowed == Some(false) {
        return Err(ApplyError::Locked);
    }
    Ok(fresh)
}

/// Align `target` to `reference` with the captured guide line and apply the result.
///
/// `start` is the state that the session read when it started. When the layout of the state
/// that is read just before the apply is different (a display was connected, removed or moved),
/// nothing is applied.
pub async fn align_and_apply(
    proxy: &DisplayConfigProxy<'_>,
    start: &State,
    target: &str,
    reference: &str,
    capture: Capture,
) -> Result<LastChange, ApplyError> {
    let local = plan(start, target, reference, capture)?;
    let fresh = fresh_state(proxy, &Fingerprint::of(start)).await?;
    // The same calculation on the fresh state: its serial and monitor order are the ones that
    // Mutter checks.
    let local = if fresh == *start {
        local
    } else {
        plan(&fresh, target, reference, capture)?
    };
    let name = names_of(&fresh)
        .get(fresh.logical_index_of(target).unwrap_or(usize::MAX))
        .cloned()
        .unwrap_or_else(|| target.to_owned());

    send(proxy, &fresh, &local.after, Method::Verify, &name).await?;
    send(proxy, &fresh, &local.after, Method::Persistent, &name).await?;
    info!(target = name, "layout applied (persistent)");

    let mut applied = fresh.clone();
    for (lm, item) in applied.logical_monitors.iter_mut().zip(&local.after.items) {
        (lm.x, lm.y) = (item.rect.x, item.rect.y);
    }
    Ok(LastChange {
        target: name,
        axis: capture.axis(),
        old: local.old,
        new: local.new,
        shift: local.shift,
        before: Fingerprint::of(&fresh),
        applied: Fingerprint::of(&applied),
    })
}

/// Put the displays back where they were before `change`. It works only while the applied
/// layout is active: after a hotplug or a revert it gives [`ApplyError::DisplaysChanged`].
pub async fn undo(proxy: &DisplayConfigProxy<'_>, change: &LastChange) -> Result<(), ApplyError> {
    let fresh = fresh_state(proxy, &change.applied).await?;
    let mut layout = Layout::from_state(&fresh).map_err(|e| ApplyError::Failed(e.to_string()))?;
    for (item, lm) in layout.items.iter_mut().zip(&fresh.logical_monitors) {
        let (x, y) = change
            .before
            .position_of(lm)
            .ok_or(ApplyError::DisplaysChanged)?;
        item.rect.x = x;
        item.rect.y = y;
    }
    layout
        .validate()
        .map_err(|e| ApplyError::from_layout(&e, &names_of(&fresh)))?;
    send(proxy, &fresh, &layout, Method::Verify, &change.target).await?;
    send(proxy, &fresh, &layout, Method::Persistent, &change.target).await?;
    info!(
        target = change.target,
        "previous layout restored (persistent)"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(old: (i32, i32), new: (i32, i32), shift: (i32, i32), axis: Axis) -> LastChange {
        let empty = Fingerprint(Vec::new());
        LastChange {
            target: "DP-2".into(),
            axis,
            old,
            new,
            shift,
            before: empty.clone(),
            applied: empty,
        }
    }

    #[test]
    fn summary_of_one_axis_is_as_before() {
        let c = change((0, 0), (0, -212), (0, 212), Axis::Y);
        assert_eq!(
            c.summary(),
            "DP-2: y 0 \u{2192} \u{2212}212 (normalized: the other displays moved down 212 px)"
        );
        let c = change((10, 0), (30, 0), (5, 0), Axis::X);
        assert_eq!(
            c.summary(),
            "DP-2: x 10 \u{2192} 30 (normalized: the other displays moved right 5 px)"
        );
        assert_eq!(
            change((0, 5), (0, 220), (0, 0), Axis::Y).summary(),
            "DP-2: y 5 \u{2192} 220"
        );
    }

    #[test]
    fn summary_of_both_axes() {
        let c = change((0, 0), (4096, 220), (0, 0), Axis::Y);
        assert_eq!(c.summary(), "DP-2: x 0 \u{2192} 4096, y 0 \u{2192} 220");
        let c = change((0, 0), (4096, -220), (-2560, 220), Axis::Y);
        assert_eq!(
            c.summary(),
            "DP-2: x 0 \u{2192} 4096, y 0 \u{2192} \u{2212}220 (normalized: the other displays moved left 2560 px and down 220 px)"
        );
    }

    #[test]
    fn summary_with_a_negative_shift() {
        let c = change((0, 0), (4096, 0), (-2560, 0), Axis::Y);
        assert_eq!(
            c.summary(),
            "DP-2: x 0 \u{2192} 4096 (normalized: the other displays moved left 2560 px)"
        );
        let c = change((0, 700), (0, 0), (0, -700), Axis::X);
        assert_eq!(
            c.summary(),
            "DP-2: y 700 \u{2192} 0 (normalized: the other displays moved up 700 px)"
        );
    }

    #[test]
    fn summary_without_a_change_shows_the_free_axis() {
        assert_eq!(
            change((7, 9), (7, 9), (0, 0), Axis::X).summary(),
            "DP-2: x 7 \u{2192} 7"
        );
        assert_eq!(
            change((7, 9), (7, 9), (0, 0), Axis::Y).summary(),
            "DP-2: y 9 \u{2192} 9"
        );
    }
}
