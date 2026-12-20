// SPDX-License-Identifier: BSD-2-Clause
//! Typed model of the `GetCurrentState` reply, and the conversion back to `ApplyMonitorsConfig`
//! arguments. Adapted from the P0 spike (`spike/src/model.rs`).
//!
//! The types derive serde so that test fixtures (`tests/fixtures/*.json`) can be loaded.
//! Property dictionaries (`a{sv}`) are kept as JSON values, because they are only read, never
//! sent back as they are: [`State::apply_args`] builds the few properties that Mutter accepts.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zbus::{OwnedVariant, Variant};

use super::display_config::{ApplyLogical, ApplyMonitor, RawProps, RawSpec, RawState};
use crate::layout::{Layout, LayoutError};

pub type Props = BTreeMap<String, Json>;

/// Identity of a physical monitor.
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
    pub fn connector(&self) -> &str {
        &self.spec.connector
    }

    /// The mode that is active now.
    pub fn current_mode(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.is_current)
    }

    /// Human readable name from the `display-name` property, else the connector.
    pub fn display_name(&self) -> &str {
        self.properties
            .get("display-name")
            .and_then(Json::as_str)
            .unwrap_or(&self.spec.connector)
    }

    pub fn is_builtin(&self) -> bool {
        self.properties
            .get("is-builtin")
            .and_then(Json::as_bool)
            .unwrap_or(false)
    }
}

/// One rectangle of the layout. A mirrored group is one logical monitor with several monitors.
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

impl LogicalMonitor {
    pub fn connectors(&self) -> impl Iterator<Item = &str> {
        self.monitors.iter().map(|m| m.connector.as_str())
    }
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
            .and_then(Json::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1)
    }

    /// True when all logical monitors must have the same scale.
    pub fn global_scale_required(&self) -> bool {
        self.properties
            .get("global-scale-required")
            .and_then(Json::as_bool)
            .unwrap_or(false)
    }

    pub fn monitor(&self, connector: &str) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.spec.connector == connector)
    }

    /// Index of the logical monitor that contains the connector.
    pub fn logical_index_of(&self, connector: &str) -> Option<usize> {
        self.logical_monitors
            .iter()
            .position(|l| l.connectors().any(|c| c == connector))
    }

    /// Convert the `GetCurrentState` reply to the typed model.
    pub fn from_raw(raw: RawState, apply_monitors_config_allowed: Option<bool>) -> Self {
        let (serial, monitors, logical, global) = raw;
        let monitors = monitors
            .into_iter()
            .map(|(spec, modes, props)| Monitor {
                spec: spec_from_raw(spec),
                modes: modes
                    .into_iter()
                    .map(
                        |(id, width, height, refresh, preferred_scale, supported_scales, p)| {
                            let properties = props_from_raw(&p);
                            let flag = |k: &str| {
                                properties.get(k).and_then(Json::as_bool).unwrap_or(false)
                            };
                            Mode {
                                id,
                                width,
                                height,
                                refresh,
                                preferred_scale,
                                supported_scales,
                                is_current: flag("is-current"),
                                is_preferred: flag("is-preferred"),
                                properties,
                            }
                        },
                    )
                    .collect(),
                properties: props_from_raw(&props),
            })
            .collect();
        let logical_monitors = logical
            .into_iter()
            .map(
                |(x, y, scale, transform, primary, specs, p)| LogicalMonitor {
                    x,
                    y,
                    scale,
                    transform,
                    primary,
                    monitors: specs.into_iter().map(spec_from_raw).collect(),
                    properties: props_from_raw(&p),
                },
            )
            .collect();
        Self {
            serial,
            monitors,
            logical_monitors,
            properties: props_from_raw(&global),
            apply_monitors_config_allowed,
        }
    }

    /// Build the `ApplyMonitorsConfig` argument for a layout.
    ///
    /// The layout must have one item per logical monitor, in the same order (as made by
    /// [`Layout::from_state`] and changed by the alignment code). Only the positions come from
    /// the layout. Everything else stays as it is now: each monitor's current mode id, the scale,
    /// the transform and the primary flag. The monitor properties `underscanning` and
    /// `color-mode` are sent only if the monitor reports them. Mirrored groups stay together.
    pub fn apply_args(&self, layout: &Layout) -> Result<Vec<ApplyLogical>, LayoutError> {
        if layout.items.len() != self.logical_monitors.len() {
            return Err(LayoutError::LayoutMismatch {
                expected: self.logical_monitors.len(),
                found: layout.items.len(),
            });
        }
        self.logical_monitors
            .iter()
            .zip(&layout.items)
            .map(|(lm, item)| {
                let monitors = lm
                    .monitors
                    .iter()
                    .map(|spec| self.apply_monitor(&spec.connector))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((
                    item.rect.x,
                    item.rect.y,
                    lm.scale,
                    lm.transform,
                    item.primary,
                    monitors,
                ))
            })
            .collect()
    }

    /// `ApplyMonitorsConfig` argument with every value as it is now.
    pub fn current_apply_args(&self) -> Result<Vec<ApplyLogical>, LayoutError> {
        self.apply_args(&Layout::from_state(self)?)
    }

    fn apply_monitor(&self, connector: &str) -> Result<ApplyMonitor, LayoutError> {
        let monitor = self
            .monitor(connector)
            .ok_or_else(|| LayoutError::UnknownMonitor(connector.to_owned()))?;
        let mode = monitor
            .current_mode()
            .ok_or_else(|| LayoutError::NoCurrentMode(connector.to_owned()))?;
        let mut props: RawProps = HashMap::new();
        if let Some(on) = monitor
            .properties
            .get("is-underscanning")
            .and_then(Json::as_bool)
        {
            props.insert("underscanning".into(), owned(Variant::from(on)));
        }
        if let Some(mode) = monitor
            .properties
            .get("color-mode")
            .and_then(Json::as_u64)
            .and_then(|v| u32::try_from(v).ok())
        {
            props.insert("color-mode".into(), owned(Variant::from(mode)));
        }
        Ok((connector.to_owned(), mode.id.clone(), props))
    }
}

