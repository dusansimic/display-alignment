// SPDX-License-Identifier: BSD-2-Clause
//! Test helpers: fixtures and a mock `org.gnome.Mutter.DisplayConfig` D-Bus server.
//!
//! The mock serves a state from a JSON fixture, records every `ApplyMonitorsConfig` call, checks
//! the Mutter layout rules, and for methods 1 and 2 it changes the layout and emits
//! `MonitorsChanged`. Like real Mutter, it does not change the serial on apply.

#![allow(dead_code)]

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use display_alignment::dbus::display_config::{
    ApplyLogical, DisplayConfigProxy, PATH, RawLogical, RawMode, RawMonitor, RawProps, RawSpec,
    RawState,
};
use display_alignment::dbus::model::{Props, State, json_to_variant};
use display_alignment::layout::{Item, LayoutError, Rect, logical_size, validate};
use gtk::glib;
use zbus::fdo;
use zbus::object_server::SignalEmitter;

pub fn fixture(name: &str) -> State {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Run a future on a private glib main context. This proves that zbus works with the glib
/// executor that the app uses (`glib::MainContext::spawn_local` / `block_on`), and that it needs
/// no tokio runtime.
pub fn run<F: Future>(future: F) -> F::Output {
    glib::MainContext::new().block_on(future)
}

/// One recorded `ApplyMonitorsConfig` call.
#[derive(Debug, Clone)]
pub struct Call {
    pub serial: u32,
    pub method: u32,
    pub logical_monitors: Vec<ApplyLogical>,
    pub properties: RawProps,
}

/// Shared with the test, to read the recorded calls and to change the mock.
#[derive(Debug)]
pub struct MockData {
    pub state: State,
    pub calls: Vec<Call>,
    pub apply_allowed: bool,
}

pub type Shared = Arc<Mutex<MockData>>;

struct Mock {
    data: Shared,
}

fn props_to_raw(props: &Props) -> RawProps {
    props
        .iter()
        .filter_map(|(k, v)| Some((k.clone(), json_to_variant(v)?)))
        .collect::<HashMap<_, _>>()
}

fn to_raw(state: &State) -> RawState {
    let spec = |s: &display_alignment::dbus::MonitorSpec| -> RawSpec {
        (
            s.connector.clone(),
            s.vendor.clone(),
            s.product.clone(),
            s.serial.clone(),
        )
    };
    let monitors: Vec<RawMonitor> = state
        .monitors
        .iter()
        .map(|m| {
            let modes: Vec<RawMode> = m
                .modes
                .iter()
                .map(|mode| {
                    (
                        mode.id.clone(),
                        mode.width,
                        mode.height,
                        mode.refresh,
                        mode.preferred_scale,
                        mode.supported_scales.clone(),
                        props_to_raw(&mode.properties),
                    )
                })
                .collect();
            (spec(&m.spec), modes, props_to_raw(&m.properties))
        })
        .collect();
    let logical: Vec<RawLogical> = state
        .logical_monitors
        .iter()
        .map(|l| {
            (
                l.x,
                l.y,
                l.scale,
                l.transform,
                l.primary,
                l.monitors.iter().map(spec).collect(),
                props_to_raw(&l.properties),
            )
        })
        .collect();
    (
        state.serial,
        monitors,
        logical,
        props_to_raw(&state.properties),
    )
}

#[zbus::interface(name = "org.gnome.Mutter.DisplayConfig")]
impl Mock {
    async fn get_current_state(&self) -> RawState {
        to_raw(&self.data.lock().unwrap().state)
    }

    async fn apply_monitors_config(
        &self,
        serial: u32,
        method: u32,
        logical_monitors: Vec<ApplyLogical>,
        properties: RawProps,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let changed = {
            let mut data = self.data.lock().unwrap();
            data.calls.push(Call {
                serial,
                method,
                logical_monitors: logical_monitors.clone(),
                properties,
            });
            if !data.apply_allowed {
                return Err(fdo::Error::AccessDenied(
                    "Monitor configuration is disabled".into(),
                ));
            }
            if serial != data.state.serial {
                return Err(fdo::Error::AccessDenied(
                    "The requested configuration is based on stale information".into(),
                ));
            }
            if method > 2 {
                return Err(fdo::Error::InvalidArgs("Invalid method".into()));
            }
            check_rules(&data.state, &logical_monitors)?;
            if method == 0 {
                false
            } else {
                for (lm, arg) in data
                    .state
                    .logical_monitors
                    .iter_mut()
                    .zip(&logical_monitors)
                {
                    (lm.x, lm.y, lm.scale, lm.transform, lm.primary) =
                        (arg.0, arg.1, arg.2, arg.3, arg.4);
                }
                true
            }
        };
        if changed {
            emitter.monitors_changed().await?;
        }
        Ok(())
    }

    #[zbus(property)]
    async fn apply_monitors_config_allowed(&self) -> bool {
        self.data.lock().unwrap().apply_allowed
    }

    #[zbus(signal)]
    async fn monitors_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// The Mutter rules, with the error strings that Mutter gives.
fn check_rules(state: &State, lms: &[ApplyLogical]) -> fdo::Result<()> {
    if lms.len() != state.logical_monitors.len() {
        return Err(fdo::Error::InvalidArgs(
            "The mock does not support changing the number of logical monitors".into(),
        ));
    }
    let mut items = Vec::new();
    for lm in lms {
        let (connector, mode_id, _) =
            lm.5.first()
                .ok_or_else(|| fdo::Error::InvalidArgs("Empty logical monitor".into()))?;
        let mode = state
            .monitor(connector)
            .and_then(|m| m.modes.iter().find(|m| &m.id == mode_id))
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("Invalid mode {mode_id}")))?;
        let (w, h) = logical_size(mode.width, mode.height, lm.2, lm.3, state.layout_mode());
        items.push(Item {
            rect: Rect {
                x: lm.0,
                y: lm.1,
                w,
                h,
            },
            primary: lm.4,
        });
    }
    validate(&items).map_err(|e| {
        fdo::Error::InvalidArgs(
            match e {
                // Real Mutter has the one message for a gap and for an overlap.
                LayoutError::Overlap { .. } | LayoutError::NotConnected { .. } => {
                    "Logical monitors not adjacent"
                }
                LayoutError::NotAtOrigin { .. } => "Logical monitors positions are offset",
                LayoutError::Primary { .. } => "Logical monitors config must have one primary",
                _ => "Invalid configuration",
            }
            .into(),
        )
    })
}

