// SPDX-License-Identifier: BSD-2-Clause
//! Geometry of the layout preview: layout coordinates to widget coordinates, and hit testing.
//!
//! Pure functions with no GTK, so the widget (`ui/layout_preview.rs`) only draws and the math is
//! tested on its own.

use crate::layout::Rect;

/// A rectangle in widget coordinates (pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Uniform scale and offset: `widget = layout * scale + offset`. One scale for both axes keeps
/// the aspect ratio of every display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub scale: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

/// Smallest box that contains all rectangles. `None` for no rectangles.
pub fn bounds(rects: &[Rect]) -> Option<Rect> {
    let min_x = rects.iter().map(|r| r.x).min()?;
    let min_y = rects.iter().map(|r| r.y).min()?;
    let max_x = rects.iter().map(|r| r.right()).max()?;
    let max_y = rects.iter().map(|r| r.bottom()).max()?;
    Some(Rect {
        x: min_x,
        y: min_y,
        w: i32::try_from(max_x - i64::from(min_x)).unwrap_or(i32::MAX),
        h: i32::try_from(max_y - i64::from(min_y)).unwrap_or(i32::MAX),
    })
}

/// Fit the layout into `width` x `height` pixels with a `margin` on every side. The layout is
/// centered. `None` when there is nothing to draw or no space.
pub fn fit(rects: &[Rect], width: f64, height: f64, margin: f64) -> Option<Fit> {
    let b = bounds(rects)?;
    let (bw, bh) = (f64::from(b.w), f64::from(b.h));
    let (aw, ah) = (width - 2.0 * margin, height - 2.0 * margin);
    if bw <= 0.0 || bh <= 0.0 || aw <= 0.0 || ah <= 0.0 {
        return None;
    }
    let scale = (aw / bw).min(ah / bh);
    Some(Fit {
        scale,
        offset_x: margin + (aw - bw * scale) / 2.0 - f64::from(b.x) * scale,
        offset_y: margin + (ah - bh * scale) / 2.0 - f64::from(b.y) * scale,
    })
}

/// Layout rectangle to widget rectangle.
pub fn map_rect(fit: &Fit, r: &Rect) -> RectF {
    RectF {
        x: f64::from(r.x) * fit.scale + fit.offset_x,
        y: f64::from(r.y) * fit.scale + fit.offset_y,
        w: f64::from(r.w) * fit.scale,
        h: f64::from(r.h) * fit.scale,
    }
}

/// Index of the rectangle under the widget point, if any. The left and top edges belong to the
/// rectangle, the right and bottom edges to the next one, like in the layout itself.
pub fn hit_test(rects: &[Rect], fit: &Fit, x: f64, y: f64) -> Option<usize> {
    rects.iter().position(|r| {
        let m = map_rect(fit, r);
        x >= m.x && x < m.x + m.w && y >= m.y && y < m.y + m.h
    })
}

