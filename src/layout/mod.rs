// SPDX-License-Identifier: BSD-2-Clause
//! Pure layout model, with no GTK and no D-Bus calls: sizes in layout coordinates, the relation
//! between two monitors, the alignment calculation and the local check of the Mutter rules.

// Some items are used only by the UI phases that come after this one.
#![allow(dead_code)]

mod geometry;
mod validate;

use std::fmt;

pub use geometry::{Axis, Rect, Side, adjacent, closest_side, logical_size, overlaps, relation};
pub use validate::validate;

use crate::dbus::model::{LogicalMonitor, State};

/// A logical monitor in the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub rect: Rect,
    pub primary: bool,
}

/// The layout of all logical monitors. `items[i]` belongs to `State::logical_monitors[i]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub items: Vec<Item>,
}

/// What the user measured with the guide lines, in local layout coordinates of each monitor,
/// and where the target goes. `side` is the side of the reference where the target ends up. On
/// the free axis (`Y` for left / right, `X` for above / below) the lines are `reference_pos`
/// (`ry` or `rx`) and `target_pos` (`ty` or `tx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    pub side: Side,
    pub reference_pos: i32,
    pub target_pos: i32,
}

impl Capture {
    /// The axis of the guide lines.
    pub fn axis(self) -> Axis {
        self.side.free_axis()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// No logical monitors.
    Empty,
    /// Two logical monitors cover the same area.
    Overlap { a: usize, b: usize },
    /// The monitor has no shared edge segment with the group (a gap or only a corner touch).
    NotConnected { index: usize },
    /// The smallest x or y is not 0.
    NotAtOrigin { min_x: i32, min_y: i32 },
    /// There is not exactly one primary monitor.
    Primary { count: usize },
    /// A connector is not in the state.
    UnknownMonitor(String),
    /// The monitor has no current mode, so its size is unknown.
    NoCurrentMode(String),
    /// Target and reference are the same logical monitor.
    SameMonitor(String),
    /// The new position does not fit in 32 bits.
    OutOfRange,
    /// The layout has a different number of items than the state has logical monitors.
    LayoutMismatch { expected: usize, found: usize },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "there are no monitors"),
            Self::Overlap { a, b } => write!(f, "monitors {a} and {b} overlap"),
            Self::NotConnected { index } => write!(
                f,
                "monitor {index} does not share an edge with the other monitors"
            ),
            Self::NotAtOrigin { min_x, min_y } => write!(
                f,
                "the top-left corner of the layout must be at 0,0 but is at {min_x},{min_y}"
            ),
            Self::Primary { count } => {
                write!(
                    f,
                    "there must be exactly one primary monitor, found {count}"
                )
            }
            Self::UnknownMonitor(c) => write!(f, "unknown monitor {c}"),
            Self::NoCurrentMode(c) => write!(f, "monitor {c} has no current mode"),
            Self::SameMonitor(c) => write!(f, "{c} is both the target and the reference"),
            Self::OutOfRange => write!(f, "the new position is out of range"),
            Self::LayoutMismatch { expected, found } => write!(
                f,
                "the layout has {found} monitors but the state has {expected}"
            ),
        }
    }
}

impl std::error::Error for LayoutError {}

impl Layout {
    /// The current layout of a state. Size comes from the current mode of the first monitor of
    /// each logical monitor (mirrored monitors have the same size), the scale, the transform
    /// and the layout mode.
    pub fn from_state(state: &State) -> Result<Self, LayoutError> {
        let items = state
            .logical_monitors
            .iter()
            .map(|lm| {
                let (w, h) = logical_monitor_size(state, lm)?;
                Ok(Item {
                    rect: Rect {
                        x: lm.x,
                        y: lm.y,
                        w,
                        h,
                    },
                    primary: lm.primary,
                })
            })
            .collect::<Result<Vec<_>, LayoutError>>()?;
        Ok(Self { items })
    }

