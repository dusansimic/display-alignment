# Spike: L3 VM test environment (full GNOME Shell, 3 displays)

> **Dropped on 2026-12-20.** The VM test path (L3) is no longer used, and its tooling (`.mise/tasks/vm/`, `build-aux/vm/`) was removed. Two fresh installs on the ThinkPad stopped during the package download. Full GNOME Shell tests are now manual: see `docs/manual-tests.md`. This file stays as the record of the P0 results.

Result: works. Fedora 45 Workstation, GNOME Shell 51.0, Mutter 51.0, 3 monitors, no viewer client, fully scriptable.

## Build

- `mise run vm:create` (idempotent). virt-install on `qemu:///session` (system mode needs polkit), installer tree
  `https://download.fedoraproject.org/pub/fedora/linux/releases/45/Everything/x86_64/os/`, kickstart
  `build-aux/vm/ks.cfg` injected with `--initrd-inject` (`inst.ks=file:/ks.cfg inst.text`). The SSH key is substituted
  for `@SSH_PUBKEY@` into `.vm/ks.cfg`.
- Unattended install worked on the first successful attempt: 13 min (`@^workstation-product-environment`, 10 GB used of the 40 GB thin qcow2). Boot to GNOME session about 25 s.
- VM: 4 vCPU, 8 GB, q35/SeaBIOS, `virtio-vga` with `heads=3`, VNC on 127.0.0.1 (auto port, never connected), USB tablet, SSH via QEMU user networking `hostfwd=tcp:127.0.0.1:<free port>-:22` (port in `.vm/ssh-port`, added with `--qemu-commandline`).
- User `tester` / password `tester`, sudo without password, GDM auto login (Wayland), key `.vm/id_ed25519`.
- Domain name `da-gnome-$DA_WORKTREE_ID`.
- Problems met during create:
  1. `Permission denied` on the qcow2: the project dir was relabeled `container_file_t:cNNN,cMMM` (by `podman -v ...:Z` of the headless task) and libvirt session mode confines QEMU with SELinux. Fix: `--seclabel type=none,model=selinux`. Note: the `:Z` relabel of the whole project root is a side effect; prefer `:z` or a mount of a sub directory.
  2. `PCI: slot 1 function 0 not available for virtio-vga`: the extra virtio-net device took slot 1. Fix: `bus=pcie.0,addr=0x1e`.

## Multi display: what was tried

| Approach | Result |
| --- | --- |
| (a) `--video virtio,heads=3` + VNC, no client | Guest has 3 DRM connectors, but `Virtual-2/3` are `disconnected`. QEMU enables heads 2+ only when a UI client sends UI info (`dpy_set_ui_info`). Mutter saw 1 monitor. |
| (a2) write `on` to `/sys/class/drm/card0-Virtual-N/status` at run time | Connector becomes `connected`, but Mutter did not pick it up (no hotplug event). |
| (a3) kernel argument `video=Virtual-2:1280x800e video=Virtual-3:1280x800e` (`grubby`) | WORKS. Mutter sees 3 monitors after boot, no client. Put in `ks.cfg` `%post`. |
| (b) `max_outputs` / `edid` via qemu:commandline | Not needed (`heads=3` sets `max_outputs=3`). Not tested further. |
| (c) `-display dbus` (`SetUIInfo`) | Not tested: `qemu-ui-dbus` is not installed on the host. |

Forced connectors have no EDID, so Mutter picks 5120x2160 with scale 2.67 for Virtual-2/3. The baseline layout is therefore fixed with
`~/.config/monitors.xml` (in `ks.cfg`): Virtual-1 1280x800 at 0,0 (primary), Virtual-2 1920x1080 at 1280,0, Virtual-3 1280x1024 at 3200,0, scale 1, layout-mode `logical` (1).
(Verified after reboot with the file created by a "Keep Changes" click. The copy inside `ks.cfg` itself was not checked with a fresh install.)

## Tasks (`.mise/tasks/vm/`) and helpers (`build-aux/vm/`)

`create`, `start` (waits for SSH + gnome-shell), `stop`, `ssh` (one arg = shell string, several args = quoted argv), `session-exec`, `screenshot -- [prefix]` (PNG per head; `virsh screenshot --screen N` already returns PNG), `move`/`click -- HEAD X Y`, `destroy`.
Helpers: `lib.sh`, `displayconfig.py` (run in the VM over stdin: `session-exec -- python3 - state|geometry|apply METHOD SPEC < build-aux/vm/displayconfig.py`), `pointer.py`, `overlay-check.py`.

Pointer finding: `input-send-event` with `head` does NOT map the coordinates to that head. The tablet axes 0..32767 cover the bounding box of the whole desktop (here 4480x1080). `vm:click` therefore reads the layout (`displayconfig.py geometry`) and converts head-local pixels (as in the head screenshot) to the global axis value. Accuracy is about 1 px (0.4 px seen). Head N = connector `Virtual-(N+1)`.

## Results

a. `tests/fixtures/vm-gnome.txt` (GetCurrentState, baseline layout). gnome-shell 51.0-1.fc45, mutter 51.0-1.fc45, kernel 7.2.11. 3 monitors `Virtual-1/2/3` (vendor RHT, product "QEMU Monitor", serial 0x00000000), layout-mode 1 (logical), `supports-changing-layout-mode` true. 23-24 modes each. Serial is 1.

b. Persistent `ApplyMonitorsConfig` (method 2) moving Virtual-3 from (3200,0) to (0,800) (edges touch, min 0,0): the dialog appears, title "Keep these display settings?", text "Settings changes will revert in N seconds", buttons "Revert Settings" / "Keep Changes". It appears on ONE monitor only, the one with the pointer (Virtual-2); the other heads are dimmed. Evidence: `docs/spike-assets/keep-settings-dialog.png` (head 1, 15 s left).

c. All three paths confirmed with `GetCurrentState`/`displayconfig.py state`:
   - click "Revert Settings" (head 1, 882,588): layout reverted to Virtual-3 at (3200,0).
   - no click, 20 s: reverted to Virtual-3 at (3200,0).
   - click "Keep Changes" (head 1, 1035,588): Virtual-3 stays at (0,800), and also after 22 s; `~/.config/monitors.xml` written.
   The timeout is 20 s. The clicks work because `ApplyMonitorsConfig` returns immediately, the dialog is up after about 2 s.

d. `build-aux/vm/overlay-check.py`: 3 fullscreen GTK4 windows via `fullscreen_on_monitor`, one per `GdkMonitor` (connectors Virtual-1/2/3, geometry matches). `vm:click -- 1 100 200` printed `click connector=Virtual-2 button=1 x=100.4 y=200.5`; motion events were also correct for all 3 heads (e.g. `vm:move -- 2 640 512` maps to Virtual-3). Evidence: `docs/spike-assets/overlays-3-heads.png` (screenshots do not show the cursor).

## Open risks

- Forced connectors are a kernel workaround, not real hotplug: no EDID, no hotplug testing. Real hotplug would need `qemu-ui-dbus` or a SPICE/VNC client.
- The dialog shows on the monitor with the pointer; an app test must not assume the primary monitor.
- After the first login GNOME may show the Overview (seen once on first boot); `monitors.xml` baseline avoids layout drift, not Overview.
- GNOME 51 is new: Shell strings may change between releases ("Keep these display settings?").
- `ks.cfg` was last changed after the install (grubby + monitors.xml are not tested from a fresh install); the installed VM got the same state manually.
- Software rendering in the guest (MESA warnings: no zink/GL), slow but sufficient.
- The VM name uses the worktree id, but disk (10 GB, up to 40) lives in each worktree's `.vm/`.
