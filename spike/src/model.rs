// SPDX-License-Identifier: BSD-2-Clause
//! Typed model of the Mutter DisplayConfig state, plus pure layout validation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub type Props = BTreeMap<String, serde_json::Value>;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MonitorSpec {
    pub connector: String,
    pub vendor: String,
    pub product: String,
    pub serial: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mode {
    pub id: String,
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    pub preferred_scale: f64,
    pub supported_scales: Vec<f64>,
    pub is_current: bool,
    pub is_preferred: bool,
    pub properties: Props,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    #[serde(flatten)]
    pub spec: MonitorSpec,
    pub modes: Vec<Mode>,
    pub properties: Props,
}

impl Monitor {
    pub fn current_mode(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.is_current)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogicalMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub transform: u32,
    pub primary: bool,
    pub monitors: Vec<MonitorSpec>,
    pub properties: Props,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub serial: u32,
    pub monitors: Vec<Monitor>,
    pub logical_monitors: Vec<LogicalMonitor>,
    pub properties: Props,
    /// Value of the `ApplyMonitorsConfigAllowed` D-Bus property, if it could be read.
    pub apply_monitors_config_allowed: Option<bool>,
}

impl State {
    /// Layout mode: 1 = logical, 2 = physical. Defaults to 1.
    pub fn layout_mode(&self) -> u32 {
        self.properties
            .get("layout-mode")
            .and_then(serde_json::Value::as_u64)
            .map_or(1, |v| v as u32)
    }

    pub fn monitor(&self, connector: &str) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.spec.connector == connector)
    }

    /// Index of the logical monitor that contains the connector.
    pub fn logical_index_of(&self, connector: &str) -> Option<usize> {
        self.logical_monitors
            .iter()
            .position(|l| l.monitors.iter().any(|m| m.connector == connector))
    }

    /// Size of a logical monitor in layout coordinates.
    pub fn logical_size(&self, lm: &LogicalMonitor) -> Option<(i32, i32)> {
        let mode = self
            .monitor(&lm.monitors.first()?.connector)?
            .current_mode()?;
        Some(logical_size(
            mode.width,
            mode.height,
            lm.scale,
            lm.transform,
            self.layout_mode(),
        ))
    }

    /// Rectangles (with primary flag) of all logical monitors.
    pub fn layout(&self) -> Vec<Item> {
        self.logical_monitors
            .iter()
            .filter_map(|lm| {
                let (w, h) = self.logical_size(lm)?;
                Some(Item {
                    rect: Rect {
                        x: lm.x,
                        y: lm.y,
                        w,
                        h,
                    },
                    primary: lm.primary,
                })
            })
            .collect()
    }
}

/// Size in layout coordinates. Odd transforms (90/270 degrees, flipped or not) swap width and
/// height. In layout mode 1 (logical) the size is divided by the scale.
pub fn logical_size(w: i32, h: i32, scale: f64, transform: u32, layout_mode: u32) -> (i32, i32) {
    let (w, h) = if transform % 2 == 1 { (h, w) } else { (w, h) };
    if layout_mode == 1 {
        (
            (f64::from(w) / scale).round() as i32,
            (f64::from(h) / scale).round() as i32,
        )
    } else {
        (w, h)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub rect: Rect,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    Overlap(usize, usize),
    Disconnected(usize),
    MinNotZero { min_x: i32, min_y: i32 },
    PrimaryCount(usize),
    Empty,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Overlap(a, b) => write!(f, "monitors {a} and {b} overlap"),
            Self::Disconnected(a) => write!(f, "monitor {a} is not connected by a shared edge"),
            Self::MinNotZero { min_x, min_y } => {
                write!(f, "min x/y must be 0,0 but is {min_x},{min_y}")
            }
            Self::PrimaryCount(n) => write!(f, "expected exactly one primary, found {n}"),
            Self::Empty => write!(f, "no monitors"),
        }
    }
}

/// True if the interiors of the rectangles intersect.
pub fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// True if the rectangles share an edge segment with length greater than 0.
pub fn adjacent(a: &Rect, b: &Rect) -> bool {
    let vertical_touch = a.x + a.w == b.x || b.x + b.w == a.x;
    let horizontal_touch = a.y + a.h == b.y || b.y + b.h == a.y;
    let y_overlap = a.y < b.y + b.h && b.y < a.y + a.h;
    let x_overlap = a.x < b.x + b.w && b.x < a.x + a.w;
    (vertical_touch && y_overlap) || (horizontal_touch && x_overlap)
}

