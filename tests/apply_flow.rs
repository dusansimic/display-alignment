// SPDX-License-Identifier: BSD-2-Clause
//! The apply flow (align, validate, re-read, verify, apply, undo) against the mock Mutter.

mod common;

use common::{fixture, run, start};
use display_alignment::apply::{
    ApplyError, ChangeStatus, LastChange, align_and_apply, same_layout, undo,
};
use display_alignment::dbus::display_config::{Method, read_state};
use display_alignment::layout::{Capture, Layout, Side};

fn positions(state: &display_alignment::dbus::State) -> Vec<(i32, i32)> {
    Layout::from_state(state).unwrap().positions()
}

/// Section 04 of the plan: Meta-0 is the target, the guide line is at 700, the reference
/// crosshair at 480. T.y' = 0 + 480 - 700 = -220, and the normalization moves everything down.
const WORKED: Capture = Capture {
    side: Side::Left,
    reference_pos: 480,
    target_pos: 700,
};

fn methods(mock: &common::Fixture) -> Vec<u32> {
    mock.data
        .lock()
        .unwrap()
        .calls
        .iter()
        .map(|c| c.method)
        .collect()
}

#[test]
fn verify_then_persistent_apply_with_the_worked_example() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let start_state = read_state(&mock.proxy).await.unwrap();
        let change = align_and_apply(&mock.proxy, &start_state, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap();

        assert_eq!(methods(&mock), [0, 2], "verify first, then persistent");
        let calls = mock.data.lock().unwrap().calls.clone();
        assert_eq!(calls[0].serial, start_state.serial);
        assert_eq!(calls[0].logical_monitors, calls[1].logical_monitors);

        let after = read_state(&mock.proxy).await.unwrap();
        assert_eq!(positions(&after), [(0, 0), (2560, 220)]);
        assert_eq!(
            (change.old, change.new, change.shift),
            ((0, 0), (0, -220), (0, 220))
        );
        assert_eq!(
            change.summary(),
            "MetaVendor: y 0 \u{2192} \u{2212}220 (normalized: the other displays moved down 220 px)"
        );
        assert_eq!(change.status(&after), ChangeStatus::Applied);
    });
}

#[test]
fn no_normalization_note_when_nothing_moves() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        // Meta-1.y' = 0 + 500 - 280 = 220.
        let capture = Capture {
            side: Side::Right,
            reference_pos: 500,
            target_pos: 280,
        };
        let change = align_and_apply(&mock.proxy, &state, "Meta-1", "Meta-0", capture)
            .await
            .unwrap();
        assert_eq!(change.shift, (0, 0));
        assert_eq!(change.summary(), "MetaVendor: y 0 \u{2192} 220");
    });
}

#[test]
fn the_fresh_serial_is_used_and_a_serial_change_alone_is_not_stale() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let start_state = read_state(&mock.proxy).await.unwrap();
        mock.data.lock().unwrap().state.serial = start_state.serial + 5;
        align_and_apply(&mock.proxy, &start_state, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap();
        let calls = mock.data.lock().unwrap().calls.clone();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|c| c.serial == start_state.serial + 5));
    });
}

#[test]
fn a_changed_layout_cancels_without_apply() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let start_state = read_state(&mock.proxy).await.unwrap();
        // Someone moved a display in Settings after the start. The serial did not change.
        mock.data.lock().unwrap().state.logical_monitors[1].y = 100;
        let err = align_and_apply(&mock.proxy, &start_state, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap_err();
        assert_eq!(err, ApplyError::DisplaysChanged);
        assert!(methods(&mock).is_empty(), "no ApplyMonitorsConfig call");
    });
}

#[test]
fn local_validation_failure_sends_nothing() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        let far = Capture {
            side: Side::Right,
            reference_pos: 0,
            target_pos: 5000,
        };
        let err = align_and_apply(&mock.proxy, &state, "Meta-1", "Meta-0", far)
            .await
            .unwrap_err();
        assert!(matches!(err, ApplyError::NotAdjacent { .. }), "{err:?}");
        assert!(
            err.message().contains("would no longer touch"),
            "{}",
            err.message()
        );
        assert!(methods(&mock).is_empty());
        assert_eq!(read_state(&mock.proxy).await.unwrap(), state);
    });
}