/// A direction of the arrow keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// The display that an arrow key moves the keyboard cursor to: the nearest one whose center is
/// in that direction from the center of `from`. A display that is more to the side than ahead
/// counts as farther away. `None` when no display is in that direction.
pub fn neighbor(rects: &[Rect], from: usize, dir: Dir) -> Option<usize> {
    let center = |r: &Rect| {
        (
            f64::from(r.x) + f64::from(r.w) / 2.0,
            f64::from(r.y) + f64::from(r.h) / 2.0,
        )
    };
    let (cx, cy) = center(rects.get(from)?);
    rects
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != from)
        .filter_map(|(i, r)| {
            let (x, y) = center(r);
            let (ahead, aside) = match dir {
                Dir::Right => (x - cx, (y - cy).abs()),
                Dir::Left => (cx - x, (y - cy).abs()),
                Dir::Down => (y - cy, (x - cx).abs()),
                Dir::Up => (cy - y, (x - cx).abs()),
            };
            (ahead > 0.0).then_some((i, ahead + 2.0 * aside))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn bounds_cover_all() {
        let rects = [r(0, 0, 2560, 1440), r(2560, 100, 1920, 1200)];
        assert_eq!(bounds(&rects), Some(r(0, 0, 4480, 1440)));
        assert_eq!(bounds(&[]), None);
    }

    #[test]
    fn width_limits_wide_layouts() {
        let rects = [r(0, 0, 2000, 1000), r(2000, 0, 2000, 1000)];
        // 4000 x 1000 into 420 x 300 with margin 10: width gives 0.1, height gives 0.28.
        let f = fit(&rects, 420.0, 300.0, 10.0).unwrap();
        assert!(near(f.scale, 0.1));
        // Centered vertically: free height is 280 - 100 = 180.
        assert!(near(f.offset_x, 10.0));
        assert!(near(f.offset_y, 10.0 + 90.0));
    }

    #[test]
    fn height_limits_tall_layouts_and_keeps_aspect_ratio() {
        let rects = [r(0, 0, 1000, 2000)];
        let f = fit(&rects, 500.0, 220.0, 10.0).unwrap();
        assert!(near(f.scale, 0.1));
        let m = map_rect(&f, &rects[0]);
        assert!(near(m.w, 100.0) && near(m.h, 200.0));
        assert!(near(m.x, 10.0 + (480.0 - 100.0) / 2.0));
        assert!(near(m.y, 10.0));
    }

    #[test]
    fn layout_origin_does_not_matter() {
        let a = [r(0, 0, 1920, 1080), r(1920, 0, 1920, 1080)];
        let b = [r(-500, 300, 1920, 1080), r(1420, 300, 1920, 1080)];
        let fa = fit(&a, 800.0, 400.0, 20.0).unwrap();
        let fb = fit(&b, 800.0, 400.0, 20.0).unwrap();
        let ma = map_rect(&fa, &a[1]);
        let mb = map_rect(&fb, &b[1]);
        assert!(near(ma.x, mb.x) && near(ma.y, mb.y) && near(ma.w, mb.w));
    }

    #[test]
    fn no_space_or_no_rects_gives_none() {
        assert!(fit(&[], 100.0, 100.0, 0.0).is_none());
        assert!(fit(&[r(0, 0, 10, 10)], 20.0, 100.0, 10.0).is_none());
        assert!(fit(&[r(0, 0, 0, 10)], 100.0, 100.0, 0.0).is_none());
    }

    #[test]
    fn mixed_scale_layout_uses_logical_sizes() {
        // 1920x1080 at 1.25 is 1536x864 logical (see layout::logical_size).
        let rects = [r(0, 0, 2560, 1440), r(2560, 0, 2048, 1152)];
        let f = fit(&rects, 1000.0, 400.0, 0.0).unwrap();
        let a = map_rect(&f, &rects[0]);
        let b = map_rect(&f, &rects[1]);
        assert!(near(a.h / b.h, 1440.0 / 1152.0));
        assert!(near(a.x + a.w, b.x));
    }

    #[test]
    fn hit_testing_picks_the_display_under_the_point() {
        let rects = [r(0, 0, 1000, 500), r(1000, 0, 1000, 500)];
        let f = fit(&rects, 220.0, 120.0, 10.0).unwrap();
        // scale 0.1, offsets 10, 35
        assert_eq!(hit_test(&rects, &f, 50.0, 60.0), Some(0));
        assert_eq!(hit_test(&rects, &f, 150.0, 60.0), Some(1));
        // The shared edge at x = 110 belongs to the right display.
        assert_eq!(hit_test(&rects, &f, 110.0, 60.0), Some(1));
        assert_eq!(hit_test(&rects, &f, 109.9, 60.0), Some(0));
        // Outside, above and below.
        assert_eq!(hit_test(&rects, &f, 5.0, 60.0), None);
        assert_eq!(hit_test(&rects, &f, 50.0, 5.0), None);
        assert_eq!(hit_test(&rects, &f, 215.0, 60.0), None);
    }

    #[test]
    fn hit_testing_in_the_gap_above_a_shorter_display() {
        let rects = [r(0, 0, 1000, 1000), r(1000, 400, 1000, 600)];
        let f = fit(&rects, 220.0, 120.0, 10.0).unwrap();
        // Above the right display (layout y 100 is outside it).
        let top = map_rect(&f, &rects[1]).y;
        assert_eq!(hit_test(&rects, &f, 150.0, top - 1.0), None);
        assert_eq!(hit_test(&rects, &f, 150.0, top + 1.0), Some(1));
    }

    #[test]
    fn arrow_keys_move_to_the_nearest_display_in_that_direction() {
        // Three displays: 0 at the left, 1 in the middle (lower), 2 at the right.
        let rects = [
            r(0, 0, 1000, 1000),
            r(1000, 300, 1000, 700),
            r(2000, 0, 1000, 1000),
        ];
        assert_eq!(neighbor(&rects, 0, Dir::Right), Some(1));
        assert_eq!(neighbor(&rects, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 2, Dir::Left), Some(1));
        assert_eq!(neighbor(&rects, 1, Dir::Left), Some(0));
        // Nothing beyond the ends or above and below.
        assert_eq!(neighbor(&rects, 0, Dir::Left), None);
        assert_eq!(neighbor(&rects, 2, Dir::Right), None);
        assert_eq!(neighbor(&rects, 1, Dir::Down), None);
        assert_eq!(neighbor(&rects, 5, Dir::Down), None);
    }

    #[test]
    fn arrow_keys_work_in_a_vertical_layout() {
        let rects = [
            r(0, 0, 1000, 500),
            r(0, 500, 1000, 500),
            r(1000, 0, 500, 500),
        ];
        assert_eq!(neighbor(&rects, 0, Dir::Down), Some(1));
        assert_eq!(neighbor(&rects, 1, Dir::Up), Some(0));
        // Right of the top display is the third one; from the lower one it is the third too,
        // because it is the only one ahead.
        assert_eq!(neighbor(&rects, 0, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&rects, 2, Dir::Left), Some(0));
    }
}