    /// Shift all monitors so that min x and min y are 0.
    pub fn normalize(&mut self) {
        let (min_x, min_y) = min_position(&self.items);
        for item in &mut self.items {
            item.rect.x = item.rect.x.saturating_sub(min_x);
            item.rect.y = item.rect.y.saturating_sub(min_y);
        }
    }

    /// Check the Mutter layout rules. See [`validate()`].
    pub fn validate(&self) -> Result<(), LayoutError> {
        validate(&self.items)
    }

    /// Positions as `(x, y)` pairs, one per item.
    pub fn positions(&self) -> Vec<(i32, i32)> {
        self.items.iter().map(|i| (i.rect.x, i.rect.y)).collect()
    }
}

/// Size of one logical monitor in layout coordinates.
pub fn logical_monitor_size(state: &State, lm: &LogicalMonitor) -> Result<(i32, i32), LayoutError> {
    let connector = lm.connectors().next().ok_or(LayoutError::Empty)?;
    let mode = state
        .monitor(connector)
        .ok_or_else(|| LayoutError::UnknownMonitor(connector.to_owned()))?
        .current_mode()
        .ok_or_else(|| LayoutError::NoCurrentMode(connector.to_owned()))?;
    Ok(logical_size(
        mode.width,
        mode.height,
        lm.scale,
        lm.transform,
        state.layout_mode(),
    ))
}

/// Smallest x and y of the items (0, 0 for no items).
pub(crate) fn min_position(items: &[Item]) -> (i32, i32) {
    let min_x = items.iter().map(|i| i.rect.x).min().unwrap_or(0);
    let min_y = items.iter().map(|i| i.rect.y).min().unwrap_or(0);
    (min_x, min_y)
}

/// Position of the target before the normalization: touching the reference on `capture.side`,
/// with the guide lines on the free axis at the same place. For `Right` it is
/// `T.x' = R.x + R.w` and `T.y' = R.y + ry - ty`; `Left` has `T.x' = R.x - T.w`, `Below`
/// `T.y' = R.y + R.h` and `Above` `T.y' = R.y - T.h`, with `T.x' = R.x + rx - tx` for the last two.
pub fn target_position(
    reference: &Rect,
    target: &Rect,
    capture: Capture,
) -> Result<(i32, i32), LayoutError> {
    let free = i64::from(reference.pos(capture.axis())) + i64::from(capture.reference_pos)
        - i64::from(capture.target_pos);
    let (x, y) = match capture.side {
        Side::Right => (reference.right(), free),
        Side::Left => (i64::from(reference.x) - i64::from(target.w), free),
        Side::Below => (free, reference.bottom()),
        Side::Above => (free, i64::from(reference.y) - i64::from(target.h)),
    };
    let fit = |v: i64| i32::try_from(v).map_err(|_| LayoutError::OutOfRange);
    Ok((fit(x)?, fit(y)?))
}

/// Move the target to the wanted side of the reference so that the guide line on it meets the
/// guide line on the reference, see [`target_position()`]. All other monitors stay where they
/// are. The result is normalized (min x and y are 0) but **not** validated: call
/// [`Layout::validate`] and show its error to the user instead of applying.
///
/// `target` and `reference` are connector names. A mirrored group is found by any of its
/// connectors.
pub fn align(
    state: &State,
    target: &str,
    reference: &str,
    capture: Capture,
) -> Result<Layout, LayoutError> {
    let find = |connector: &str| {
        state
            .logical_index_of(connector)
            .ok_or_else(|| LayoutError::UnknownMonitor(connector.to_owned()))
    };
    let t = find(target)?;
    let r = find(reference)?;
    if t == r {
        return Err(LayoutError::SameMonitor(target.to_owned()));
    }
    let mut layout = Layout::from_state(state)?;
    let (x, y) = target_position(&layout.items[r].rect, &layout.items[t].rect, capture)?;
    layout.items[t].rect.x = x;
    layout.items[t].rect.y = y;
    layout.normalize();
    Ok(layout)
}

