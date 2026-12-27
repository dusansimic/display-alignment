// SPDX-License-Identifier: BSD-2-Clause
//! Rectangles and the geometric predicates behind the Mutter layout rules.

/// A logical monitor in layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A layout axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    /// The other axis.
    pub fn other(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }
}

/// Where the target is, seen from the reference monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    /// The axis that may change without losing the shared edge: `y` for left / right of the
    /// reference, `x` for above / below it.
    pub fn free_axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Y,
            Self::Above | Self::Below => Axis::X,
        }
    }
}

impl Rect {
    pub fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.w)
    }

    pub fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.h)
    }

    /// Start of the rectangle on an axis.
    pub fn pos(&self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
        }
    }

    /// The same rectangle with the start on one axis replaced.
    pub fn with_pos(self, axis: Axis, value: i32) -> Self {
        match axis {
            Axis::X => Self { x: value, ..self },
            Axis::Y => Self { y: value, ..self },
        }
    }
}

/// Size in layout coordinates. Odd transforms (90 / 270 degrees, flipped or not) swap width and
/// height. In layout mode 1 (logical) the size is the mode size divided by the scale; in layout
/// mode 2 (physical) the scale is not used.
pub fn logical_size(w: i32, h: i32, scale: f64, transform: u32, layout_mode: u32) -> (i32, i32) {
    let (w, h) = if transform % 2 == 1 { (h, w) } else { (w, h) };
    if layout_mode == 2 {
        (w, h)
    } else {
        (
            (f64::from(w) / scale).round() as i32,
            (f64::from(h) / scale).round() as i32,
        )
    }
}

/// True if the interiors of the rectangles intersect.
pub fn overlaps(a: &Rect, b: &Rect) -> bool {
    i64::from(a.x) < b.right()
        && i64::from(b.x) < a.right()
        && i64::from(a.y) < b.bottom()
        && i64::from(b.y) < a.bottom()
}

/// True if the rectangles share an edge segment with length greater than 0.
/// A corner touch is not enough.
pub fn adjacent(a: &Rect, b: &Rect) -> bool {
    edge_contact(a, b).is_some()
}

/// Which edge of `b` touches `a` (as seen from `a`)? `Right` means that `b` is right of `a`.
fn edge_contact(a: &Rect, b: &Rect) -> Option<Side> {
    let y_overlap = i64::from(a.y) < b.bottom() && i64::from(b.y) < a.bottom();
    let x_overlap = i64::from(a.x) < b.right() && i64::from(b.x) < a.right();
    if y_overlap && a.right() == i64::from(b.x) {
        Some(Side::Right)
    } else if y_overlap && b.right() == i64::from(a.x) {
        Some(Side::Left)
    } else if x_overlap && a.bottom() == i64::from(b.y) {
        Some(Side::Below)
    } else if x_overlap && b.bottom() == i64::from(a.y) {
        Some(Side::Above)
    } else {
        None
    }
}

/// Relation of the target `t` to the reference `r` in the current layout: `Some(Left)` when `t`
/// is left of `r` and they share a vertical edge segment, and so on. `None` when they are not
/// direct neighbors (for example a third display is between them).
pub fn relation(t: &Rect, r: &Rect) -> Option<Side> {
    // edge_contact(r, t) says where t is, seen from r.
    edge_contact(r, t)
}

