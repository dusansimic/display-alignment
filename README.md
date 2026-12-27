# Display Alignment

Display Alignment is a GNOME app that lines up the screens of a multi-monitor setup. You pick a reference display and a display to move. The app shows a guide line on both displays. You move the line across the gap and click once. The app then sets the position of the display, so the screens meet at the height you chose.

It is written in Rust with GTK 4 and libadwaita. It needs a GNOME session (Mutter, GNOME 50 or newer is tested).

![Main window](data/screenshots/main-window.png)

| Overlay on the display to align | After the change |
| --- | --- |
| ![Overlay](data/screenshots/target-overlay.png) | ![Applied](data/screenshots/applied.png) |

## Why this app exists

Two displays with a different pixel density (for example 1080p and 1440p, or two different scale factors) are only continuous at one height. GNOME Settings lets you drag the displays with the mouse, so a perfect match is hard to get. With Display Alignment you choose the height (the center of the reference display by default, or any height you drag the blue line to), and the app calculates the exact position.

## How it works

1. The app reads the display layout from `org.gnome.Mutter.DisplayConfig` on the session bus (`GetCurrentState`). Mutter is the compositor of GNOME Shell.
2. It draws a layout preview and opens full-screen overlay windows with a guide line on the two displays.
   The overlay on the display to align has four boxes, one on each edge. The box that you use is the edge of this display that will touch the reference. It also sets the side: the bottom box puts the display above the reference, the top box puts it below, the right box puts it left of the reference, and the left box puts it right of the reference. Each box shows its side. The displays do not need to share an edge before you start.
3. When you click, it calculates the new layout. The display to align moves to the chosen side, and the guide lines meet. All other displays keep their positions. If the result overlaps a display or leaves one apart, the app refuses it and tells you why. The app checks the layout locally and asks Mutter to verify it (`ApplyMonitorsConfig` with method 0, which changes nothing).
4. It then applies the layout with `ApplyMonitorsConfig` (persistent). GNOME Shell shows its own "Keep changes?" dialog with a 20 second timer. "Keep Changes" keeps the layout. "Revert Settings", or no answer, brings the old layout back. The app detects a revert and shows it.
5. "Undo" in the window applies the old layout again, with the same dialog.

The app does not store a configuration file. GNOME keeps the layout.

## Flatpak permission

The Flatpak has these permissions:

| Permission | Reason |
| --- | --- |
| `--socket=wayland` | Show the window and the overlays. |
| `--device=dri` | GPU rendering of the GTK 4 window. |
| `--talk-name=org.gnome.Mutter.DisplayConfig` | Read and change the display layout. |

There is no portal for the display layout. `org.gnome.Mutter.DisplayConfig` is the only interface that can set the position of a monitor, and GNOME Settings uses the same one. Without the permission, the app can not work. The permission is limited to this one bus name: the app has no access to the rest of the session bus, to your files or to the network.

## Install

### Flathub

Not yet. The app is not published on Flathub. See [docs/flathub.md](docs/flathub.md) for the plan.

### GitHub Release bundle

1. Download the bundle for your CPU (`display-alignment-<version>-x86_64.flatpak` or `...-aarch64.flatpak`) and `SHA256SUMS` from the [latest release](https://github.com/dusansimic/display-alignment/releases).
2. Check the file: `sha256sum -c SHA256SUMS --ignore-missing`.
3. Install it: `flatpak install --user ./display-alignment-<version>-x86_64.flatpak`. The GNOME 51 runtime comes from Flathub, so Flathub must be set up as a remote.
4. Run it from the Activities overview, or with `flatpak run me.dusansimic.DisplayAlignment`.

Release candidates (`-rc.N`) are marked as "Pre-release" on GitHub.

## Build from source

The development tools come from [mise](https://mise.jdx.dev/). You also need these system packages (Fedora names): `gtk4-devel libadwaita-devel glib2-devel gcc git dbus-daemon desktop-file-utils appstream python3-gobject gettext`.

```sh
mise install            # Rust, Meson, Ninja, uv, cargo-deny, git-cliff, actionlint, ...
mise run build          # blueprint-compiler, Meson setup and build (development profile)
mise run dev            # run the build (needs a GNOME session)
mise tasks              # all tasks
```

Flatpak builds need `flatpak` and `flatpak-builder` with the GNOME 51 runtime and SDK and the Rust SDK extension:

```sh
mise run flatpak          # Devel Flatpak, installed for the user (id me.dusansimic.DisplayAlignment.Devel)
mise run flatpak:release  # release Flatpak (id me.dusansimic.DisplayAlignment), into _flatpak/release-build
mise run bundle           # single-file .flatpak of the Devel build into _dist/
```

The version comes from the git tag only (see "Releases"). A build between tags reports a version like `0.1.0-5-gabc1234`. A build without git reports `0.0.0-dev`.

## Development and tests

| Task | What it does |
| --- | --- |
| `mise run lint` | rustfmt, clippy (warnings are errors), blueprint format, blueprint-compiler pin check. |
| `mise run test` | Unit tests and the mock Mutter tests (`tests/mock_mutter.rs`) in a private D-Bus session. |
| `mise run test:integration` | The same D-Bus layer against a real headless Mutter with virtual monitors, in a container (`build-aux/headless/`). Build the image first: `mise run headless:build`. |
| `mise run coverage` | Line coverage. The layout code must stay at 90 % or more. |
| `mise run validate` | `appstreamcli validate` and `desktop-file-validate`. |
| `mise run deny` | `cargo deny check`: licenses, advisories, banned crates. |
| `mise run sources:check` | Fails when `build-aux/cargo-sources.json` does not match `Cargo.lock`. Run `mise run sources:gen` to update it. |
| `actionlint` | Lint the GitHub workflows. |

`mise run dump` prints the display layout that Mutter reports. Commits follow [Conventional Commits](https://www.conventionalcommits.org/), because the release notes and the next version come from them.

## Releases

A pushed annotated tag makes a release. No file in the repository contains the version.

```sh
mise run tag                 # next version from the commits; opens the tag message in your editor; never pushes
git push origin v0.1.0       # starts .github/workflows/release.yml
```

Only two tag forms exist: `vX.Y.Z` (stable) and `vX.Y.Z-rc.N` (release candidate). The workflow checks the tag, runs CI, builds the Flatpak bundles for x86_64 and aarch64 and creates the GitHub Release with `SHA256SUMS` and the notes. The full checklist is in [docs/releasing.md](docs/releasing.md). The GitHub settings that protect `main` and the tags are in [docs/github-settings.md](docs/github-settings.md).

## License

BSD-2-Clause. See [LICENSE](LICENSE). Copyright 2026 Dušan Simić.
