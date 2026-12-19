#!/usr/bin/python3
"""Send absolute pointer input to the test VM through QMP (input-send-event).

usage: geometry-lines | pointer.py move|click HEAD X Y [button]

HEAD is the virtio-gpu head (0 = Virtual-1, 1 = Virtual-2, ...). X, Y are
pixels inside that head, as seen in the head screenshot. QEMU maps the absolute
tablet axes (0..32767) over the whole desktop, not per head, so the position is
converted with the monitor layout (stdin, from displayconfig.py geometry).
Env: DA_DOM = libvirt domain name.
"""
import json
import os
import subprocess
import sys
import time

action, head, x, y = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4])
button = sys.argv[5] if len(sys.argv) > 5 else "left"
dom = os.environ["DA_DOM"]

mons = {}
for line in sys.stdin:
    parts = line.split()
    if len(parts) == 6:
        mons[parts[0]] = [float(v) for v in parts[1:]]
conn = f"Virtual-{head + 1}"
if conn not in mons:
    sys.exit(f"no monitor {conn} in layout: {sorted(mons)}")
mx, my, _mw, _mh, scale = mons[conn]
min_x = min(m[0] for m in mons.values())
min_y = min(m[1] for m in mons.values())
width = max(m[0] + m[2] for m in mons.values()) - min_x
height = max(m[1] + m[3] for m in mons.values()) - min_y
gx = mx + x / scale
gy = my + y / scale


def qmp(events):
    cmd = {"execute": "input-send-event", "arguments": {"head": head, "events": events}}
    out = subprocess.run(
        ["virsh", "-c", "qemu:///session", "qemu-monitor-command", dom, json.dumps(cmd)],
        check=True, capture_output=True, text=True,
    ).stdout
    if '"error"' in out:
        sys.exit(out)


def axis(name, value):
    return {"type": "abs", "data": {"axis": name, "value": value}}


qmp([
    axis("x", int((gx - min_x + 0.5) * 32767 / width)),
    axis("y", int((gy - min_y + 0.5) * 32767 / height)),
])
print(f"{action}: head {head} ({conn}) local ({x:g},{y:g}) -> global ({gx:g},{gy:g}) of {width:g}x{height:g}")
if action == "click":
    time.sleep(0.3)
    qmp([{"type": "btn", "data": {"down": True, "button": button}}])
    time.sleep(0.1)
    qmp([{"type": "btn", "data": {"down": False, "button": button}}])