/// The side of `r` where `t` is, or is closest to being. On each axis the gap is the distance of
/// the centers minus the half sizes (negative when the extents overlap). The axis with the larger
/// gap decides, ties go to horizontal, and the sign of the center distance gives the side. For
/// displays that touch it is the same as [`relation()`].
pub fn closest_side(t: &Rect, r: &Rect) -> Side {
    // Everything doubled, so that half sizes stay whole numbers.
    let distance = |t_pos: i32, t_len: i32, r_pos: i32, r_len: i32| {
        i64::from(t_pos) * 2 + i64::from(t_len) - (i64::from(r_pos) * 2 + i64::from(r_len))
    };
    let dx = distance(t.x, t.w, r.x, r.w);
    let dy = distance(t.y, t.h, r.y, r.h);
    let gap_x = dx.abs() - (i64::from(t.w) + i64::from(r.w));
    let gap_y = dy.abs() - (i64::from(t.h) + i64::from(r.h));
    match (gap_x >= gap_y, dx >= 0, dy >= 0) {
        (true, true, _) => Side::Right,
        (true, false, _) => Side::Left,
        (false, _, true) => Side::Below,
        (false, _, false) => Side::Above,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn size_with_scale_and_transform() {
        assert_eq!(logical_size(2560, 1440, 1.25, 0, 1), (2048, 1152));
        assert_eq!(logical_size(2560, 1440, 1.25, 0, 2), (2560, 1440));
        assert_eq!(logical_size(1920, 1200, 1.25, 0, 1), (1536, 960));
        assert_eq!(logical_size(1920, 1080, 1.0, 1, 1), (1080, 1920));
        assert_eq!(logical_size(1920, 1080, 1.0, 3, 2), (1080, 1920));
        assert_eq!(logical_size(1920, 1080, 1.0, 5, 1), (1080, 1920));
        assert_eq!(logical_size(1920, 1080, 1.0, 7, 1), (1080, 1920));
        assert_eq!(logical_size(1920, 1080, 1.0, 6, 1), (1920, 1080));
        assert_eq!(logical_size(1920, 1080, 1.0, 2, 1), (1920, 1080));
    }

    #[test]
    fn touching_edge_only_is_not_overlap() {
        let a = r(0, 0, 10, 10);
        let b = r(10, 0, 10, 10);
        assert!(!overlaps(&a, &b));
        assert!(adjacent(&a, &b));
        assert!(overlaps(&a, &r(9, 9, 10, 10)));
    }

    #[test]
    fn corner_touch_is_not_adjacent() {
        assert!(!adjacent(&r(0, 0, 10, 10), &r(10, 10, 10, 10)));
        assert!(!adjacent(&r(0, 0, 10, 10), &r(10, -10, 10, 10)));
    }

    #[test]
    fn relation_in_all_directions() {
        let center = r(100, 100, 100, 100);
        assert_eq!(relation(&r(0, 120, 100, 50), &center), Some(Side::Left));
        assert_eq!(relation(&r(200, 0, 50, 150), &center), Some(Side::Right));
        assert_eq!(relation(&r(90, 0, 50, 100), &center), Some(Side::Above));
        assert_eq!(relation(&r(150, 200, 80, 80), &center), Some(Side::Below));
        // Gap, overlap and corner contact are no relation.
        assert_eq!(relation(&r(0, 120, 90, 50), &center), None);
        assert_eq!(relation(&r(50, 120, 100, 50), &center), None);
        assert_eq!(relation(&r(0, 0, 100, 100), &center), None);
    }

    #[test]
    fn free_axis_and_helpers() {
        assert_eq!(Side::Left.free_axis(), Axis::Y);
        assert_eq!(Side::Right.free_axis(), Axis::Y);
        assert_eq!(Side::Above.free_axis(), Axis::X);
        assert_eq!(Side::Below.free_axis(), Axis::X);
        assert_eq!(Axis::X.other(), Axis::Y);
        assert_eq!(Axis::Y.other(), Axis::X);
        let a = r(3, 4, 5, 6);
        assert_eq!((a.pos(Axis::X), a.pos(Axis::Y)), (3, 4));
        assert_eq!(a.with_pos(Axis::X, 9), r(9, 4, 5, 6));
        assert_eq!(a.with_pos(Axis::Y, 9), r(3, 9, 5, 6));
    }

    #[test]
    fn closest_side_without_contact() {
        let center = r(100, 100, 100, 100);
        // Far left, slightly higher: horizontal gap wins.
        assert_eq!(closest_side(&r(-500, 80, 100, 100), &center), Side::Left);
        assert_eq!(closest_side(&r(500, 120, 100, 100), &center), Side::Right);
        assert_eq!(closest_side(&r(90, -400, 100, 100), &center), Side::Above);
        assert_eq!(closest_side(&r(90, 600, 100, 100), &center), Side::Below);
        // Diagonal: the larger gap wins, a tie goes to horizontal.
        assert_eq!(closest_side(&r(300, 400, 100, 100), &center), Side::Below);
        assert_eq!(closest_side(&r(400, 300, 100, 100), &center), Side::Right);
        assert_eq!(closest_side(&r(300, 300, 100, 100), &center), Side::Right);
        assert_eq!(closest_side(&r(-100, -100, 100, 100), &center), Side::Left);
        // The same position: still an answer.
        assert_eq!(closest_side(&center, &center), Side::Right);
    }

    #[test]
    fn closest_side_equals_relation_for_touching_displays() {
        let center = r(100, 100, 100, 100);
        for t in [
            r(0, 120, 100, 50),
            r(200, 0, 50, 150),
            r(90, 0, 50, 100),
            r(150, 200, 80, 80),
            r(0, 100, 100, 1000),
            r(200, 199, 7, 3),
        ] {
            let side = relation(&t, &center).unwrap();
            assert_eq!(closest_side(&t, &center), side, "{t:?}");
        }
    }
}
