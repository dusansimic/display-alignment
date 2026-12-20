// SPDX-License-Identifier: BSD-2-Clause
//! Local check of the layout rules that Mutter enforces (`meta_verify_logical_monitor_config_list`).
//!
//! Mutter gives the one message "Logical monitors not adjacent" for both a gap and an overlap.
//! Here they are different errors, so the UI can say what is wrong.

use super::geometry::{adjacent, overlaps};
use super::{Item, LayoutError};

/// Check the rules in this order, and return the first error:
/// 1. at least one monitor,
/// 2. no overlap between monitors ([`LayoutError::Overlap`]),
/// 3. every monitor touches the group with an edge segment longer than 0
///    ([`LayoutError::NotConnected`]),
/// 4. min x and min y are 0 ([`LayoutError::NotAtOrigin`]),
/// 5. exactly one primary monitor ([`LayoutError::Primary`]).
pub fn validate(items: &[Item]) -> Result<(), LayoutError> {
    if items.is_empty() {
        return Err(LayoutError::Empty);
    }
    for (i, a) in items.iter().enumerate() {
        for (j, b) in items.iter().enumerate().skip(i + 1) {
            if overlaps(&a.rect, &b.rect) {
                return Err(LayoutError::Overlap { a: i, b: j });
            }
        }
    }
    // Connectivity: flood fill over edge contact, starting at item 0.
    let mut seen = vec![false; items.len()];
    seen[0] = true;
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        for (j, other) in items.iter().enumerate() {
            if !seen[j] && adjacent(&items[i].rect, &other.rect) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    if let Some(index) = seen.iter().position(|s| !s) {
        return Err(LayoutError::NotConnected { index });
    }
    let (min_x, min_y) = super::min_position(items);
    if min_x != 0 || min_y != 0 {
        return Err(LayoutError::NotAtOrigin { min_x, min_y });
    }
    let count = items.iter().filter(|i| i.primary).count();
    if count != 1 {
        return Err(LayoutError::Primary { count });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Rect;

    fn item(x: i32, y: i32, w: i32, h: i32, primary: bool) -> Item {
        Item {
            rect: Rect { x, y, w, h },
            primary,
        }
    }

    #[test]
    fn valid_layouts() {
        let side = [
            item(0, 0, 2560, 1440, true),
            item(2560, 220, 1920, 1200, false),
        ];
        assert_eq!(validate(&side), Ok(()));
        let chain = [
            item(0, 0, 100, 100, true),
            item(100, 0, 100, 100, false),
            item(200, 50, 100, 100, false),
        ];
        assert_eq!(validate(&chain), Ok(()));
        // Stacked, with the second one shifted right.
        let stack = [item(0, 0, 100, 100, true), item(50, 100, 100, 100, false)];
        assert_eq!(validate(&stack), Ok(()));
        assert_eq!(validate(&[item(0, 0, 10, 10, true)]), Ok(()));
    }

    #[test]
    fn empty() {
        assert_eq!(validate(&[]), Err(LayoutError::Empty));
    }

    #[test]
    fn overlap_is_not_a_gap() {
        let l = [item(0, 0, 100, 100, true), item(50, 0, 100, 100, false)];
        assert_eq!(validate(&l), Err(LayoutError::Overlap { a: 0, b: 1 }));
    }

    #[test]
    fn gap_is_not_an_overlap() {
        let l = [item(0, 0, 100, 100, true), item(101, 0, 100, 100, false)];
        assert_eq!(validate(&l), Err(LayoutError::NotConnected { index: 1 }));
    }

    #[test]
    fn corner_touch_is_not_connected() {
        let l = [item(0, 0, 100, 100, true), item(100, 100, 100, 100, false)];
        assert_eq!(validate(&l), Err(LayoutError::NotConnected { index: 1 }));
    }

    #[test]
    fn third_monitor_without_contact() {
        let l = [
            item(0, 0, 100, 100, true),
            item(100, 0, 100, 100, false),
            item(400, 0, 100, 100, false),
        ];
        assert_eq!(validate(&l), Err(LayoutError::NotConnected { index: 2 }));
    }

    #[test]
    fn offset_from_origin() {
        let l = [item(0, 0, 100, 100, true), item(-20, 100, 100, 100, false)];
        assert_eq!(
            validate(&l),
            Err(LayoutError::NotAtOrigin {
                min_x: -20,
                min_y: 0
            })
        );
        let l = [item(5, 7, 100, 100, true)];
        assert_eq!(
            validate(&l),
            Err(LayoutError::NotAtOrigin { min_x: 5, min_y: 7 })
        );
    }

    #[test]
    fn primary_rules() {
        let none = [item(0, 0, 100, 100, false)];
        assert_eq!(validate(&none), Err(LayoutError::Primary { count: 0 }));
        let two = [item(0, 0, 100, 100, true), item(100, 0, 100, 100, true)];
        assert_eq!(validate(&two), Err(LayoutError::Primary { count: 2 }));
    }

    #[test]
    fn errors_have_messages() {
        for e in [
            LayoutError::Empty,
            LayoutError::Overlap { a: 0, b: 1 },
            LayoutError::NotConnected { index: 1 },
            LayoutError::NotAtOrigin { min_x: 1, min_y: 2 },
            LayoutError::Primary { count: 0 },
        ] {
            assert!(!e.to_string().is_empty());
        }
    }
}
