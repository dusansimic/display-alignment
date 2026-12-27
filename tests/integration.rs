// SPDX-License-Identifier: BSD-2-Clause
//! Level L2: the D-Bus layer against real headless Mutter (real DisplayConfig API and rules).
//!
//! These tests need the headless container and change its layout (they restore it at the end),
//! so they are `#[ignore]`d. Never run them against a real desktop session. Run them with:
//!
//! ```text
//! mise run headless:up
//! mise run test:integration
//! ```

mod common;

use common::run;
use display_alignment::apply::{ApplyError, ChangeStatus, align_and_apply, undo};
use display_alignment::cli::{DryRunArgs, dry_run_align};
use display_alignment::dbus::State;
use display_alignment::dbus::display_config::{self, DisplayConfigProxy, Method, read_state};
use display_alignment::layout::{Axis, Capture, Layout, LayoutError, Side, align, relation};
use futures_util::StreamExt;

async fn proxy() -> DisplayConfigProxy<'static> {
    let proxy = display_config::connect()
        .await
        .expect("cannot connect to the session bus");
    let state = read_state(&proxy)
        .await
        .expect("org.gnome.Mutter.DisplayConfig is not available: is headless Mutter running?");
    assert!(
        state
            .monitors
            .iter()
            .all(|m| m.connector().starts_with("Meta-")),
        "this test changes the layout and must run only on headless Mutter (Meta-N connectors), found {:?}",
        state
            .monitors
            .iter()
            .map(|m| m.connector())
            .collect::<Vec<_>>()
    );
    proxy
}

