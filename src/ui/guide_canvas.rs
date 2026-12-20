// SPDX-License-Identifier: BSD-2-Clause
//! The drawing area of an alignment overlay: the reference crosshair, or the four edge boxes with
//! the guide line of the target.
//!
//! The widget draws the model of `display_alignment::guides` and forwards pointer and scroll
//! input to it. It never decides anything itself. Key presses come from the window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib, graphene, gsk, pango, subclass::prelude::*};

use display_alignment::{
    guides::{self, Line, ScrollAccum, TargetGuide},
    layout::Axis,
    preview::RectF,
};

use super::layout_preview::palette;

/// What the canvas shows.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// The crosshair through the center of the reference display. The size is the logical
    /// size of the display in layout coordinates.
    Reference { layout_size: (i32, i32) },
    /// The edge boxes and the guide line of the display to align.
    Target(TargetGuide),
}

impl Default for View {
    fn default() -> Self {
        Self::Reference {
            layout_size: (0, 0),
        }
    }
}

type ApplyCallback = Rc<dyn Fn(Line)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct DaGuideCanvas {
        pub view: RefCell<View>,
        /// Real scale of the display (from DisplayConfig). It only snaps the lines to device
        /// pixels. `GdkMonitor::scale_factor()` is an integer and wrong for fractional scales.
        pub scale: Cell<f64>,
        pub scroll: Cell<ScrollAccum>,
        pub on_apply: RefCell<Option<ApplyCallback>>,
    }

    impl std::fmt::Debug for DaGuideCanvas {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("DaGuideCanvas").finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DaGuideCanvas {
        const NAME: &'static str = "DaGuideCanvas";
        type Type = super::DaGuideCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for DaGuideCanvas {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            self.scale.set(1.0);
            obj.set_hexpand(true);
            obj.set_vexpand(true);

            // `enter` next to `motion`: a pointer that is already inside the window when it
            // opens gives only `enter` (finding of the P0 spike).
            let motion = gtk::EventControllerMotion::new();
            motion.connect_enter(glib::clone!(
                #[weak]
                obj,
                move |_, x, y| obj.pointer(x, y)
            ));
            motion.connect_motion(glib::clone!(
                #[weak]
                obj,
                move |_, x, y| obj.pointer(x, y)
            ));
            obj.add_controller(motion);

            let click = gtk::GestureClick::builder()
                .button(gdk::BUTTON_PRIMARY)
                .build();
            click.connect_pressed(glib::clone!(
                #[weak]
                obj,
                move |_, _, x, y| {
                    obj.pointer(x, y);
                    obj.commit();
                }
            ));
            obj.add_controller(click);

            let scroll =
                gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
            scroll.connect_scroll(glib::clone!(
                #[weak]
                obj,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |controller, dx, dy| {
                    let shift = controller
                        .current_event_state()
                        .contains(gdk::ModifierType::SHIFT_MASK);
                    obj.scrolled(dx, dy, shift);
                    glib::Propagation::Stop
                }
            ));
            obj.add_controller(scroll);
        }
    }

    impl WidgetImpl for DaGuideCanvas {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            if let View::Target(guide) = &mut *self.view.borrow_mut() {
                guide.set_size(width, height);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct DaGuideCanvas(ObjectSubclass<imp::DaGuideCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl DaGuideCanvas {
    pub fn set_view(&self, view: View) {
        let (w, h) = (self.width(), self.height());
        let mut view = view;
        if let View::Target(guide) = &mut view {
            guide.set_size(w, h);
        }
        self.imp().view.replace(view);
        self.queue_draw();
    }

    /// Real scale of the display, used to snap the lines to device pixels.
    pub fn set_scale(&self, scale: f64) {
        self.imp().scale.set(scale);
        self.queue_draw();
    }

    /// Called with the line (local coordinates) when the user clicks or presses Enter.
    pub fn connect_apply<F: Fn(Line) + 'static>(&self, f: F) {
        self.imp().on_apply.replace(Some(Rc::new(f)));
    }

    /// The current guide line, if any (target view only).
    pub fn line(&self) -> Option<Line> {
        match &*self.imp().view.borrow() {
            View::Target(guide) => guide.line(),
            View::Reference { .. } => None,
        }
    }

    fn pointer(&self, x: f64, y: f64) {
        let changed = match &mut *self.imp().view.borrow_mut() {
            View::Target(guide) => guide.pointer(x, y),
            View::Reference { .. } => false,
        };
        if changed {
            self.queue_draw();
        }
    }

    /// Move the line by `delta` pixels along `axis`.
    pub fn nudge(&self, axis: Axis, delta: i32) {
        let changed = match &mut *self.imp().view.borrow_mut() {
            View::Target(guide) => guide.nudge(axis, delta),
            View::Reference { .. } => false,
        };
        if changed {
            self.queue_draw();
        }
    }

    /// Arrow keys: `(dx, dy)` is the direction of the key. A horizontal line moves with up and
    /// down, a vertical one with left and right.
    pub fn nudge_by_key(&self, dx: i32, dy: i32, shift: bool) {
        let step = guides::step(shift);
        if dy != 0 {
            self.nudge(Axis::Y, dy * step);
        } else if dx != 0 {
            self.nudge(Axis::X, dx * step);
        }
    }

    fn scrolled(&self, dx: f64, dy: f64, shift: bool) {
        let axis = match &*self.imp().view.borrow() {
            View::Target(guide) => guide.line().map(|l| l.axis).or_else(|| guide.axes().last()),
            View::Reference { .. } => None,
        };
        let Some(axis) = axis else {
            return;
        };
        // The wheel scrolls vertically. A vertical guide line also takes it, so a plain mouse
        // can move both. With Shift, GTK may report the wheel as horizontal.
        let delta = match axis {
            Axis::Y if dy != 0.0 => dy,
            Axis::Y => dx,
            Axis::X if dx != 0.0 => dx,
            Axis::X => dy,
        };
        let steps = {
            let mut acc = self.imp().scroll.get();
            let steps = acc.push(delta);
            self.imp().scroll.set(acc);
            steps
        };
        if steps != 0 {
            self.nudge(axis, steps * guides::step(shift));
        }
    }

    /// Apply the current line (click, Enter). Does nothing when there is no line yet.
    pub fn commit(&self) {
        let Some(line) = self.line() else {
            return;
        };
        let callback = self.imp().on_apply.borrow().clone();
        if let Some(callback) = callback {
            callback(line);
        }
    }

    // --- Drawing ----------------------------------------------------------------------------

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let (w, h) = (f64::from(self.width()), f64::from(self.height()));
        let scale = self.imp().scale.get();
        let high_contrast = adw::StyleManager::default().is_high_contrast();
        // Light shades: the overlay is always dark.
        let blue = if high_contrast {
            palette(self, "blue_1", "#99c1f1")
        } else {
            palette(self, "blue_2", "#62a0ea")
        };
        let orange = if high_contrast {
            palette(self, "orange_1", "#ffbe6f")
        } else {
            palette(self, "orange_2", "#ffa348")
        };

        match &*self.imp().view.borrow() {
            View::Reference { layout_size } => {
                let cx = guides::reference_center_local(layout_size.0, w as i32);
                let cy = guides::reference_center_local(layout_size.1, h as i32);
                for (axis, center) in [(Axis::Y, cy), (Axis::X, cx)] {
                    fill_rect(
                        snapshot,
                        &blue,
                        &guides::line_across(axis, center, w, h, scale),
                    );
                }
            }
            View::Target(guide) => {
                let fg = gdk::RGBA::WHITE;
                for b in guide.boxes() {
                    self.draw_box(snapshot, &b, &orange, &fg, high_contrast);
                }
                if let Some(rect) = guide.line_rect(scale) {
                    fill_rect(snapshot, &orange, &rect);
                }
                self.draw_readout(snapshot, guide, &orange);
            }
        }
    }

    fn draw_box(
        &self,
        snapshot: &gtk::Snapshot,
        b: &guides::BoxView,
        color: &gdk::RGBA,
        fg: &gdk::RGBA,
        high_contrast: bool,
    ) {
        let bounds = graphene::Rect::new(
            b.rect.x as f32,
            b.rect.y as f32,
            b.rect.w as f32,
            b.rect.h as f32,
        );
        let rounded = gsk::RoundedRect::from_rect(bounds, 10.0);
        let (fill, outline, width) = if b.active {
            let fill_alpha = if b.hovered { 0.38 } else { 0.18 };
            (
                with_alpha(color, fill_alpha),
                with_alpha(color, 0.95),
                if b.hovered || high_contrast { 3.0 } else { 2.0 },
            )
        } else {
            (
                with_alpha(fg, 0.06),
                with_alpha(fg, if high_contrast { 0.8 } else { 0.30 }),
                if high_contrast { 2.0 } else { 1.0 },
            )
        };
        snapshot.push_rounded_clip(&rounded);
        snapshot.append_color(&fill, &bounds);
        snapshot.pop();
        snapshot.append_border(&rounded, &[width; 4], &[outline; 4]);

        if !b.active {
            let layout = self.create_pango_layout(None);
            layout.set_markup(&format!(
                "<span size='small'>{}</span>",
                glib::markup_escape_text(&guides::inactive_box_text())
            ));
            layout.set_width(((b.rect.w - 16.0).max(1.0) * f64::from(pango::SCALE)) as i32);
            layout.set_wrap(pango::WrapMode::WordChar);
            layout.set_alignment(pango::Alignment::Center);
            let (_, th) = layout.pixel_size();
            if f64::from(th) < b.rect.h {
                snapshot.save();
                // The layout is as wide as the box (minus padding) and centers the text itself.
                snapshot.translate(&graphene::Point::new(
                    (b.rect.x + 8.0) as f32,
                    (b.rect.y + (b.rect.h - f64::from(th)) / 2.0) as f32,
                ));
                snapshot.append_layout(&layout, &with_alpha(fg, 0.75));
                snapshot.restore();
            }
        }
    }

    fn draw_readout(&self, snapshot: &gtk::Snapshot, guide: &TargetGuide, accent: &gdk::RGBA) {
        const PAD_X: f64 = 10.0;
        const PAD_Y: f64 = 5.0;
        let Some(line) = guide.line() else {
            return;
        };
        let text = guides::readout_text(line.axis, line.value);
        let layout = self.create_pango_layout(None);
        layout.set_markup(&format!(
            "<span weight='bold'>{}</span>",
            glib::markup_escape_text(&text)
        ));
        let (tw, th) = layout.pixel_size();
        let (pw, ph) = (f64::from(tw) + 2.0 * PAD_X, f64::from(th) + 2.0 * PAD_Y);
        let Some((_, x, y)) = guide.readout(pw, ph) else {
            return;
        };
        let pill = graphene::Rect::new(x as f32, y as f32, pw as f32, ph as f32);
        let rounded = gsk::RoundedRect::from_rect(pill, (ph / 2.0) as f32);
        snapshot.push_rounded_clip(&rounded);
        snapshot.append_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.85), &pill);
        snapshot.pop();
        snapshot.append_border(&rounded, &[1.5; 4], &[*accent; 4]);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(
            (x + PAD_X) as f32,
            (y + PAD_Y) as f32,
        ));
        snapshot.append_layout(&layout, &gdk::RGBA::WHITE);
        snapshot.restore();
    }
}

impl Default for DaGuideCanvas {
    fn default() -> Self {
        glib::Object::new()
    }
}

fn with_alpha(c: &gdk::RGBA, alpha: f32) -> gdk::RGBA {
    gdk::RGBA::new(c.red(), c.green(), c.blue(), alpha)
}

fn fill_rect(snapshot: &gtk::Snapshot, color: &gdk::RGBA, r: &RectF) {
    snapshot.append_color(
        color,
        &graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32),
    );
}
