// SPDX-License-Identifier: BSD-2-Clause
//! Debug command `--dry-run-align <target> <ref> <side> <value> [ref-pos]`.
//!
//! It reads the state, calculates the new layout like the alignment session will do, validates
//! it locally and asks Mutter to verify it (`ApplyMonitorsConfig` method 0). It never applies.

use std::fmt::Write as _;

use crate::dbus::{DisplayConfigProxy, State, display_config::Method, read_state};
use crate::layout::{Axis, Capture, Layout, LayoutError, Side, align, logical_monitor_size};

/// The command line flag.
pub const FLAG: &str = "--dry-run-align";

pub const USAGE: &str = concat!(
    "Usage: display-alignment --dry-run-align <target> <ref> <side> <value> [ref-pos]\n",
    "  <target>   connector of the display to move (for example DP-1)\n",
    "  <ref>      connector of the reference display\n",
    "  <side>     left, right, above or below: where the target goes, seen from the reference\n",
    "  <value>    guide line position on the target, in layout pixels from its own top-left\n",
    "  [ref-pos]  guide line position on the reference (default: the middle of the reference)\n",
    "Prints the new layout and the result of Mutter's verify call. Nothing is applied.",
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DryRunArgs {
    pub target: String,
    pub reference: String,
    pub side: Side,
    pub value: i32,
    pub reference_pos: Option<i32>,
}

/// Parse the arguments that come after the flag.
pub fn parse_dry_run_args(args: &[String]) -> Result<DryRunArgs, String> {
    if !(4..=5).contains(&args.len()) {
        return Err(format!("expected 4 or 5 arguments, got {}", args.len()));
    }
    let side = match args[2].to_ascii_lowercase().as_str() {
        "left" => Side::Left,
        "right" => Side::Right,
        "above" => Side::Above,
        "below" => Side::Below,
        other => {
            return Err(format!(
                "side must be left, right, above or below, got {other:?}"
            ));
        }
    };
    let number = |s: &str| {
        s.parse::<i32>()
            .map_err(|_| format!("{s:?} is not an integer"))
    };
    Ok(DryRunArgs {
        target: args[0].clone(),
        reference: args[1].clone(),
        side,
        value: number(&args[3])?,
        reference_pos: args.get(4).map(|s| number(s)).transpose()?,
    })
}

/// Result of a dry run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DryRunReport {
    /// The text to print.
    pub text: String,
    /// The local validation error, if any.
    pub local: Result<(), LayoutError>,
    /// The error text that Mutter gave for the verify call, if any. `None` when it was accepted.
    pub verify_error: Option<String>,
}

impl DryRunReport {
    /// True when both the local check and Mutter accepted the layout.
    pub fn is_ok(&self) -> bool {
        self.local.is_ok() && self.verify_error.is_none()
    }
}

/// Run the calculation and the verify call.
pub async fn dry_run_align(
    proxy: &DisplayConfigProxy<'_>,
    args: &DryRunArgs,
) -> Result<DryRunReport, String> {
    let state = read_state(proxy)
        .await
        .map_err(|e| format!("GetCurrentState failed: {e}"))?;
    let current = Layout::from_state(&state).map_err(|e| e.to_string())?;
    let reference_index = state
        .logical_index_of(&args.reference)
        .ok_or_else(|| LayoutError::UnknownMonitor(args.reference.clone()).to_string())?;
    let reference_pos = args.reference_pos.unwrap_or_else(|| {
        let rect = current.items[reference_index].rect;
        match args.side.free_axis() {
            Axis::X => rect.w / 2,
            Axis::Y => rect.h / 2,
        }
    });
    let capture = Capture {
        side: args.side,
        reference_pos,
        target_pos: args.value,
    };
    let aligned =
        align(&state, &args.target, &args.reference, capture).map_err(|e| e.to_string())?;

    let mut text = String::new();
    let _ = writeln!(text, "Current layout (serial {}):", state.serial);
    text.push_str(&describe(&state, &current));
    let _ = writeln!(
        text,
        "Align {} to {}: side {:?}, reference line at {}, guide line at {}",
        args.target, args.reference, args.side, reference_pos, args.value
    );
    let _ = writeln!(text, "New layout:");
    text.push_str(&describe(&state, &aligned));

    let local = aligned.validate();
    match &local {
        Ok(()) => text.push_str("Local validation: ok\n"),
        Err(e) => {
            let _ = writeln!(text, "Local validation: ERROR {e}");
        }
    }

    // Verify is read-only. It is sent also when the local check failed, to compare both answers.
    let verify_error = match state.apply_args(&aligned) {
        Err(e) => Some(e.to_string()),
        Ok(lms) => proxy
            .apply(state.serial, Method::Verify, lms)
            .await
            .err()
            .map(|e| e.to_string()),
    };
    match &verify_error {
        None => text.push_str("Verify (method 0): ok\n"),
        Some(e) => {
            let _ = writeln!(text, "Verify (method 0): ERROR {e}");
        }
    }
    Ok(DryRunReport {
        text,
        local,
        verify_error,
    })
}

fn describe(state: &State, layout: &Layout) -> String {
    let mut out = String::new();
    for (lm, item) in state.logical_monitors.iter().zip(&layout.items) {
        let names: Vec<&str> = lm.connectors().collect();
        let (w, h) = logical_monitor_size(state, lm).unwrap_or((0, 0));
        let _ = writeln!(
            out,
            "  {:<10} {w}x{h} at ({}, {}){}",
            names.join("+"),
            item.rect.x,
            item.rect.y,
            if item.primary { " primary" } else { "" }
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn parses_arguments() {
        assert_eq!(
            parse_dry_run_args(&s(&["DP-1", "eDP-1", "left", "700"])),
            Ok(DryRunArgs {
                target: "DP-1".into(),
                reference: "eDP-1".into(),
                side: Side::Left,
                value: 700,
                reference_pos: None,
            })
        );
        let with_ref = parse_dry_run_args(&s(&["a", "b", "ABOVE", "-5", "9"])).unwrap();
        assert_eq!(
            (with_ref.side, with_ref.value, with_ref.reference_pos),
            (Side::Above, -5, Some(9))
        );
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse_dry_run_args(&s(&["a", "b", "left"])).is_err());
        assert!(parse_dry_run_args(&s(&["a", "b", "x", "1"])).is_err());
        assert!(parse_dry_run_args(&s(&["a", "b", "right", "one"])).is_err());
        assert!(parse_dry_run_args(&s(&["a", "b", "right", "1", "two"])).is_err());
        assert!(parse_dry_run_args(&s(&["a", "b", "right", "1", "2", "3"])).is_err());
    }
}