/// Relation of the target to the reference in the current layout. `None` when they are not
/// direct neighbors. See [`relation()`].
pub fn relation_in_state(
    state: &State,
    target: &str,
    reference: &str,
) -> Result<Option<Side>, LayoutError> {
    let find = |connector: &str| {
        state
            .logical_index_of(connector)
            .ok_or_else(|| LayoutError::UnknownMonitor(connector.to_owned()))
    };
    let (t, r) = (find(target)?, find(reference)?);
    let layout = Layout::from_state(state)?;
    Ok(relation(&layout.items[t].rect, &layout.items[r].rect))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::dbus::model::State;

    fn fixture(name: &str) -> State {
        let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn rects(l: &Layout) -> Vec<(i32, i32, i32, i32)> {
        l.items
            .iter()
            .map(|i| (i.rect.x, i.rect.y, i.rect.w, i.rect.h))
            .collect()
    }

    /// The worked example of section 04: DP-1 2560x1440 at 1.0 on the left, eDP-1 1920x1200 at
    /// 1.25 (1536x960) on the right at x=2560.
    fn worked_example() -> State {
        let mut s = fixture("headless-2mon");
        s.logical_monitors[1].scale = 1.25;
        s
    }

    #[test]
    fn worked_example_of_section_04() {
        let s = worked_example();
        let (t, r) = ("Meta-0", "Meta-1");
        let before = Layout::from_state(&s).unwrap();
        assert_eq!(rects(&before), [(0, 0, 2560, 1440), (2560, 0, 1536, 960)]);
        assert_eq!(relation_in_state(&s, t, r), Ok(Some(Side::Left)));
        let capture = Capture {
            side: Side::Left,
            reference_pos: 480,
            target_pos: 700,
        };
        // T.y' = 0 + 480 - 700 = -220, then normalize: dy = +220.
        let after = align(&s, t, r, capture).unwrap();
        assert_eq!(rects(&after), [(0, 0, 2560, 1440), (2560, 220, 1536, 960)]);
        assert_eq!(after.validate(), Ok(()));
    }

    #[test]
    fn align_x_axis_for_stacked_monitors() {
        let mut s = fixture("headless-2mon");
        // Meta-1 below Meta-0.
        s.logical_monitors[1].x = 0;
        s.logical_monitors[1].y = 1440;
        assert_eq!(
            relation_in_state(&s, "Meta-1", "Meta-0"),
            Ok(Some(Side::Below))
        );
        let c = Capture {
            side: Side::Below,
            reference_pos: 1000,
            target_pos: 300,
        };
        // Meta-1.x' = 0 + 1000 - 300 = 700.
        let l = align(&s, "Meta-1", "Meta-0", c).unwrap();
        assert_eq!(l.positions(), [(0, 0), (700, 1440)]);
        assert_eq!(l.validate(), Ok(()));
    }

    #[test]
    fn align_too_far_is_a_validation_error() {
        let s = worked_example();
        // Move Meta-0 down by 1000: Meta-1 spans y 0..960 and Meta-0 starts at 1000 -> gap.
        let c = Capture {
            side: Side::Left,
            reference_pos: 0,
            target_pos: -1000,
        };
        let l = align(&s, "Meta-0", "Meta-1", c).unwrap();
        assert_eq!(l.validate(), Err(LayoutError::NotConnected { index: 1 }));
    }

    /// Meta-0 is the target, Meta-1 the reference; the lines are at 480 and 700 on the
    /// free axis. Both are side by side at the start (Meta-0 left of Meta-1).
    #[test]
    fn align_to_each_side_from_side_by_side() {
        let s = worked_example();
        let positions = |side, (ref_pos, target_pos)| {
            let c = Capture {
                side,
                reference_pos: ref_pos,
                target_pos,
            };
            let l = align(&s, "Meta-0", "Meta-1", c).unwrap();
            assert_eq!(l.validate(), Ok(()), "{side:?}");
            let (t, r) = (l.items[0].rect, l.items[1].rect);
            assert_eq!(relation(&t, &r), Some(side));
            l.positions()
        };
        assert_eq!(positions(Side::Left, (480, 700)), [(0, 0), (2560, 220)]);
        // T = (4096, -220), R = (2560, 0): everything moves by (-2560, +220).
        assert_eq!(positions(Side::Right, (480, 700)), [(1536, 0), (0, 220)]);
        // T = (2560 + 768 - 1000, -1440).
        assert_eq!(positions(Side::Above, (768, 1000)), [(0, 0), (232, 1440)]);
        assert_eq!(positions(Side::Below, (768, 1000)), [(0, 960), (232, 0)]);
    }

    #[test]
    fn align_a_target_that_is_not_a_neighbor() {
        // DP-7 (1920 wide) is not next to eDP-1: DP-9 is between them. Put it right of eDP-1.
        let s = fixture("thinkpad-dock");
        let c = Capture {
            side: Side::Right,
            reference_pos: 600,
            target_pos: 0,
        };
        assert_eq!(relation_in_state(&s, "DP-7", "eDP-1"), Ok(None));
        let l = align(&s, "DP-7", "eDP-1", c).unwrap();
        // DP-7 goes to (6400, 1307); DP-9 at x = 1920 is the leftmost.
        assert_eq!(l.positions(), [(2560, 707), (0, 0), (4480, 1307)]);
        assert_eq!(l.validate(), Ok(()));
    }

    #[test]
    fn moving_the_middle_display_disconnects_the_last_one() {
        let s = fixture("headless-3mon-scaled");
        let c = Capture {
            side: Side::Above,
            reference_pos: 0,
            target_pos: 0,
        };
        // Meta-1 goes above Meta-0: Meta-2 is not next to anything any more.
        let l = align(&s, "Meta-1", "Meta-0", c).unwrap();
        assert_eq!(l.validate(), Err(LayoutError::NotConnected { index: 2 }));
    }

    #[test]
    fn moving_onto_a_third_display_overlaps_it() {
        let s = fixture("headless-3mon-scaled");
        let c = Capture {
            side: Side::Left,
            reference_pos: 0,
            target_pos: 0,
        };
        // Meta-0 (2560 wide) left of Meta-2 (x = 4480) is at x = 1920, on top of Meta-1.
        let l = align(&s, "Meta-0", "Meta-2", c).unwrap();
        assert_eq!(l.validate(), Err(LayoutError::Overlap { a: 0, b: 1 }));
    }

    #[test]
    fn target_position_checks_both_axes() {
        let reference = Rect {
            x: i32::MAX - 5,
            y: 0,
            w: 10,
            h: 10,
        };
        let target = Rect {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        };
        let capture = |side| Capture {
            side,
            reference_pos: 0,
            target_pos: 0,
        };
        // The contact axis does not fit.
        assert_eq!(
            target_position(&reference, &target, capture(Side::Right)),
            Err(LayoutError::OutOfRange)
        );
        assert_eq!(
            target_position(&reference, &target, capture(Side::Left)),
            Ok((i32::MAX - 9, 0))
        );
        assert_eq!(
            target_position(&reference, &target, capture(Side::Below)),
            Ok((i32::MAX - 5, 10))
        );
        assert_eq!(
            target_position(&reference, &target, capture(Side::Above)),
            Ok((i32::MAX - 5, -4))
        );
    }

    #[test]
    fn align_errors() {
        let s = fixture("headless-2mon");
        let c = Capture {
            side: Side::Left,
            reference_pos: 0,
            target_pos: 0,
        };
        assert_eq!(
            align(&s, "nope", "Meta-1", c),
            Err(LayoutError::UnknownMonitor("nope".into()))
        );
        assert_eq!(
            align(&s, "Meta-0", "nope", c),
            Err(LayoutError::UnknownMonitor("nope".into()))
        );
        assert_eq!(
            align(&s, "Meta-0", "Meta-0", c),
            Err(LayoutError::SameMonitor("Meta-0".into()))
        );
        let big = Capture {
            side: Side::Left,
            reference_pos: i32::MAX,
            target_pos: i32::MIN,
        };
        assert_eq!(
            align(&s, "Meta-0", "Meta-1", big),
            Err(LayoutError::OutOfRange)
        );
        assert_eq!(
            relation_in_state(&s, "x", "Meta-1"),
            Err(LayoutError::UnknownMonitor("x".into()))
        );
    }

    #[test]
    fn align_with_zero_offset_changes_nothing() {
        let s = fixture("headless-3mon-scaled");
        let c = Capture {
            side: Side::Left,
            reference_pos: 100,
            target_pos: 100,
        };
        let l = align(&s, "Meta-1", "Meta-2", c).unwrap();
        assert_eq!(l, Layout::from_state(&s).unwrap());
    }

    #[test]
    fn align_on_the_thinkpad_dock_normalizes() {
        // eDP-1 (1920x1200 at 4480,707) aligned to DP-9 (2560x1440 at 1920,0): equal height.
        // Make the line at y=1000 on DP-9 meet y=0 on eDP-1: eDP-1.y' = 0 + 1000 - 0 = 1000.
        let s = fixture("thinkpad-dock");
        let c = Capture {
            side: Side::Right,
            reference_pos: 1000,
            target_pos: 0,
        };
        let l = align(&s, "eDP-1", "DP-9", c).unwrap();
        // eDP-1 moves to y=1000; min y stays 0 (DP-9).
        assert_eq!(l.positions(), [(4480, 1000), (1920, 0), (0, 645)]);
        assert_eq!(l.validate(), Ok(()));
        // DP-9.y' = 645 + 0 + 700 = 1345; DP-7 (y=645) is the top, so all shift up by 645.
        let c = Capture {
            side: Side::Right,
            reference_pos: 0,
            target_pos: -700,
        };
        let l = align(&s, "DP-9", "DP-7", c).unwrap();
        assert_eq!(l.positions(), [(4480, 62), (1920, 700), (0, 0)]);
    }

    #[test]
    fn thinkpad_fixture_layout_is_valid() {
        for name in ["headless-2mon", "headless-3mon-scaled", "thinkpad-dock"] {
            let l = Layout::from_state(&fixture(name)).unwrap();
            assert_eq!(l.validate(), Ok(()), "{name}");
        }
        let l = Layout::from_state(&fixture("headless-3mon-scaled")).unwrap();
        assert_eq!(rects(&l)[2], (4480, 0, 1536, 864));
    }

    #[test]
    fn rotated_monitor_swaps_size() {
        let mut s = fixture("headless-2mon");
        s.logical_monitors[1].transform = 1;
        let l = Layout::from_state(&s).unwrap();
        assert_eq!(rects(&l)[1], (2560, 0, 1200, 1920));
    }

    #[test]
    fn physical_layout_mode_ignores_scale() {
        let mut s = worked_example();
        s.properties.insert("layout-mode".into(), 2.into());
        let l = Layout::from_state(&s).unwrap();
        assert_eq!(rects(&l)[1], (2560, 0, 1920, 1200));
    }

    #[test]
    fn mirrored_group_is_one_item() {
        let mut s = fixture("headless-2mon");
        let second = s.logical_monitors.pop().unwrap();
        s.logical_monitors[0].monitors.extend(second.monitors);
        let l = Layout::from_state(&s).unwrap();
        assert_eq!(l.items.len(), 1);
        assert_eq!(s.logical_index_of("Meta-1"), Some(0));
    }

    #[test]
    fn from_state_errors() {
        let mut s = fixture("headless-2mon");
        s.logical_monitors[0].monitors.clear();
        assert_eq!(Layout::from_state(&s), Err(LayoutError::Empty));
        let mut s = fixture("headless-2mon");
        s.monitors.remove(0);
        assert_eq!(
            Layout::from_state(&s),
            Err(LayoutError::UnknownMonitor("Meta-0".into()))
        );
    }

    #[test]
    fn error_messages() {
        for e in [
            LayoutError::UnknownMonitor("a".into()),
            LayoutError::NoCurrentMode("a".into()),
            LayoutError::SameMonitor("a".into()),
            LayoutError::OutOfRange,
            LayoutError::LayoutMismatch {
                expected: 1,
                found: 2,
            },
        ] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[test]
    fn round_trip_state_to_apply_args_is_the_same_layout() {
        for name in ["headless-2mon", "headless-3mon-scaled", "thinkpad-dock"] {
            let s = fixture(name);
            let layout = Layout::from_state(&s).unwrap();
            let args = s.apply_args(&layout).unwrap();
            assert_eq!(args.len(), s.logical_monitors.len());
            for (a, lm) in args.iter().zip(&s.logical_monitors) {
                assert_eq!(
                    (a.0, a.1, a.2, a.3, a.4),
                    (lm.x, lm.y, lm.scale, lm.transform, lm.primary)
                );
                let connectors: Vec<_> = a.5.iter().map(|m| m.0.as_str()).collect();
                assert_eq!(connectors, lm.connectors().collect::<Vec<_>>());
                for (m, spec) in a.5.iter().zip(&lm.monitors) {
                    let mode = s.monitor(&spec.connector).unwrap().current_mode().unwrap();
                    assert_eq!(m.1, mode.id);
                }
            }
            // And the layout read back from the args equals the layout.
            let mut back = s.clone();
            for (lm, a) in back.logical_monitors.iter_mut().zip(&args) {
                (lm.x, lm.y) = (a.0, a.1);
            }
            assert_eq!(Layout::from_state(&back).unwrap(), layout);
        }
    }

    // ---- property tests ----

    fn arb_items() -> impl Strategy<Value = Vec<Item>> {
        // A small grid makes touching, overlapping and gaps all common.
        prop::collection::vec(
            (-4..12i32, -4..12i32, 1..7i32, 1..7i32, any::<bool>()),
            1..6,
        )
        .prop_map(|v| {
            v.into_iter()
                .map(|(x, y, w, h, primary)| Item {
                    rect: Rect { x, y, w, h },
                    primary,
                })
                .collect()
        })
    }

    /// Cells (unit squares) covered by an item.
    fn cells(r: &Rect) -> Vec<(i32, i32)> {
        (r.x..r.x + r.w)
            .flat_map(|x| (r.y..r.y + r.h).map(move |y| (x, y)))
            .collect()
    }

    /// Independent oracle on unit cells: overlap = a shared cell; contact = two cells that
    /// share an edge (neighbors in x or y).
    fn oracle(items: &[Item]) -> (bool, bool) {
        let sets: Vec<std::collections::HashSet<(i32, i32)>> = items
            .iter()
            .map(|i| cells(&i.rect).into_iter().collect())
            .collect();
        let mut overlap = false;
        for i in 0..sets.len() {
            for j in i + 1..sets.len() {
                overlap |= sets[i].intersection(&sets[j]).next().is_some();
            }
        }
        let touches = |a: &std::collections::HashSet<(i32, i32)>,
                       b: &std::collections::HashSet<(i32, i32)>| {
            a.iter().any(|&(x, y)| {
                [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| b.contains(&(x + dx, y + dy)))
            })
        };
        let mut comp = vec![0usize];
        let mut seen = vec![false; sets.len()];
        seen[0] = true;
        while let Some(i) = comp.pop() {
            for j in 0..sets.len() {
                if !seen[j] && touches(&sets[i], &sets[j]) {
                    seen[j] = true;
                    comp.push(j);
                }
            }
        }
        (overlap, seen.iter().all(|s| *s))
    }

    proptest! {
        /// normalize + validate never accepts an overlap or a disconnected layout, and it
        /// accepts every layout that has none of the problems.
        #[test]
        fn normalize_then_validate_matches_the_oracle(items in arb_items()) {
            let mut layout = Layout { items };
            layout.normalize();
            let (overlap, connected) = oracle(&layout.items);
            let primaries = layout.items.iter().filter(|i| i.primary).count();
            let result = layout.validate();
            if result.is_ok() {
                prop_assert!(!overlap);
                prop_assert!(connected);
                prop_assert_eq!(primaries, 1);
            }
            if !overlap && connected && primaries == 1 {
                prop_assert_eq!(result.clone(), Ok(()));
            }
            if overlap {
                let is_overlap = matches!(result, Err(LayoutError::Overlap { .. }));
                prop_assert!(is_overlap);
            } else if !connected {
                let is_not_connected = matches!(result, Err(LayoutError::NotConnected { .. }));
                prop_assert!(is_not_connected);
            }
            // After normalize the origin rule holds.
            prop_assert_eq!(min_position(&layout.items), (0, 0));
        }

        #[test]
        fn normalize_is_idempotent_and_keeps_relative_positions(items in arb_items()) {
            let mut once = Layout { items: items.clone() };
            once.normalize();
            let mut twice = once.clone();
            twice.normalize();
            prop_assert_eq!(&once, &twice);
            let dx = items[0].rect.x - once.items[0].rect.x;
            let dy = items[0].rect.y - once.items[0].rect.y;
            for (a, b) in items.iter().zip(&once.items) {
                prop_assert_eq!((a.rect.x - b.rect.x, a.rect.y - b.rect.y), (dx, dy));
                prop_assert_eq!((a.rect.w, a.rect.h, a.primary), (b.rect.w, b.rect.h, b.primary));
            }
        }

        /// An aligned layout that validates has the guide lines at the same global position.
        #[test]
        fn align_puts_the_lines_at_the_same_position(
            ry in 0..960i32, ty in 0..1440i32,
        ) {
            let s = worked_example();
            let c = Capture { side: Side::Left, reference_pos: ry, target_pos: ty };
            let l = align(&s, "Meta-0", "Meta-1", c).unwrap();
            // Global y of the line on each monitor is equal (after the common shift).
            prop_assert_eq!(l.items[0].rect.y + ty, l.items[1].rect.y + ry);
        }

        /// For every side and any lines inside the windows, the target touches the reference
        /// on that side and the lines meet.
        #[test]
        fn align_touches_the_reference_on_the_wanted_side(
            side in prop::sample::select(vec![Side::Left, Side::Right, Side::Above, Side::Below]),
            a in 0..100_000i32, b in 0..100_000i32,
        ) {
            let s = worked_example();
            let (t, r) = (Rect { x: 0, y: 0, w: 2560, h: 1440 }, Rect { x: 2560, y: 0, w: 1536, h: 960 });
            let axis = side.free_axis();
            let (reference_pos, target_pos) = match axis {
                Axis::X => (a % r.w, b % t.w),
                Axis::Y => (a % r.h, b % t.h),
            };
            let c = Capture { side, reference_pos, target_pos };
            let l = align(&s, "Meta-0", "Meta-1", c).unwrap();
            let (lt, lr) = (l.items[0].rect, l.items[1].rect);
            prop_assert_eq!(relation(&lt, &lr), Some(side));
            prop_assert_eq!(lt.pos(axis) + target_pos, lr.pos(axis) + reference_pos);
            prop_assert_eq!(l.validate(), Ok(()));
        }
    }
}