static NEXT_NAME: AtomicU32 = AtomicU32::new(0);

/// A running mock and a proxy that talks to it through the session bus.
pub struct Fixture {
    pub data: Shared,
    pub proxy: DisplayConfigProxy<'static>,
    _server: zbus::Connection,
    _client: zbus::Connection,
}

/// Start a mock that serves `state` on the session bus (dbus-run-session or the CI bus).
/// Every mock has its own bus name, so tests can run in parallel.
pub async fn start(state: State) -> Fixture {
    assert!(
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),
        "no session bus: run the tests with `mise run test` (dbus-run-session)"
    );
    let name = format!(
        "org.gnome.Mutter.DisplayConfig.Mock{}x{}",
        std::process::id(),
        NEXT_NAME.fetch_add(1, Ordering::Relaxed)
    );
    let data = Arc::new(Mutex::new(MockData {
        state,
        calls: Vec::new(),
        apply_allowed: true,
    }));
    let server = zbus::connection::Builder::session()
        .name(name.as_str())
        .serve_at(PATH, Mock { data: data.clone() })
        .build()
        .await
        .unwrap();
    let client = zbus::Connection::session().await.unwrap();
    let proxy = DisplayConfigProxy::builder(&client)
        .destination(name)
        .build()
        .await
        .unwrap();
    Fixture {
        data,
        proxy,
        _server: server,
        _client: client,
    }
}