/// Apply a layout of the state and read the state back.
async fn apply(
    proxy: &DisplayConfigProxy<'_>,
    state: &State,
    layout: &Layout,
    method: Method,
) -> zbus::Result<()> {
    proxy
        .apply(state.serial, method, state.apply_args(layout).unwrap())
        .await
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn real_state_is_typed_and_valid() {
    run(async {
        let state = read_state(&proxy().await).await.unwrap();
        assert!(state.monitors.len() >= 2, "need two virtual monitors");
        assert_eq!(state.layout_mode(), 1);
        assert_eq!(state.apply_monitors_config_allowed, Some(true));
        assert!(state.monitors.iter().all(|m| m.current_mode().is_some()));
        let layout = Layout::from_state(&state).unwrap();
        assert_eq!(layout.validate(), Ok(()), "{layout:?}");
    });
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn no_change_apply_keeps_the_layout() {
    run(async {
        let proxy = proxy().await;
        let state = read_state(&proxy).await.unwrap();
        let layout = Layout::from_state(&state).unwrap();
        apply(&proxy, &state, &layout, Method::Verify)
            .await
            .unwrap();
        apply(&proxy, &state, &layout, Method::Temporary)
            .await
            .unwrap();
        let after = read_state(&proxy).await.unwrap();
        assert_eq!(Layout::from_state(&after), Ok(layout));
        for (a, b) in after.logical_monitors.iter().zip(&state.logical_monitors) {
            assert_eq!(
                (a.scale, a.transform, a.primary),
                (b.scale, b.transform, b.primary)
            );
        }
    });
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn worked_example_of_section_04_on_real_mutter() {
    run(async {
        let proxy = proxy().await;
        let original = read_state(&proxy).await.unwrap();
        let t = original.logical_monitors[0].monitors[0].connector.clone();
        let r = original.logical_monitors[1].monitors[0].connector.clone();

        // Make the reference scale 1.25, like eDP-1 in the example: 1920x1200 -> 1536x960.
        let mut scaled = original.clone();
        scaled.logical_monitors[1].scale = 1.25;
        let mut l = Layout::from_state(&original).unwrap();
        // Same position; the apply args take scale and size from the state.
        l.items[1].rect.w = 1536;
        // Monitors further right move with the narrower reference, to keep touching it.
        for item in l.items.iter_mut().skip(2) {
            item.rect.x -= 1920 - 1536;
        }
        apply(&proxy, &scaled, &l, Method::Temporary).await.unwrap();

        let state = read_state(&proxy).await.unwrap();
        let before = Layout::from_state(&state).unwrap();
        assert_eq!(state.logical_monitors[1].scale, 1.25);
        assert_eq!(before.validate(), Ok(()));
        let (rect_t, rect_r) = (before.items[0].rect, before.items[1].rect);
        assert_eq!((rect_t.x, rect_t.y, rect_t.w, rect_t.h), (0, 0, 2560, 1440));
        assert_eq!((rect_r.x, rect_r.w, rect_r.h), (2560, 1536, 960));

        // Reference crosshair at the center, guide line at 700: T.y' = 0 + 480 - 700 = -220.
        let capture = Capture {
            side: Side::Left,
            reference_pos: 480,
            target_pos: 700,
        };
        let after = align(&state, &t, &r, capture).unwrap();
        assert_eq!(after.positions()[..2], [(0, 0), (2560, 220)]);
        assert_eq!(after.validate(), Ok(()));

        // The dry run command logic says ok, and the layout is unchanged afterwards.
        let report = dry_run_align(
            &proxy,
            &DryRunArgs {
                target: t.clone(),
                reference: r.clone(),
                side: Side::Left,
                value: 700,
                reference_pos: None,
            },
        )
        .await
        .unwrap();
        assert!(report.is_ok(), "{}", report.text);
        assert_eq!(
            Layout::from_state(&read_state(&proxy).await.unwrap()).unwrap(),
            before
        );

        // Verify, then apply, and read the real result.
        apply(&proxy, &state, &after, Method::Verify).await.unwrap();
        let mut changed = proxy.receive_monitors_changed().await.unwrap();
        apply(&proxy, &state, &after, Method::Temporary)
            .await
            .unwrap();
        changed
            .next()
            .await
            .expect("MonitorsChanged expected after apply");
        let result = read_state(&proxy).await.unwrap();
        assert_eq!(
            Layout::from_state(&result).unwrap().positions(),
            after.positions()
        );
        assert_eq!(
            result.serial, state.serial,
            "serial must not change on apply"
        );

        // Restore the original layout (scale 1.0).
        let current = read_state(&proxy).await.unwrap();
        let args = original.current_apply_args().unwrap();
        proxy
            .apply(current.serial, Method::Temporary, args)
            .await
            .unwrap();
        let restored = read_state(&proxy).await.unwrap();
        assert_eq!(restored.logical_monitors, original.logical_monitors);
    });
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn local_validation_agrees_with_mutter() {
    run(async {
        let proxy = proxy().await;
        let state = read_state(&proxy).await.unwrap();
        let base = Layout::from_state(&state).unwrap();
        assert_eq!(
            base.positions()[1].1,
            base.positions()[0].1,
            "test expects two monitors side by side"
        );

        // The cases move the last (rightmost) monitor, which has no neighbor on its right.
        let last = base.items.len() - 1;
        let prev = last - 1;
        type Change = Box<dyn Fn(&mut Layout)>;
        let cases: Vec<(&str, Change, LayoutError)> = vec![
            (
                "gap",
                Box::new(move |l| l.items[last].rect.x += 10),
                LayoutError::NotConnected { index: last },
            ),
            (
                "overlap",
                Box::new(move |l| l.items[last].rect.x -= 100),
                LayoutError::Overlap { a: prev, b: last },
            ),
            (
                "corner",
                Box::new(move |l| {
                    l.items[last].rect.y = l.items[prev].rect.y + l.items[prev].rect.h
                }),
                LayoutError::NotConnected { index: last },
            ),
            (
                "offset",
                Box::new(|l| l.items.iter_mut().for_each(|i| i.rect.y -= 220)),
                LayoutError::NotAtOrigin {
                    min_x: 0,
                    min_y: -220,
                },
            ),
        ];
        for (name, change, local) in cases {
            let mut layout = base.clone();
            change(&mut layout);
            assert_eq!(layout.validate(), Err(local), "{name}");
            let err = apply(&proxy, &state, &layout, Method::Verify).await;
            assert!(err.is_err(), "Mutter must refuse the {name} layout");
            eprintln!("{name}: Mutter says {}", err.unwrap_err());
        }
        let err = apply(&proxy, &state, &base, Method::Verify).await;
        assert!(err.is_ok(), "{err:?}");
        // Two primaries: local error, and Mutter also refuses.
        let mut two = base.clone();
        two.items[last].primary = true;
        assert_eq!(two.validate(), Err(LayoutError::Primary { count: 2 }));
        assert!(apply(&proxy, &state, &two, Method::Verify).await.is_err());
    });
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn dry_run_command_line() {
    let state = run(async { read_state(&proxy().await).await.unwrap() });
    let t = state.logical_monitors[0].monitors[0].connector.clone();
    let r = state.logical_monitors[1].monitors[0].connector.clone();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_display-alignment"))
        .args(["--dry-run-align", &t, &r, "left", "100", "300"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("Verify (method 0): ok"), "{text}");
    assert!(text.contains("Local validation: ok"), "{text}");
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn apply_flow_and_undo_on_real_mutter() {
    run(async {
        let proxy = proxy().await;
        let original = read_state(&proxy).await.unwrap();
        let t = original.logical_monitors[0].monitors[0].connector.clone();
        let r = original.logical_monitors[1].monitors[0].connector.clone();
        let before = Layout::from_state(&original).unwrap();

        // The worked example of section 04: T.y' = 0 + 480 - 700 = -220, so the normalization
        // moves every other display down by 220.
        let capture = Capture {
            side: Side::Left,
            reference_pos: 480,
            target_pos: 700,
        };
        let change = align_and_apply(&proxy, &original, &t, &r, capture)
            .await
            .unwrap();
        let state = read_state(&proxy).await.unwrap();
        let mut expected = before.positions();
        for (i, p) in expected.iter_mut().enumerate() {
            if i != 0 {
                p.1 += 220;
            }
        }
        assert_eq!(Layout::from_state(&state).unwrap().positions(), expected);
        assert_eq!(
            (change.old, change.new, change.shift),
            ((0, 0), (0, -220), (0, 220))
        );
        assert_eq!(change.status(&state), ChangeStatus::Applied);

        // Undo puts the original layout back.
        undo(&proxy, &change).await.unwrap();
        let restored = read_state(&proxy).await.unwrap();
        assert_eq!(restored.logical_monitors, original.logical_monitors);
        assert_eq!(change.status(&restored), ChangeStatus::Reverted);
        // A second Undo is refused: the applied layout is not active any more.
        assert_eq!(
            undo(&proxy, &change).await.unwrap_err(),
            ApplyError::DisplaysChanged
        );

        // A layout that changed since the start is not touched.
        let mut moved = before.clone();
        moved.items[0].rect.y += 40;
        moved.normalize();
        // The target moved down (still touching the reference). The old start state is stale.
        apply(&proxy, &original, &moved, Method::Temporary)
            .await
            .unwrap();
        let err = align_and_apply(&proxy, &original, &t, &r, capture)
            .await
            .unwrap_err();
        assert_eq!(err, ApplyError::DisplaysChanged);

        // Restore the original layout.
        let current = read_state(&proxy).await.unwrap();
        proxy
            .apply(
                current.serial,
                Method::Temporary,
                original.current_apply_args().unwrap(),
            )
            .await
            .unwrap();
        let restored = read_state(&proxy).await.unwrap();
        assert_eq!(restored.logical_monitors, original.logical_monitors);
    });
}

#[test]
#[ignore = "needs headless Mutter, see the module docs"]
fn align_to_all_four_sides_on_real_mutter() {
    run(async {
        let proxy = proxy().await;
        let original = read_state(&proxy).await.unwrap();
        // With a third display, a move to another side may disconnect or overlap it.
        if original.logical_monitors.len() > 2 {
            return;
        }
        let t = original.logical_monitors[0].monitors[0].connector.clone();
        let r = original.logical_monitors[1].monitors[0].connector.clone();
        let before = Layout::from_state(&original).unwrap();
        let (target, reference) = (before.items[0].rect, before.items[1].rect);

        for side in [Side::Left, Side::Right, Side::Above, Side::Below] {
            // The lines are in the middle of both displays on the free axis.
            let (reference_pos, target_pos) = match side.free_axis() {
                Axis::X => (reference.w / 2, target.w / 2),
                Axis::Y => (reference.h / 2, target.h / 2),
            };
            let capture = Capture {
                side,
                reference_pos,
                target_pos,
            };
            let expected = align(&original, &t, &r, capture).unwrap();
            assert_eq!(expected.validate(), Ok(()), "{side:?}");

            let change = align_and_apply(&proxy, &original, &t, &r, capture)
                .await
                .unwrap();
            let state = read_state(&proxy).await.unwrap();
            let after = Layout::from_state(&state).unwrap();
            assert_eq!(after.positions(), expected.positions(), "{side:?}");
            assert_eq!(
                relation(&after.items[0].rect, &after.items[1].rect),
                Some(side),
                "{side:?}"
            );
            let (x, y) = (change.new.0 + change.shift.0, change.new.1 + change.shift.1);
            assert_eq!(after.positions()[0], (x, y), "{side:?}");
            assert_eq!(change.status(&state), ChangeStatus::Applied);

            undo(&proxy, &change).await.unwrap();
            let restored = read_state(&proxy).await.unwrap();
            assert_eq!(
                restored.logical_monitors, original.logical_monitors,
                "{side:?}"
            );
        }

        // Make sure that the original layout is back, whatever happened above.
        let current = read_state(&proxy).await.unwrap();
        proxy
            .apply(
                current.serial,
                Method::Temporary,
                original.current_apply_args().unwrap(),
            )
            .await
            .unwrap();
        let restored = read_state(&proxy).await.unwrap();
        assert_eq!(restored.logical_monitors, original.logical_monitors);
    });
}
