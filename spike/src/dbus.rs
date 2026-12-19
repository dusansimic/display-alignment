// SPDX-License-Identifier: BSD-2-Clause
//! D-Bus access to org.gnome.Mutter.DisplayConfig.

use std::collections::HashMap;

use anyhow::{Context, Result};
use zbus::{Connection, OwnedVariant, Variant};

use crate::model::{LogicalMonitor, Mode, Monitor, MonitorSpec, Props, State};

type RawSpec = (String, String, String, String);
type RawProps = HashMap<String, OwnedVariant>;
type RawMode = (String, i32, i32, f64, f64, Vec<f64>, RawProps);
type RawMonitor = (RawSpec, Vec<RawMode>, RawProps);
type RawLogical = (i32, i32, f64, u32, bool, Vec<RawSpec>, RawProps);
type RawState = (u32, Vec<RawMonitor>, Vec<RawLogical>, RawProps);
/// (connector, mode id, properties)
pub type ApplyMonitor = (String, String, RawProps);
/// (x, y, scale, transform, primary, monitors)
pub type ApplyLogical = (i32, i32, f64, u32, bool, Vec<ApplyMonitor>);

#[zbus::proxy(
    interface = "org.gnome.Mutter.DisplayConfig",
    default_service = "org.gnome.Mutter.DisplayConfig",
    default_path = "/org/gnome/Mutter/DisplayConfig"
)]
pub trait DisplayConfig {
    fn get_current_state(&self) -> zbus::Result<RawState>;

    fn apply_monitors_config(
        &self,
        serial: u32,
        method: u32,
        logical_monitors: Vec<ApplyLogical>,
        properties: RawProps,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    fn apply_monitors_config_allowed(&self) -> zbus::Result<bool>;
}

pub async fn connect() -> Result<DisplayConfigProxy<'static>> {
    let conn = Connection::session()
        .await
        .context("cannot connect to the session bus")?;
    DisplayConfigProxy::new(&conn)
        .await
        .context("cannot create DisplayConfig proxy")
}

fn value_to_json(v: &Variant<'_>) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        Variant::U8(n) => J::from(*n),
        Variant::Bool(b) => J::from(*b),
        Variant::I16(n) => J::from(*n),
        Variant::U16(n) => J::from(*n),
        Variant::I32(n) => J::from(*n),
        Variant::U32(n) => J::from(*n),
        Variant::I64(n) => J::from(*n),
        Variant::U64(n) => J::from(*n),
        Variant::F64(n) => J::from(*n),
        Variant::Str(s) => J::from(s.as_str()),
        Variant::Variant(inner) => value_to_json(inner),
        Variant::Array(a) => J::Array(a.iter().map(value_to_json).collect()),
        other => J::from(format!("{other:?}")),
    }
}

fn props(raw: &RawProps) -> Props {
    raw.iter()
        .map(|(k, v)| (k.clone(), value_to_json(v)))
        .collect()
}

fn spec(s: &RawSpec) -> MonitorSpec {
    MonitorSpec {
        connector: s.0.clone(),
        vendor: s.1.clone(),
        product: s.2.clone(),
        serial: s.3.clone(),
    }
}

pub async fn read_state(proxy: &DisplayConfigProxy<'_>) -> Result<State> {
    let (serial, monitors, logical, global) = proxy
        .get_current_state()
        .await
        .context("GetCurrentState failed")?;
    let monitors = monitors
        .iter()
        .map(|(s, modes, p)| Monitor {
            spec: spec(s),
            modes: modes
                .iter()
                .map(|(id, w, h, r, ps, ss, mp)| {
                    let mp = props(mp);
                    let flag = |k: &str| mp.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                    Mode {
                        id: id.clone(),
                        width: *w,
                        height: *h,
                        refresh: *r,
                        preferred_scale: *ps,
                        supported_scales: ss.clone(),
                        is_current: flag("is-current"),
                        is_preferred: flag("is-preferred"),
                        properties: mp,
                    }
                })
                .collect(),
            properties: props(p),
        })
        .collect();
    let logical_monitors = logical
        .iter()
        .map(|(x, y, scale, transform, primary, ms, p)| LogicalMonitor {
            x: *x,
            y: *y,
            scale: *scale,
            transform: *transform,
            primary: *primary,
            monitors: ms.iter().map(spec).collect(),
            properties: props(p),
        })
        .collect();
    Ok(State {
        serial,
        monitors,
        logical_monitors,
        properties: props(&global),
        apply_monitors_config_allowed: proxy.apply_monitors_config_allowed().await.ok(),
    })
}

/// Build the ApplyMonitorsConfig argument from a state, using each monitor's current mode.
pub fn to_apply(state: &State) -> Result<Vec<ApplyLogical>> {
    state
        .logical_monitors
        .iter()
        .map(|lm| {
            let ms = lm
                .monitors
                .iter()
                .map(|s| {
                    let mode = state
                        .monitor(&s.connector)
                        .and_then(Monitor::current_mode)
                        .with_context(|| format!("no current mode for {}", s.connector))?;
                    Ok((s.connector.clone(), mode.id.clone(), HashMap::new()))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((lm.x, lm.y, lm.scale, lm.transform, lm.primary, ms))
        })
        .collect()
}

pub async fn apply(proxy: &DisplayConfigProxy<'_>, state: &State, method: u32) -> zbus::Result<()> {
    let lms = to_apply(state).map_err(|e| zbus::Error::Failure(e.to_string()))?;
    proxy
        .apply_monitors_config(state.serial, method, lms, HashMap::new())
        .await
}
