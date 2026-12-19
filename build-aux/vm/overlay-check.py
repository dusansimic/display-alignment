#!/usr/bin/python3
"""Fullscreen overlay check for Display Alignment (L3 test).

Opens one fullscreen GTK4 window per GdkMonitor with fullscreen_on_monitor,
prints the connector names and prints pointer motion/click events with the
window-local coordinates. Stops after DA_OVERLAY_SECONDS (default 60) or when
a click was seen and --exit-on-click is given.

Run: mise run vm:session-exec -- python3 /path/overlay-check.py
"""
import os
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

COLORS = ["#c01c28", "#26a269", "#1c71d8", "#e5a50a", "#813d9c"]
EXIT_ON_CLICK = "--exit-on-click" in sys.argv


def log(msg):
    print(msg, flush=True)


def make_window(app, monitor, index):
    connector = monitor.get_connector()
    geo = monitor.get_geometry()
    log(
        f"monitor {index}: connector={connector} "
        f"x={geo.x} y={geo.y} w={geo.width} h={geo.height} scale={monitor.get_scale_factor()}"
    )
    win = Gtk.ApplicationWindow(application=app)
    win.set_decorated(False)
    label = Gtk.Label(label=f"{connector}  ({geo.width}x{geo.height} at {geo.x},{geo.y})")
    label.add_css_class("title-1")
    win.set_child(label)

    css = Gtk.CssProvider()
    css.load_from_string(
        f"window {{ background: {COLORS[index % len(COLORS)]}; }} label {{ color: white; font-size: 32px; }}"
    )
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )

    motion = Gtk.EventControllerMotion()
    motion.connect(
        "motion", lambda _c, x, y: log(f"motion connector={connector} x={x:.1f} y={y:.1f}")
    )
    win.add_controller(motion)

    click = Gtk.GestureClick()
    click.set_button(0)

    def on_pressed(gesture, _n, x, y):
        log(f"click connector={connector} button={gesture.get_current_button()} x={x:.1f} y={y:.1f}")
        if EXIT_ON_CLICK:
            GLib.timeout_add(300, app.quit)

    click.connect("pressed", on_pressed)
    win.add_controller(click)

    win.fullscreen_on_monitor(monitor)
    win.present()


def on_activate(app):
    display = Gdk.Display.get_default()
    monitors = display.get_monitors()
    log(f"monitors: {monitors.get_n_items()}")
    for i in range(monitors.get_n_items()):
        make_window(app, monitors.get_item(i), i)
    GLib.timeout_add_seconds(int(os.environ.get("DA_OVERLAY_SECONDS", "60")), app.quit)
    log("ready")


app = Gtk.Application(application_id="me.dusansimic.DisplayAlignment.OverlayCheck")
app.connect("activate", on_activate)
sys.exit(app.run([sys.argv[0]]))
