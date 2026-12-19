# P0 spike report (headless Mutter, level L2)

Status: steps a to e work in the headless container. The ThinkPad run (L4) and the Shell "Keep changes?" test (L3, VM) are open. For L3 see `docs/spike-vm.md`.

## Versions

| Item | Version |
| --- | --- |
| Mutter (headless, in container) | 50.6 |
| GTK | 4.22.5 (Fedora 44) |
| gtk4-rs crate | 0.11.5 (feature `v4_10`) |
| zbus | 6.7.0 (async only; there is no `blocking` module) |
| Rust | 1.100.1 (Fedora package `rust`, `cargo`, `clippy`, `rustfmt`) |
| Image | `localhost/da-headless:f44` (Fedora 44) |

Rust comes from Fedora packages in the image. It needs no network at run time and it matches the distro GTK.

## Results

| Step | Result | Evidence |
| --- | --- | --- |
| Image and mise tasks (`headless:build/up/down/exec`, `dump`) | Works | `mise run headless:up` prints `ready: da-headless-<id>` in about 5 s |
| `da-spike state` / `--json` (typed GetCurrentState + `ApplyMonitorsConfigAllowed`) | Works | `tests/fixtures/headless-2mon.json` |
| a. 3 monitors, one at scale 1.25 | Works | `tests/fixtures/headless-3mon-scaled.json` (Meta-2 1920x1080 at 1.25 gives logical 1536x864) |
| b. `shift Meta-1 0 220 --method verify` | Works, layout not changed | state after: Meta-1 still at y=0 |
| b. `shift Meta-1 0 220 --method persistent` | Works | state after: Meta-1 at (2560, 220) |
| b. Invalid gap (+10 px in x), sent with `--no-validate` | Mutter error | see below |
| c. `overlays --seconds 6` | Works | `OK Meta-0`, `OK Meta-1`, `OK Meta-2` (3 monitors) |
| d. Pointer injection (RemoteDesktop + ScreenCast) | Works, with one quirk | `motion`/`click` lines on the right connector (see below) |
| e. Screenshot per monitor (ScreenCast + `pipewiresrc` + `pngenc`) | Works | `docs/spike-assets/headless-Meta-{0,1,2}.png`, crosshair and connector label visible |
| Unit tests for `validate()` | 11 pass | `cargo test` in `spike/` |
| `cargo fmt --check`, `cargo clippy -- -D warnings` | Clean | |

### Exact error strings from Mutter

- Gap (Meta-1 moved 10 px away from Meta-0): `org.freedesktop.DBus.Error.InvalidArgs: Logical monitors not adjacent`
- Overlap (Meta-1 moved 100 px left into Meta-0): the same string, `Logical monitors not adjacent`. Mutter does not report a separate overlap error here.
- From the earlier manual check: `Invalid logical monitor position (2560, -220)` (min x and min y rule).

The local `validate()` reports all of these separately. It gave the same accept/reject result as Mutter in each case tried.

### Facts seen

- `serial` does not change after an apply. It changes only on hotplug. Use the serial from the same `GetCurrentState` call that you base the layout on.
- `verify` (method 0) changes nothing. `persistent` (2) changes the layout at once. In headless Mutter there is no "Keep changes?" dialog, because the Shell shows it, not Mutter.
- With scale 1.25 and `layout-mode` 1 the logical size is `round(w / scale)`. GTK reports `monitor.scale_factor()` = 2 for that monitor (integer ceil). The real scale must come from DisplayConfig, not from GDK.
- GDK `monitor.connector()` returns `Meta-N`, the same name as in DisplayConfig. `monitor_at_surface()` gives the wanted monitor for `fullscreen_on_monitor()` on every monitor tested.
- Pointer injection: `NotifyPointerMotionAbsolute(stream_path, x, y)` uses the stream (physical mode pixel) coordinates. On the 1.25 monitor, `(100, 100)` arrived as local window coordinates `(80, 80)`. So the test helper must divide by the scale. `NotifyPointerButton(272, true/false)` gives `click` lines.
- Quirk: the first absolute motion of a new RemoteDesktop session is lost (no `enter`, no `motion`). Send one dummy move first.
- Stream node ids come from the `PipeWireStreamAdded` signal on the Stream object, before `Start()` is not enough; wait about 1 s after `Start()`.