fn owned(v: Variant<'_>) -> OwnedVariant {
    OwnedVariant::try_from(v).expect("a plain variant has no file descriptors")
}

fn spec_from_raw((connector, vendor, product, serial): RawSpec) -> MonitorSpec {
    MonitorSpec {
        connector,
        vendor,
        product,
        serial,
    }
}

fn props_from_raw(raw: &RawProps) -> Props {
    raw.iter()
        .map(|(k, v)| (k.clone(), variant_to_json(v)))
        .collect()
}

/// Convert a D-Bus value to JSON. Structs and other rare types become their debug text.
pub fn variant_to_json(v: &Variant<'_>) -> Json {
    match v {
        Variant::U8(n) => Json::from(*n),
        Variant::Bool(b) => Json::from(*b),
        Variant::I16(n) => Json::from(*n),
        Variant::U16(n) => Json::from(*n),
        Variant::I32(n) => Json::from(*n),
        Variant::U32(n) => Json::from(*n),
        Variant::I64(n) => Json::from(*n),
        Variant::U64(n) => Json::from(*n),
        Variant::F64(n) => Json::from(*n),
        Variant::Str(s) => Json::from(s.as_str()),
        Variant::Variant(inner) => variant_to_json(inner),
        Variant::Array(a) => Json::Array(a.iter().map(variant_to_json).collect()),
        other => Json::from(format!("{other:?}")),
    }
}

