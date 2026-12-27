// SPDX-License-Identifier: BSD-2-Clause
//! End-to-end tests of the D-Bus layer against a mock Mutter on a private session bus.

mod common;

use common::{fixture, run, start};
use display_alignment::cli::{DryRunArgs, dry_run_align};
use display_alignment::dbus::display_config::{Method, read_state};
use display_alignment::layout::{Capture, Layout, LayoutError, Side, align};
use futures_util::StreamExt;

const FIXTURES: [&str; 3] = ["headless-2mon", "headless-3mon-scaled", "thinkpad-dock"];

#[test]
fn read_state_returns_the_fixture() {
    for name in FIXTURES {
        run(async {
            let expected = fixture(name);
            let mock = start(expected.clone()).await;
            let state = read_state(&mock.proxy).await.unwrap();
            assert_eq!(state, expected, "{name}");
            assert_eq!(state.apply_monitors_config_allowed, Some(true));
        });
    }
}

#[test]
fn apply_with_no_change_sends_the_same_layout() {
    for name in FIXTURES {
        run(async {
            let mock = start(fixture(name)).await;
            let state = read_state(&mock.proxy).await.unwrap();
            let args = state.current_apply_args().unwrap();
            mock.proxy
                .apply(state.serial, Method::Persistent, args)
                .await
                .unwrap();

            let calls = mock.data.lock().unwrap().calls.clone();
            assert_eq!(calls.len(), 1);
            assert_eq!((calls[0].serial, calls[0].method), (state.serial, 2));
            assert!(
                calls[0].properties.is_empty(),
                "layout-mode must not be sent"
            );
            // The mock now holds what we sent. The layout is the same as before.
            let after = read_state(&mock.proxy).await.unwrap();
            assert_eq!(after, state, "{name}");
            assert_eq!(Layout::from_state(&after), Layout::from_state(&state));
        });
    }
}

#[test]
fn verify_changes_nothing_and_persistent_does() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        // Align Meta-1 to Meta-0: the guide lines of both monitors meet at y=500.
        let capture = Capture {
            side: Side::Right,
            reference_pos: 500,
            target_pos: 280,
        };
        let layout = align(&state, "Meta-1", "Meta-0", capture).unwrap();
        assert_eq!(layout.positions(), [(0, 0), (2560, 220)]);
        let args = state.apply_args(&layout).unwrap();

        mock.proxy
            .apply(state.serial, Method::Verify, args.clone())
            .await
            .unwrap();
        assert_eq!(read_state(&mock.proxy).await.unwrap(), state);

        let mut changed = mock.proxy.receive_monitors_changed().await.unwrap();
        mock.proxy
            .apply(state.serial, Method::Persistent, args)
            .await
            .unwrap();
        assert!(changed.next().await.is_some(), "MonitorsChanged expected");
        let after = read_state(&mock.proxy).await.unwrap();
        assert_eq!(
            (after.logical_monitors[1].x, after.logical_monitors[1].y),
            (2560, 220)
        );
        // The serial does not change on apply, like in real Mutter.
        assert_eq!(after.serial, state.serial);
        let methods: Vec<u32> = mock
            .data
            .lock()
            .unwrap()
            .calls
            .iter()
            .map(|c| c.method)
            .collect();
        assert_eq!(methods, [0, 2]);
    });
}

#[test]
fn mock_gives_one_error_for_gap_and_overlap_but_local_validation_tells_them_apart() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        let cases = [
            // (new x of Meta-1, local error)
            (2570, LayoutError::NotConnected { index: 1 }),
            (2460, LayoutError::Overlap { a: 0, b: 1 }),
        ];
        for (x, local) in cases {
            let mut layout = Layout::from_state(&state).unwrap();
            layout.items[1].rect.x = x;
            assert_eq!(layout.validate(), Err(local));
            let err = mock
                .proxy
                .apply(
                    state.serial,
                    Method::Verify,
                    state.apply_args(&layout).unwrap(),
                )
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("Logical monitors not adjacent"),
                "{err}"
            );
        }
        // Offset from the origin.
        let mut layout = Layout::from_state(&state).unwrap();
        layout.items[0].rect.y = 5;
        layout.items[1].rect.y = 5;
        assert!(matches!(
            layout.validate(),
            Err(LayoutError::NotAtOrigin { .. })
        ));
        let err = mock
            .proxy
            .apply(
                state.serial,
                Method::Verify,
                state.apply_args(&layout).unwrap(),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("offset"), "{err}");
        // Primary.
        let mut layout = Layout::from_state(&state).unwrap();
        layout.items[0].primary = false;
        assert_eq!(layout.validate(), Err(LayoutError::Primary { count: 0 }));
        assert!(
            mock.proxy
                .apply(
                    state.serial,
                    Method::Verify,
                    state.apply_args(&layout).unwrap()
                )
                .await
                .is_err()
        );
    });
}

#[test]
fn stale_serial_and_disabled_apply_are_errors() {
    run(async {
        let mock = start(fixture("headless-2mon")).await;
        let state = read_state(&mock.proxy).await.unwrap();
        let args = state.current_apply_args().unwrap();
        let err = mock
            .proxy
            .apply(state.serial + 1, Method::Verify, args.clone())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("stale information"), "{err}");

        // A second mock: the proxy caches the property, so it must be false before the first read.
        let mock = start(fixture("headless-2mon")).await;
        mock.data.lock().unwrap().apply_allowed = false;
        assert!(!mock.proxy.apply_monitors_config_allowed().await.unwrap());
        assert_eq!(
            read_state(&mock.proxy)
                .await
                .unwrap()
                .apply_monitors_config_allowed,
            Some(false)
        );
        assert!(
            mock.proxy
                .apply(state.serial, Method::Verify, args)
                .await
                .is_err()
        );
    });
}

#[test]
fn dry_run_reports_layout_and_verify_result() {
    run(async {
        let mock = start(fixture("headless-3mon-scaled")).await;
        let args = DryRunArgs {
            target: "Meta-1".into(),
            reference: "Meta-0".into(),
            side: Side::Right,
            value: 100,
            reference_pos: Some(300),
        };
        let report = dry_run_align(&mock.proxy, &args).await.unwrap();
        // Meta-1.y' = 0 + 300 - 100 = 200.
        assert!(report.is_ok(), "{}", report.text);
        assert!(report.text.contains("Meta-1"), "{}", report.text);
        assert!(report.text.contains("(2560, 200)"), "{}", report.text);
        assert!(
            report.text.contains("Verify (method 0): ok"),
            "{}",
            report.text
        );
        let state = read_state(&mock.proxy).await.unwrap();
        assert_eq!(
            state,
            fixture("headless-3mon-scaled"),
            "dry run must not change anything"
        );

        // The default reference position is the middle of the reference (1440 / 2 = 720).
        let args = DryRunArgs {
            reference_pos: None,
            value: 0,
            ..args
        };
        let report = dry_run_align(&mock.proxy, &args).await.unwrap();
        assert!(report.text.contains("(2560, 720)"), "{}", report.text);

        // Too far: both the local check and the mock refuse.
        let args = DryRunArgs {
            value: -5000,
            ..args
        };
        let report = dry_run_align(&mock.proxy, &args).await.unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.local, Err(LayoutError::NotConnected { index: 1 }));
        assert!(report.verify_error.is_some());
        assert!(
            report.text.contains("Local validation: ERROR"),
            "{}",
            report.text
        );

        let bad = DryRunArgs {
            target: "nope".into(),
            ..args
        };
        assert!(dry_run_align(&mock.proxy, &bad).await.is_err());
    });
}
