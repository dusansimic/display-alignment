#!/usr/bin/python3
"""Small org.gnome.Mutter.DisplayConfig helper, runs inside the VM session.

  displayconfig.py state
  displayconfig.py geometry                  lines: connector x y logical_w logical_h scale
  displayconfig.py apply METHOD SPEC       METHOD: 0 verify, 1 temporary, 2 persistent
      SPEC = "Virtual-1@1280x800:0,0 Virtual-2@1280x800:1280,0"  (first is primary)
Exit code 0 on success. Prints the layout after the call.
"""
import sys

from gi.repository import Gio, GLib

BUS, PATH, IFACE = (
    "org.gnome.Mutter.DisplayConfig",
    "/org/gnome/Mutter/DisplayConfig",
    "org.gnome.Mutter.DisplayConfig",
)


def proxy():
    return Gio.DBusProxy.new_for_bus_sync(
        Gio.BusType.SESSION, Gio.DBusProxyFlags.NONE, None, BUS, PATH, IFACE, None
    )


def get_state(p):
    return p.call_sync("GetCurrentState", None, Gio.DBusCallFlags.NONE, -1, None).unpack()


def current_mode(modes):
    for m in modes:
        if m[6].get("is-current"):
            return m
    return None


def show(state):
    serial, monitors, logical, props = state
    print(f"serial={serial} layout-mode={props.get('layout-mode')}")
    for (conn, vendor, product, _s), modes, _p in monitors:
        cm = current_mode(modes)
        print(f"  monitor {conn}: current={cm[0] if cm else None} modes={len(modes)}")
    for x, y, scale, transform, primary, mons, _p in logical:
        print(f"  logical x={x} y={y} scale={scale} transform={transform} primary={primary} {[m[0] for m in mons]}")


def apply(method, spec):
    p = proxy()
    serial, monitors, _logical, _props = get_state(p)
    by_conn = {m[0][0]: m for m in monitors}
    lms = []
    for i, item in enumerate(spec.split()):
        head, pos = item.split(":")
        conn, size = head.split("@")
        w, h = (int(v) for v in size.split("x"))
        x, y = (int(v) for v in pos.split(","))
        modes = [m for m in by_conn[conn][1] if m[1] == w and m[2] == h]
        if not modes:
            sys.exit(f"{conn}: no {size} mode")
        modes.sort(key=lambda m: (not m[6].get("is-current", False), not m[6].get("is-preferred", False), -m[3]))
        lms.append((x, y, 1.0, 0, i == 0, [(conn, modes[0][0], {})]))
    args = GLib.Variant("(uua(iiduba(ssa{sv}))a{sv})", (serial, method, lms, {}))
    p.call_sync("ApplyMonitorsConfig", args, Gio.DBusCallFlags.NONE, -1, None)
    show(get_state(p))


def geometry():
    _serial, monitors, logical, _props = get_state(proxy())
    modes = {m[0][0]: current_mode(m[1]) for m in monitors}
    for x, y, scale, _t, _primary, mons, _p in logical:
        cm = modes[mons[0][0]]
        print(mons[0][0], x, y, round(cm[1] / scale), round(cm[2] / scale), scale)


if __name__ == "__main__":
    if sys.argv[1] == "geometry":
        geometry()
    elif sys.argv[1] == "state":
        show(get_state(proxy()))
    elif sys.argv[1] == "apply":
        apply(int(sys.argv[2]), sys.argv[3])
    else:
        sys.exit(__doc__)
