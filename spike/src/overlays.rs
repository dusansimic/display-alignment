// SPDX-License-Identifier: BSD-2-Clause
//! One fullscreen overlay window per GdkMonitor.

use std::io::Write;
use std::time::Duration;

use anyhow::{Result, bail};
use gtk4::prelude::*;
use gtk4::{gdk, glib};

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub fn run(seconds: u32) -> Result<()> {
    if gtk4::init().is_err() {
        bail!("cannot initialise GTK (no display?)");
    }
    let display = gdk::Display::default().ok_or_else(|| anyhow::anyhow!("no GDK display"))?;
    let main_loop = glib::MainLoop::new(None, false);
    let monitors = display.monitors();
    let mut windows = Vec::new();

    for i in 0..monitors.n_items() {
        let Some(monitor) = monitors.item(i).and_downcast::<gdk::Monitor>() else {
            continue;
        };
        let connector = monitor
            .connector()
            .map_or_else(|| format!("unknown-{i}"), |c| c.to_string());
        let geo = monitor.geometry();
        say(&format!(
            "monitor {connector} geometry={}x{}+{}+{} scale={}",
            geo.width(),
            geo.height(),
            geo.x(),
            geo.y(),
            monitor.scale_factor()
        ));

        let area = gtk4::DrawingArea::new();
        let label = connector.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let (w, h) = (f64::from(w), f64::from(h));
            cr.set_source_rgb(0.08, 0.08, 0.12);
            let _ = cr.paint();
            cr.set_source_rgb(1.0, 0.2, 0.2);
            cr.set_line_width(3.0);
            cr.move_to(w / 2.0, 0.0);
            cr.line_to(w / 2.0, h);
            cr.move_to(0.0, h / 2.0);
            cr.line_to(w, h / 2.0);
            let _ = cr.stroke();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_font_size(72.0);
            cr.move_to(w / 2.0 + 30.0, h / 2.0 - 30.0);
            let _ = cr.show_text(&label);
        });

        let motion = gtk4::EventControllerMotion::new();
        let c = connector.clone();
        motion.connect_motion(move |_, x, y| say(&format!("motion {c} {x:.1} {y:.1}")));
        let c = connector.clone();
        motion.connect_enter(move |_, x, y| say(&format!("enter {c} {x:.1} {y:.1}")));
        area.add_controller(motion);

        let click = gtk4::GestureClick::new();
        click.set_button(0);
        let c = connector.clone();
        click.connect_pressed(move |_, _, x, y| say(&format!("click {c} {x:.1} {y:.1}")));
        area.add_controller(click);

        let window = gtk4::Window::builder()
            .title(format!("da-spike {connector}"))
            .child(&area)
            .build();

        let key = gtk4::EventControllerKey::new();
        let ml = main_loop.clone();
        key.connect_key_pressed(move |_, k, _, _| {
            if k == gdk::Key::Escape {
                ml.quit();
            }
            glib::Propagation::Proceed
        });
        window.add_controller(key);

        // After map, check which monitor the surface landed on.
        let display2 = display.clone();
        let want = connector.clone();
        window.connect_map(move |win| {
            let display = display2.clone();
            let want = want.clone();
            let win = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(1000), move || {
                let got = win
                    .surface()
                    .and_then(|s| display.monitor_at_surface(&s))
                    .and_then(|m| m.connector())
                    .map(|c| c.to_string());
                match got {
                    Some(g) if g == want => say(&format!("OK {want}")),
                    other => say(&format!("MISMATCH {want} got={other:?}")),
                }
            });
        });

        window.fullscreen_on_monitor(&monitor);
        window.present();
        windows.push(window);
    }

    if windows.is_empty() {
        bail!("no monitors found");
    }

    let ml = main_loop.clone();
    glib::timeout_add_seconds_local_once(seconds, move || ml.quit());
    main_loop.run();
    for w in windows {
        w.close();
    }
    Ok(())
}
