#!/usr/bin/env python3
# SPDX-License-Identifier: BSD-2-Clause
"""Drive headless Mutter through RemoteDesktop + ScreenCast (pointer input and screenshots).

Usage:
  mutter_remote.py CONNECTORS ACTION [ACTION ...]

  CONNECTORS  comma separated connectors to record, e.g. Meta-0,Meta-1
  ACTION      move:CONNECTOR:X:Y      absolute pointer motion (stream/monitor local coords)
              down | up | click       left button (BTN_LEFT = 272)
              shot:CONNECTOR:FILE     PNG of one frame of that monitor's stream
              key:NAME[+NAME]         key press and release, e.g. key:Up, key:Shift_L+Up, key:Escape
              scroll:STEPS            vertical wheel steps (positive: down)
              sleep:SECONDS
Example:
  mutter_remote.py Meta-0,Meta-1 move:Meta-1:100:200 click sleep:0.3 shot:Meta-1:/tmp/m1.png
"""
import subprocess
import sys
import time

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

BTN_LEFT = 272
KEYSYMS = {
    "Up": 0xFF52, "Down": 0xFF54, "Left": 0xFF51, "Right": 0xFF53,
    "Return": 0xFF0D, "Escape": 0xFF1B, "Shift_L": 0xFFE1,
    "Tab": 0xFF09, "Home": 0xFF50, "F5": 0xFFC2, "Control_L": 0xFFE3, "space": 0x20,
}
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
loop_ctx = GLib.MainContext.default()


def call(dest, path, iface, method, args=None, sig=None):
    return bus.call_sync(
        dest, path, iface, method, GLib.Variant(sig, args) if sig else None,
        None, Gio.DBusCallFlags.NONE, 10000, None,
    )


def pump(seconds):
    end = time.time() + seconds
    while time.time() < end:
        while loop_ctx.iteration(False):
            pass
        time.sleep(0.01)


def main():
    connectors = sys.argv[1].split(",")
    actions = sys.argv[2:]
    rd = "org.gnome.Mutter.RemoteDesktop"
    sc = "org.gnome.Mutter.ScreenCast"

    rd_path = call(rd, "/org/gnome/Mutter/RemoteDesktop", rd, "CreateSession").unpack()[0]
    rd_id = bus.call_sync(
        rd, rd_path, "org.freedesktop.DBus.Properties", "Get",
        GLib.Variant("(ss)", (rd + ".Session", "SessionId")), None,
        Gio.DBusCallFlags.NONE, 10000, None,
    ).unpack()[0]
    sc_path = call(
        sc, "/org/gnome/Mutter/ScreenCast", sc, "CreateSession",
        ({"remote-desktop-session-id": GLib.Variant("s", rd_id)},), "(a{sv})",
    ).unpack()[0]

    streams = {}  # connector -> [stream_path, node_id]
    for c in connectors:
        sp = call(sc, sc_path, sc + ".Session", "RecordMonitor", (c, {}), "(sa{sv})").unpack()[0]
        streams[c] = [sp, None]

        def on_added(_c, _s, _o, _i, _sig, params, conn=c):
            streams[conn][1] = params.unpack()[0]

        bus.signal_subscribe(sc, sc + ".Stream", "PipeWireStreamAdded", sp, None,
                             Gio.DBusSignalFlags.NONE, on_added)

    call(rd, rd_path, rd + ".Session", "Start")
    pump(1.0)
    for c, (sp, node) in streams.items():
        print(f"stream {c}: {sp} node={node}", flush=True)

    for a in actions:
        parts = a.split(":", 3)
        op = parts[0]
        if op == "move":
            _, c, x, y = parts
            call(rd, rd_path, rd + ".Session", "NotifyPointerMotionAbsolute",
                 (streams[c][0], float(x), float(y)), "(sdd)")
            print(f"injected move {c} {x} {y}", flush=True)
        elif op in ("down", "up", "click"):
            for state in {"down": [True], "up": [False], "click": [True, False]}[op]:
                call(rd, rd_path, rd + ".Session", "NotifyPointerButton",
                     (BTN_LEFT, state), "(ib)")
                pump(0.05)
            print(f"injected {op}", flush=True)
        elif op == "key":
            names = parts[1].split("+")
            for down, seq in ((True, names), (False, names[::-1])):
                for name in seq:
                    # A single character is its own keysym (for example `q`, `question`).
                    keysym = KEYSYMS.get(name) or (
                        ord(name) if len(name) == 1 else {"question": 0x3F, "slash": 0x2F}[name])
                    call(rd, rd_path, rd + ".Session", "NotifyKeyboardKeysym",
                         (keysym, down), "(ub)")
                    pump(0.03)
            print(f"injected key {parts[1]}", flush=True)
        elif op == "scroll":
            call(rd, rd_path, rd + ".Session", "NotifyPointerAxisDiscrete",
                 (0, int(parts[1])), "(ui)")
            print(f"injected scroll {parts[1]}", flush=True)
        elif op == "sleep":
            pump(float(parts[1]))
        elif op == "shot":
            _, c, f = parts
            node = streams[c][1]
            r = subprocess.run(
                ["gst-launch-1.0", "-q", "pipewiresrc", f"path={node}", "num-buffers=1",
                 "!", "videoconvert", "!", "pngenc", "!", "filesink", f"location={f}"],
                capture_output=True, text=True, timeout=60,
            )
            print(f"shot {c} -> {f} rc={r.returncode} {r.stderr.strip()[:300]}", flush=True)
        pump(0.1)

    call(rd, rd_path, rd + ".Session", "Stop")


if __name__ == "__main__":
    main()