## What works for automated tests in CI

- Real D-Bus API with the real Mutter layout rules (`GetCurrentState`, `ApplyMonitorsConfig` verify, temporary, persistent).
- Any number of virtual monitors and sizes via `DA_VIRTUAL_MONITORS`. Scale changes through `ApplyMonitorsConfig`.
- Overlay windows on the right monitor (`monitor_at_surface` check).
- Pointer input with exact positions per monitor, and screenshots per monitor (for visual checks and for docs).
- Needs: Fedora 44 container, `--cpus 4`, no `/dev/dri`, software rendering (`GSK_RENDERER=cairo`, `LIBGL_ALWAYS_SOFTWARE=1`, set by the entrypoint). Rootless podman is enough.

## What must be tested elsewhere

- The GNOME Shell "Keep changes?" dialog and "Revert": L3 (VM), see `docs/spike-vm.md`. Headless Mutter has no Shell.
- Real hardware: dock hotplug, physical monitor names (`DP-1`, `eDP-1`), EDID vendor/product/serial, real scales and transforms, HiDPI laptop panel: L4 (ThinkPad).
- Fullscreen overlay behaviour with the real Shell (top bar, dash, overview): L3 and L4.
- `layout-mode` 2 (physical): the model supports it, but no machine with it was tried.

## Recommendations for P1 and P2

- Use `zbus` 6 async with the `#[zbus::proxy]` macro. Use `zbus::block_on` or run the proxy on the glib main context; do not mix a second runtime with GTK.
- Keep `model.rs` (state types plus `validate`, `normalize`, `logical_size`) as the base of the core crate. It has no GTK or D-Bus dependency. Use the JSON fixtures as test input. Add a `Deserialize`-based mock for D-Bus tests.
- Always send the current mode id of each monitor, scale, transform and primary unchanged. This worked in all tests.
- Always run `verify` (method 0) before `temporary` (1). After the apply, read the state again and compare it with the wanted layout.
- Get the real scale from DisplayConfig. Convert overlay local coordinates to layout coordinates with the logical monitor position and size, not with `scale_factor()`.
- Overlay windows: add `enter` handling next to `motion`. A pointer that is already inside a window when it opens gives only `enter`.
- Create the integration test helper from `spike/tools/mutter_remote.py` (inject move/click, screenshot). Handle the lost first motion.
- Add a CI job `integration` that builds the image (cache the layers) and runs `mise run headless:exec -- cargo test --features integration`.

## ThinkPad run

Needs: Fedora 44 or newer with GNOME, a GNOME Wayland session, GTK 4.10 or newer. Build the binary in the f44 container (the host has no gtk4-devel), then copy it out. A binary built in the container links against Fedora 44 libraries, so it runs on Fedora 44+ only.

```sh
cd display-alignment            # with the dock and external monitors connected
mise run headless:build
mise run headless:up
mise run headless:exec -- bash -c 'cd spike && cargo build --release -j 4'
podman cp da-headless-$DA_WORKTREE_ID:/cargo-target/release/da-spike ./da-spike
mise run headless:down

# 1. Raw D-Bus dump (fixture)
mise run dump > tests/fixtures/thinkpad-dock.txt

# 2. Typed state as JSON (fixture)
./da-spike state --json > tests/fixtures/thinkpad-dock.json
./da-spike state

# 3. Overlays: one window per monitor, move the mouse, click, press Esc to stop early
./da-spike overlays --seconds 30 | tee tests/fixtures/thinkpad-overlays.log
```

Look for: `OK <connector>` on every monitor (a `MISMATCH` line is a failure), `motion` lines with the right connector, and the connector names in `overlays` equal to the ones in `state`.

Optional, safe test of the apply path (`verify` changes nothing):

```sh
./da-spike shift <connector> 0 50 --method verify
```
