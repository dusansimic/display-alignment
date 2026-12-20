#!/bin/bash
# SPDX-License-Identifier: BSD-2-Clause
# Start session bus, PipeWire and headless Mutter with virtual monitors.
set -euo pipefail

export XDG_RUNTIME_DIR=/run/da-runtime
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=wayland
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
export WAYLAND_DISPLAY=wayland-0
export GSK_RENDERER=cairo
export LIBGL_ALWAYS_SOFTWARE=1

dbus-daemon --session --fork --address="$DBUS_SESSION_BUS_ADDRESS" --print-pid >/dev/null

# PipeWire is needed only for screenshots (ScreenCast); the CI integration job runs without it.
if command -v pipewire >/dev/null && command -v wireplumber >/dev/null; then
  pipewire >/tmp/pipewire.log 2>&1 &
  sleep 1
  wireplumber >/tmp/wireplumber.log 2>&1 &
fi

args=(--headless --wayland --no-x11 --wayland-display "$WAYLAND_DISPLAY")
for m in ${DA_VIRTUAL_MONITORS:-2560x1440 1920x1200}; do
  args+=(--virtual-monitor "$m")
done

# Environment file for `da exec`.
cat >/run/da-env <<ENV
export XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR
export DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
export WAYLAND_DISPLAY=$WAYLAND_DISPLAY
export XDG_SESSION_TYPE=wayland
export GSK_RENDERER=cairo
export LIBGL_ALWAYS_SOFTWARE=1
ENV

exec mutter "${args[@]}" 2>&1