/// Check the Mutter layout rules. Returns all errors found.
pub fn validate(items: &[Item]) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();
    if items.is_empty() {
        return Err(vec![ValidationError::Empty]);
    }
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            if overlaps(&items[i].rect, &items[j].rect) {
                errors.push(ValidationError::Overlap(i, j));
            }
        }
    }
    // Connectivity: flood fill over adjacency from item 0.
    let mut seen = vec![false; items.len()];
    let mut stack = vec![0usize];
    seen[0] = true;
    while let Some(i) = stack.pop() {
        for j in 0..items.len() {
            if !seen[j] && adjacent(&items[i].rect, &items[j].rect) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    for (i, s) in seen.iter().enumerate() {
        if !s {
            errors.push(ValidationError::Disconnected(i));
        }
    }
    let min_x = items.iter().map(|i| i.rect.x).min().unwrap_or(0);
    let min_y = items.iter().map(|i| i.rect.y).min().unwrap_or(0);
    if min_x != 0 || min_y != 0 {
        errors.push(ValidationError::MinNotZero { min_x, min_y });
    }
    let primaries = items.iter().filter(|i| i.primary).count();
    if primaries != 1 {
        errors.push(ValidationError::PrimaryCount(primaries));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Shift all items so that min x and min y are 0.
pub fn normalize(items: &mut [Item]) {
    let min_x = items.iter().map(|i| i.rect.x).min().unwrap_or(0);
    let min_y = items.iter().map(|i| i.rect.y).min().unwrap_or(0);
    for i in items {
        i.rect.x -= min_x;
        i.rect.y -= min_y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(x: i32, y: i32, w: i32, h: i32, primary: bool) -> Item {
        Item {
            rect: Rect { x, y, w, h },
            primary,
        }
    }

    #[test]
    fn valid_side_by_side() {
        let l = [
            item(0, 0, 2560, 1440, true),
            item(2560, 0, 1920, 1200, false),
        ];
        assert_eq!(validate(&l), Ok(()));
    }

    #[test]
    fn valid_vertical_offset() {
        let l = [
            item(0, 0, 2560, 1440, true),
            item(2560, 220, 1920, 1200, false),
        ];
        assert_eq!(validate(&l), Ok(()));
    }

    #[test]
    fn detects_overlap() {
        let l = [item(0, 0, 100, 100, true), item(50, 0, 100, 100, false)];
        let e = validate(&l).unwrap_err();
        assert!(e.contains(&ValidationError::Overlap(0, 1)));
    }

    #[test]
    fn detects_gap() {
        let l = [item(0, 0, 100, 100, true), item(101, 0, 100, 100, false)];
        let e = validate(&l).unwrap_err();
        assert!(e.contains(&ValidationError::Disconnected(1)));
    }

    #[test]
    fn corner_touch_is_not_connected() {
        let l = [item(0, 0, 100, 100, true), item(100, 100, 100, 100, false)];
        let e = validate(&l).unwrap_err();
        assert!(e.contains(&ValidationError::Disconnected(1)));
    }

    #[test]
    fn vertical_stack_connected() {
        let l = [item(0, 0, 100, 100, true), item(-20, 100, 100, 100, false)];
        // Connected, but min x is -20.
        let e = validate(&l).unwrap_err();
        assert_eq!(
            e,
            vec![ValidationError::MinNotZero {
                min_x: -20,
                min_y: 0
            }]
        );
    }

    #[test]
    fn chain_connectivity() {
        let l = [
            item(0, 0, 100, 100, true),
            item(100, 0, 100, 100, false),
            item(200, 50, 100, 100, false),
        ];
        assert_eq!(validate(&l), Ok(()));
    }

    #[test]
    fn primary_rules() {
        let none = [item(0, 0, 100, 100, false)];
        assert_eq!(validate(&none), Err(vec![ValidationError::PrimaryCount(0)]));
        let two = [item(0, 0, 100, 100, true), item(100, 0, 100, 100, true)];
        assert_eq!(validate(&two), Err(vec![ValidationError::PrimaryCount(2)]));
    }

    #[test]
    fn normalize_makes_min_zero() {
        let mut l = [
            item(0, -220, 2560, 1440, true),
            item(2560, 0, 1920, 1200, false),
        ];
        normalize(&mut l);
        assert_eq!(l[0].rect.y, 0);
        assert_eq!(l[1].rect.y, 220);
        assert_eq!(validate(&l), Ok(()));
    }

    #[test]
    fn size_with_scale_and_transform() {
        assert_eq!(logical_size(2560, 1440, 1.25, 0, 1), (2048, 1152));
        assert_eq!(logical_size(2560, 1440, 1.25, 0, 2), (2560, 1440));
        assert_eq!(logical_size(1920, 1080, 1.0, 1, 1), (1080, 1920));
        assert_eq!(logical_size(1920, 1080, 1.0, 6, 1), (1920, 1080));
    }

    #[test]
    fn touching_edge_only_is_not_overlap() {
        let a = Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let b = Rect {
            x: 10,
            y: 0,
            w: 10,
            h: 10,
        };
        assert!(!overlaps(&a, &b));
        assert!(adjacent(&a, &b));
    }
}
