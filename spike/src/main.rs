// SPDX-License-Identifier: BSD-2-Clause
//! Display Alignment P0 technical spike. Throwaway code.

mod dbus;
mod model;
mod overlays;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

use model::{State, normalize, validate};

#[derive(Parser)]
#[command(name = "da-spike", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Method {
    Verify,
    Temporary,
    Persistent,
}

impl Method {
    fn code(self) -> u32 {
        match self {
            Self::Verify => 0,
            Self::Temporary => 1,
            Self::Persistent => 2,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Print the current Mutter display state.
    State {
        #[arg(long)]
        json: bool,
    },
    /// Move the logical monitor containing CONNECTOR by (DX, DY) and apply.
    Shift {
        connector: String,
        #[arg(allow_hyphen_values = true)]
        dx: i32,
        #[arg(allow_hyphen_values = true)]
        dy: i32,
        #[arg(long, value_enum, default_value = "verify")]
        method: Method,
        /// Skip the local validation (to see the Mutter error).
        #[arg(long)]
        no_validate: bool,
    },
    /// Open one fullscreen overlay window per monitor.
    Overlays {
        #[arg(long, default_value_t = 10)]
        seconds: u32,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::State { json } => cmd_state(json),
        Command::Shift {
            connector,
            dx,
            dy,
            method,
            no_validate,
        } => cmd_shift(&connector, dx, dy, method, no_validate),
        Command::Overlays { seconds } => overlays::run(seconds),
    }
}

fn cmd_state(json: bool) -> Result<()> {
    let (proxy, state) = zbus::block_on(async {
        let proxy = dbus::connect().await?;
        let state = dbus::read_state(&proxy).await?;
        Ok::<_, anyhow::Error>((proxy, state))
    })?;
    drop(proxy);
    if json {
        println!("{}", serde_json::to_string_pretty(&state)?);
    } else {
        print_state(&state);
    }
    Ok(())
}

fn print_state(s: &State) {
    println!(
        "serial={} layout-mode={} apply-allowed={:?}",
        s.serial,
        s.layout_mode(),
        s.apply_monitors_config_allowed
    );
    println!(
        "global properties: {}",
        serde_json::to_string(&s.properties).unwrap_or_default()
    );
    println!("\nMonitors:");
    println!(
        "{:<12} {:<10} {:<20} {:<8} {:<18} {:>5} {:>5} {:>7}  scales",
        "connector", "vendor", "product", "serial", "current mode", "w", "h", "Hz"
    );
    for m in &s.monitors {
        let cur = m.current_mode();
        println!(
            "{:<12} {:<10} {:<20} {:<8} {:<18} {:>5} {:>5} {:>7.2}  {:?} ({} modes)",
            m.spec.connector,
            m.spec.vendor,
            m.spec.product,
            m.spec.serial,
            cur.map_or("-", |c| c.id.as_str()),
            cur.map_or(0, |c| c.width),
            cur.map_or(0, |c| c.height),
            cur.map_or(0.0, |c| c.refresh),
            cur.map(|c| c.supported_scales.as_slice()).unwrap_or(&[]),
            m.modes.len()
        );
    }
    println!("\nLogical monitors:");
    println!(
        "{:>6} {:>6} {:>6} {:>5} {:>4} {:>5} {:>5}  connectors",
        "x", "y", "scale", "xform", "prim", "w", "h"
    );
    for lm in &s.logical_monitors {
        let (w, h) = s.logical_size(lm).unwrap_or((0, 0));
        println!(
            "{:>6} {:>6} {:>6.2} {:>5} {:>4} {:>5} {:>5}  {}",
            lm.x,
            lm.y,
            lm.scale,
            lm.transform,
            lm.primary,
            w,
            h,
            lm.monitors
                .iter()
                .map(|m| m.connector.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
}

fn layout_line(s: &State) -> String {
    s.logical_monitors
        .iter()
        .zip(s.layout())
        .map(|(lm, it)| {
            format!(
                "{}@({},{}) {}x{}{}",
                lm.monitors[0].connector,
                it.rect.x,
                it.rect.y,
                it.rect.w,
                it.rect.h,
                if it.primary { " [primary]" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn cmd_shift(connector: &str, dx: i32, dy: i32, method: Method, no_validate: bool) -> Result<()> {
    let proxy = zbus::block_on(dbus::connect())?;
    let old = zbus::block_on(dbus::read_state(&proxy))?;
    let idx = old
        .logical_index_of(connector)
        .with_context(|| format!("connector {connector} not found in a logical monitor"))?;

    let mut new = old.clone();
    new.logical_monitors[idx].x += dx;
    new.logical_monitors[idx].y += dy;

    // Normalize: shift everything so min x = min y = 0.
    let mut items = new.layout();
    normalize(&mut items);
    let min_x = new.logical_monitors.iter().map(|l| l.x).min().unwrap_or(0);
    let min_y = new.logical_monitors.iter().map(|l| l.y).min().unwrap_or(0);
    for lm in &mut new.logical_monitors {
        lm.x -= min_x;
        lm.y -= min_y;
    }

    println!("old: {}", layout_line(&old));
    println!("new: {}", layout_line(&new));

    match validate(&new.layout()) {
        Ok(()) => println!("local validation: OK"),
        Err(errs) => {
            let msg: Vec<_> = errs.iter().map(ToString::to_string).collect();
            println!("local validation: FAILED: {}", msg.join("; "));
            if !no_validate {
                bail!("refusing to apply (use --no-validate to send anyway)");
            }
        }
    }

    match zbus::block_on(dbus::apply(&proxy, &new, method.code())) {
        Ok(()) => println!("ApplyMonitorsConfig(method={}): OK", method.code()),
        Err(e) => {
            println!("ApplyMonitorsConfig(method={}): ERROR: {e}", method.code());
            bail!("apply failed");
        }
    }
    Ok(())
}