#[test]
fn a_locked_configuration_sends_nothing() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        mock.data.lock().unwrap().apply_allowed = false;
        // Read the property first: the proxy caches it.
        let state = read_state(&mock.proxy).await.unwrap();
        let err = align_and_apply(&mock.proxy, &state, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap_err();
        assert_eq!(err, ApplyError::Locked);
        assert!(methods(&mock).is_empty());
    });
}

#[test]
fn undo_applies_the_old_layout_with_verify_first() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let original = read_state(&mock.proxy).await.unwrap();
        let change = align_and_apply(&mock.proxy, &original, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap();
        undo(&mock.proxy, &change).await.unwrap();

        assert_eq!(methods(&mock), [0, 2, 0, 2]);
        let after = read_state(&mock.proxy).await.unwrap();
        assert_eq!(positions(&after), positions(&original));
        assert!(same_layout(&after, &original));
        // Undo again is not possible: the applied layout is not active any more.
        assert_eq!(change.status(&after), ChangeStatus::Reverted);
        assert_eq!(
            undo(&mock.proxy, &change).await.unwrap_err(),
            ApplyError::DisplaysChanged
        );
        assert_eq!(methods(&mock).len(), 4);
    });
}

#[test]
fn undo_fails_cleanly_when_the_displays_changed() {
    run(async {
        let mock = start(fixture("headless-3mon-scaled")).await;
        let original = read_state(&mock.proxy).await.unwrap();
        let change = align_and_apply(&mock.proxy, &original, "Meta-0", "Meta-1", WORKED)
            .await
            .unwrap();
        assert_eq!(methods(&mock), [0, 2]);
        // A display was moved by someone else.
        mock.data.lock().unwrap().state.logical_monitors[2].y += 10;
        let err = undo(&mock.proxy, &change).await.unwrap_err();
        assert_eq!(err, ApplyError::DisplaysChanged);
        assert_eq!(methods(&mock), [0, 2], "no call for the undo");
        let now = read_state(&mock.proxy).await.unwrap();
        assert_eq!(change.status(&now), ChangeStatus::Changed);
        assert_eq!(change.row_text(ChangeStatus::Changed), None);
    });
}

#[test]
fn a_shell_revert_is_detected() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let original = read_state(&mock.proxy).await.unwrap();
        let change: LastChange =
            align_and_apply(&mock.proxy, &original, "Meta-0", "Meta-1", WORKED)
                .await
                .unwrap();
        // The Shell dialog reverts: Mutter applies the old config (the mock keeps the serial).
        mock.data.lock().unwrap().state = original.clone();
        let now = read_state(&mock.proxy).await.unwrap();
        assert_eq!(change.status(&now), ChangeStatus::Reverted);
        let text = change.row_text(ChangeStatus::Reverted).unwrap();
        assert!(text.starts_with("Change was reverted"), "{text}");
    });
}

#[test]
fn mutter_errors_map_to_user_texts() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        let call = |serial: u32, layout: Layout| {
            let args = state.apply_args(&layout).unwrap();
            let proxy = mock.proxy.clone();
            async move { proxy.apply(serial, Method::Verify, args).await.unwrap_err() }
        };
        let base = Layout::from_state(&state).unwrap();

        let stale = call(state.serial + 1, base.clone()).await;
        assert_eq!(
            ApplyError::from_dbus(&stale, "Meta-1"),
            ApplyError::DisplaysChanged
        );

        let mut gap = base.clone();
        gap.items[1].rect.x += 10;
        let err = call(state.serial, gap).await;
        assert_eq!(
            ApplyError::from_dbus(&err, "Meta-1"),
            ApplyError::NotAdjacent {
                display: "Meta-1".into()
            }
        );

        let mut offset = base.clone();
        offset.items.iter_mut().for_each(|i| i.rect.y += 5);
        let err = call(state.serial, offset).await;
        assert_eq!(ApplyError::from_dbus(&err, "Meta-1"), ApplyError::Origin);

        let mut primary = base;
        primary.items[0].primary = false;
        let err = call(state.serial, primary).await;
        assert_eq!(ApplyError::from_dbus(&err, "Meta-1"), ApplyError::Primary);

        mock.data.lock().unwrap().apply_allowed = false;
        let err = call(state.serial, Layout::from_state(&state).unwrap()).await;
        assert_eq!(ApplyError::from_dbus(&err, "Meta-1"), ApplyError::Locked);
    });
}