/// Convert a JSON value to a D-Bus value. Used by the test mock to serve fixtures.
/// Integers become `u32` (or `i32` if negative), because that is what Mutter mostly uses.
pub fn json_to_variant(v: &Json) -> Option<OwnedVariant> {
    let var = match v {
        Json::Bool(b) => Variant::from(*b),
        Json::Number(n) => {
            if let Some(u) = n.as_u64().and_then(|u| u32::try_from(u).ok()) {
                Variant::from(u)
            } else if let Some(i) = n.as_i64().and_then(|i| i32::try_from(i).ok()) {
                Variant::from(i)
            } else {
                Variant::from(n.as_f64()?)
            }
        }
        Json::String(s) => Variant::from(s.as_str()),
        Json::Array(items) => {
            let u: Option<Vec<u32>> = items
                .iter()
                .map(|i| i.as_u64().and_then(|u| u32::try_from(u).ok()))
                .collect();
            Variant::from(u?)
        }
        _ => return None,
    };
    OwnedVariant::try_from(var).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn fixture(name: &str) -> State {
        let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn fixtures_load_with_current_modes() {
        for name in ["headless-2mon", "headless-3mon-scaled", "thinkpad-dock"] {
            let s = fixture(name);
            assert!(
                s.monitors.iter().all(|m| m.current_mode().is_some()),
                "{name}"
            );
            assert_eq!(s.layout_mode(), 1);
            assert!(!s.global_scale_required());
        }
    }

    #[test]
    fn display_name_and_builtin() {
        let s = fixture("thinkpad-dock");
        let e = s.monitor("eDP-1").unwrap();
        assert!(e.is_builtin());
        assert_eq!(e.display_name(), "Built-in display");
        assert_eq!(s.monitor("DP-9").unwrap().connector(), "DP-9");
        assert_eq!(s.logical_index_of("DP-7"), Some(2));
        assert_eq!(s.logical_index_of("nope"), None);
    }

    #[test]
    fn apply_args_keep_everything_but_positions() {
        let s = fixture("thinkpad-dock");
        let args = s.current_apply_args().unwrap();
        assert_eq!(args.len(), 3);
        for (arg, lm) in args.iter().zip(&s.logical_monitors) {
            assert_eq!((arg.0, arg.1), (lm.x, lm.y));
            assert_eq!(arg.2, lm.scale);
            assert_eq!(arg.3, lm.transform);
            assert_eq!(arg.4, lm.primary);
            assert_eq!(arg.5.len(), lm.monitors.len());
        }
        // Mode id and the two preserved properties of the first monitor (eDP-1).
        let (connector, mode, props) = &args[0].5[0];
        assert_eq!(connector, "eDP-1");
        assert_eq!(mode, "1920x1200@59.999");
        assert_eq!(props.len(), 2);
        assert_eq!(props["color-mode"].downcast_ref::<u32>().unwrap(), 0);
        assert!(!props["underscanning"].downcast_ref::<bool>().unwrap());
    }

    #[test]
    fn properties_only_when_present() {
        // The headless monitors have color-mode but no is-underscanning.
        let s = fixture("headless-2mon");
        let args = s.current_apply_args().unwrap();
        let props = &args[0].5[0].2;
        assert_eq!(props.len(), 1);
        assert!(props.contains_key("color-mode"));
        let mut s = s;
        s.monitors[0].properties.clear();
        assert!(s.current_apply_args().unwrap()[0].5[0].2.is_empty());
    }

    #[test]
    fn mirrored_group_stays_together() {
        let mut s = fixture("headless-2mon");
        let second = s.logical_monitors.pop().unwrap();
        s.logical_monitors[0].monitors.extend(second.monitors);
        let args = s.current_apply_args().unwrap();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].5.len(), 2);
        assert_eq!(args[0].5[1].0, "Meta-1");
        assert_eq!(args[0].5[1].1, "1920x1200@60.000");
    }

    #[test]
    fn missing_monitor_or_mode_is_an_error() {
        let mut s = fixture("headless-2mon");
        s.monitors[1]
            .modes
            .iter_mut()
            .for_each(|m| m.is_current = false);
        assert_eq!(
            s.current_apply_args().unwrap_err(),
            LayoutError::NoCurrentMode("Meta-1".into())
        );
        s.monitors.pop();
        assert_eq!(
            s.current_apply_args().unwrap_err(),
            LayoutError::UnknownMonitor("Meta-1".into())
        );
    }

    #[test]
    fn layout_length_must_match() {
        let s = fixture("headless-2mon");
        let mut layout = Layout::from_state(&s).unwrap();
        layout.items.pop();
        assert!(matches!(
            s.apply_args(&layout),
            Err(LayoutError::LayoutMismatch {
                expected: 2,
                found: 1
            })
        ));
    }

    #[test]
    fn json_variant_round_trip() {
        for j in [
            serde_json::json!(true),
            serde_json::json!(5),
            serde_json::json!(-5),
            serde_json::json!("x"),
            serde_json::json!([0, 2]),
            serde_json::json!(1.5),
        ] {
            let v = json_to_variant(&j).unwrap();
            assert_eq!(variant_to_json(&v), j);
        }
        assert!(json_to_variant(&serde_json::json!(null)).is_none());
    }
}
