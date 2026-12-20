// SPDX-License-Identifier: BSD-2-Clause
//! zbus proxy for `org.gnome.Mutter.DisplayConfig`.
//!
//! The interface XML is stored in `data/dbus/org.gnome.Mutter.DisplayConfig.xml`. The proxy is
//! written by hand on top of it, because the XML tool gives `(...)` tuples; here the tuples get
//! names (type aliases) and are converted to the typed model in [`super::model`].

use std::collections::HashMap;

use zbus::{Connection, OwnedVariant};

use super::model::State;

/// `a{sv}`
pub type RawProps = HashMap<String, OwnedVariant>;
/// `(ssss)`: connector, vendor, product, serial.
pub type RawSpec = (String, String, String, String);
/// `(siiddada{sv})`: id, width, height, refresh, preferred scale, supported scales, properties.
pub type RawMode = (String, i32, i32, f64, f64, Vec<f64>, RawProps);
/// `((ssss)a(siiddada{sv})a{sv})`
pub type RawMonitor = (RawSpec, Vec<RawMode>, RawProps);
/// `(iiduba(ssss)a{sv})`: x, y, scale, transform, primary, monitors, properties.
pub type RawLogical = (i32, i32, f64, u32, bool, Vec<RawSpec>, RawProps);
/// `GetCurrentState` reply: serial, monitors, logical monitors, global properties.
pub type RawState = (u32, Vec<RawMonitor>, Vec<RawLogical>, RawProps);
/// `(ssa{sv})`: connector, mode id, properties.
pub type ApplyMonitor = (String, String, RawProps);
/// `(iiduba(ssa{sv}))`: x, y, scale, transform, primary, monitors.
pub type ApplyLogical = (i32, i32, f64, u32, bool, Vec<ApplyMonitor>);

/// Well-known name of the service.
pub const SERVICE: &str = "org.gnome.Mutter.DisplayConfig";
/// Object path of the service.
pub const PATH: &str = "/org/gnome/Mutter/DisplayConfig";

/// How `ApplyMonitorsConfig` treats the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Method {
    /// Only check the configuration, change nothing.
    Verify = 0,
    /// Apply now. Not saved; the Shell shows no dialog.
    Temporary = 1,
    /// Apply and save to `monitors.xml`. The Shell asks "Keep changes?".
    Persistent = 2,
}

#[zbus::proxy(
    interface = "org.gnome.Mutter.DisplayConfig",
    default_service = "org.gnome.Mutter.DisplayConfig",
    default_path = "/org/gnome/Mutter/DisplayConfig"
)]
pub trait DisplayConfig {
    /// Raw `GetCurrentState`. Use [`read_state`] for the typed model.
    fn get_current_state(&self) -> zbus::Result<RawState>;

    /// Raw `ApplyMonitorsConfig`. `method` is a [`Method`] as `u32`.
    fn apply_monitors_config(
        &self,
        serial: u32,
        method: u32,
        logical_monitors: Vec<ApplyLogical>,
        properties: RawProps,
    ) -> zbus::Result<()>;

    /// Emitted when the screen configuration changes (hotplug or apply).
    #[zbus(signal)]
    fn monitors_changed(&self) -> zbus::Result<()>;

    /// False when policy disables `ApplyMonitorsConfig`.
    #[zbus(property)]
    fn apply_monitors_config_allowed(&self) -> zbus::Result<bool>;
}

impl DisplayConfigProxy<'_> {
    /// Typed `ApplyMonitorsConfig` call with no global properties (layout mode stays as it is).
    pub async fn apply(
        &self,
        serial: u32,
        method: Method,
        logical_monitors: Vec<ApplyLogical>,
    ) -> zbus::Result<()> {
        self.apply_monitors_config(serial, method as u32, logical_monitors, HashMap::new())
            .await
    }
}

/// Connect to the session bus and create a proxy for the real service.
pub async fn connect() -> zbus::Result<DisplayConfigProxy<'static>> {
    let connection = Connection::session().await?;
    DisplayConfigProxy::new(&connection).await
}

/// Read the current state, with the `ApplyMonitorsConfigAllowed` property.
pub async fn read_state(proxy: &DisplayConfigProxy<'_>) -> zbus::Result<State> {
    let raw = proxy.get_current_state().await?;
    let allowed = proxy.apply_monitors_config_allowed().await.ok();
    Ok(State::from_raw(raw, allowed))
}