#[test]
fn every_error_has_a_text() {
    let names = vec!["Built-in".to_owned(), "DELL P2422H".to_owned()];
    let cases = [
        (
            ApplyError::NotAdjacent {
                display: "DELL P2422H".into(),
            },
            "Cannot align. With this offset, DELL P2422H would no longer touch the other displays. Move it closer in Settings first, or pick a smaller offset or another side.",
        ),
        (
            ApplyError::Overlap {
                a: "Built-in".into(),
                b: "DELL P2422H".into(),
            },
            "Cannot align. With this offset, Built-in would overlap DELL P2422H. Pick a different offset or another side.",
        ),
        (
            ApplyError::Origin,
            "Cannot align. The new layout does not start at the top-left corner. Nothing was changed.",
        ),
        (
            ApplyError::Primary,
            "Cannot align. The layout needs exactly one primary display. Nothing was changed.",
        ),
        (
            ApplyError::Locked,
            "Display configuration is locked. Your system does not allow apps to change display settings.",
        ),
        (
            ApplyError::DisplaysChanged,
            "Displays changed. A display was connected or removed. The alignment was cancelled.",
        ),
        (
            ApplyError::Rejected("boom".into()),
            "The display service did not accept the new layout: boom. Nothing was changed.",
        ),
        (
            ApplyError::Failed("boom".into()),
            "Could not change the layout: boom",
        ),
    ];
    for (error, text) in cases {
        assert_eq!(error.message(), text);
    }
    use display_alignment::layout::LayoutError;
    assert_eq!(
        ApplyError::from_layout(&LayoutError::NotConnected { index: 1 }, &names),
        ApplyError::NotAdjacent {
            display: "DELL P2422H".into()
        }
    );
    assert_eq!(
        ApplyError::from_layout(&LayoutError::Overlap { a: 0, b: 1 }, &names),
        ApplyError::Overlap {
            a: "Built-in".into(),
            b: "DELL P2422H".into()
        }
    );
    assert_eq!(
        ApplyError::from_layout(
            &LayoutError::NotAtOrigin {
                min_x: 0,
                min_y: -1
            },
            &names
        ),
        ApplyError::Origin
    );
    assert_eq!(
        ApplyError::from_layout(&LayoutError::Primary { count: 2 }, &names),
        ApplyError::Primary
    );
}

#[test]
fn moving_a_display_to_the_other_side_applies_and_undoes() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let original = read_state(&mock.proxy).await.unwrap();
        // Meta-0 is left of Meta-1 (2560 + 1920 wide). Put it right of Meta-1, lines at 480
        // and 700: T = (4480, -220), and the normalization moves both by (-2560, +220).
        let capture = Capture {
            side: Side::Right,
            reference_pos: 480,
            target_pos: 700,
        };
        let change = align_and_apply(&mock.proxy, &original, "Meta-0", "Meta-1", capture)
            .await
            .unwrap();

        let after = read_state(&mock.proxy).await.unwrap();
        assert_eq!(positions(&after), [(1920, 0), (0, 220)]);
        assert_eq!(
            (change.old, change.new, change.shift),
            ((0, 0), (4480, -220), (-2560, 220))
        );
        assert_eq!(
            change.summary(),
            "MetaVendor: x 0 \u{2192} 4480, y 0 \u{2192} \u{2212}220 (normalized: the other displays moved left 2560 px and down 220 px)"
        );
        assert_eq!(change.status(&after), ChangeStatus::Applied);
        assert_eq!(methods(&mock), [0, 2]);

        undo(&mock.proxy, &change).await.unwrap();
        let restored = read_state(&mock.proxy).await.unwrap();
        assert!(same_layout(&restored, &original));
        assert_eq!(positions(&restored), positions(&original));
        assert_eq!(change.status(&restored), ChangeStatus::Reverted);
        assert_eq!(methods(&mock), [0, 2, 0, 2]);
    });
}
