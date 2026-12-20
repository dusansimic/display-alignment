// SPDX-License-Identifier: BSD-2-Clause
//! The layout preview widget (Mockup A): draws the Mutter layout to scale.
//!
//! The widget only draws. The geometry (scale, hit testing) is in `display_alignment::preview`.
//! A click on a display emits `display-selected` with the connector of the display.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::{gdk, glib, graphene, gsk, pango};

use display_alignment::{
    layout::Rect,
    preview::{self, Dir, Fit},
    viewmodel::{DisplayEntry, Role, display_description},
};

/// Space between the widget edge and the drawn layout.
const MARGIN: f64 = 12.0;
/// Gap that is drawn between two displays that touch, so the edges stay visible.
const GAP: f64 = 3.0;
const RADIUS: f32 = 8.0;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct DaLayoutPreview {
        pub displays: RefCell<Vec<DisplayEntry>>,
        pub target: RefCell<Option<String>>,
        pub reference: RefCell<Option<String>>,
        /// The display that the keyboard is on (index into `displays`). It is only drawn
        /// while the widget has the keyboard focus.
        pub cursor: Cell<Option<usize>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DaLayoutPreview {
        const NAME: &'static str = "DaLayoutPreview";
        type Type = super::DaLayoutPreview;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("layout-preview");
            // The widget handles the arrow keys itself, like a custom composite control.
            klass.set_accessible_role(gtk::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for DaLayoutPreview {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    glib::subclass::Signal::builder("display-selected")
                        .param_types([String::static_type()])
                        .build(),
                ]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();

            // Keyboard: the preview takes the focus, the arrow keys move a cursor from display to
            // display and Enter or Space selects the display as the one to align.
            obj.set_focusable(true);
            obj.set_focus_on_click(true);
            let key = gtk::EventControllerKey::new();
            key.connect_key_pressed(glib::clone!(
                #[weak]
                obj,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, key, _, state| obj.key_pressed(key, state)
            ));
            obj.add_controller(key);
            let focus = gtk::EventControllerFocus::new();
            focus.connect_enter(glib::clone!(
                #[weak]
                obj,
                move |_| obj.focus_changed()
            ));
            focus.connect_leave(glib::clone!(
                #[weak]
                obj,
                move |_| obj.focus_changed()
            ));
            obj.add_controller(focus);

            // The colors depend on the style: redraw when it changes.
            let style = adw::StyleManager::default();
            for property in ["dark", "high-contrast", "accent-color"] {
                style.connect_notify_local(
                    Some(property),
                    glib::clone!(
                        #[weak]
                        obj,
                        move |_, _| obj.queue_draw()
                    ),
                );
            }

            let click = gtk::GestureClick::new();
            click.set_button(gdk::BUTTON_PRIMARY);
            click.connect_released(glib::clone!(
                #[weak]
                obj,
                move |_, _, x, y| {
                    if let Some(i) = obj.display_at(x, y) {
                        obj.imp().cursor.set(Some(i));
                        obj.select(i);
                    }
                }
            ));
            obj.add_controller(click);

            // Pointer cursor over a display, so it looks clickable.
            let motion = gtk::EventControllerMotion::new();
            motion.connect_motion(glib::clone!(
                #[weak]
                obj,
                move |_, x, y| {
                    let name = obj.display_at(x, y).map(|_| "pointer");
                    obj.set_cursor_from_name(name);
                }
            ));
            motion.connect_leave(glib::clone!(
                #[weak]
                obj,
                move |_| obj.set_cursor_from_name(None)
            ));
            obj.add_controller(motion);
        }
    }

    impl WidgetImpl for DaLayoutPreview {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (240, 480, -1, -1),
                _ => (180, 240, -1, -1),
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct DaLayoutPreview(ObjectSubclass<imp::DaLayoutPreview>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for DaLayoutPreview {
    fn default() -> Self {
        glib::Object::new()
    }
}

/// Fill and outline colors for one display.
struct Style {
    fill: gdk::RGBA,
    outline: gdk::RGBA,
    border: f32,
}

/// A palette color of libadwaita (`@orange_3`, `@blue_3`, ...). They are defined in light and
/// dark style alike, so the color is looked up through the style context; the fallback is the
/// light value of the palette.
#[allow(deprecated)]
pub(super) fn palette(widget: &impl IsA<gtk::Widget>, name: &str, fallback: &str) -> gdk::RGBA {
    widget
        .style_context()
        .lookup_color(name)
        .unwrap_or_else(|| gdk::RGBA::parse(fallback).expect("valid color"))
}

impl DaLayoutPreview {
    pub fn set_displays(&self, displays: Vec<DisplayEntry>) {
        let imp = self.imp();
        if imp.cursor.get().is_some_and(|i| i >= displays.len()) {
            imp.cursor.set(None);
        }
        imp.displays.replace(displays);
        self.update_description();
        self.queue_draw();
    }

    pub fn set_selection(&self, target: Option<&str>, reference: Option<&str>) {
        let imp = self.imp();
        imp.target.replace(target.map(str::to_owned));
        imp.reference.replace(reference.map(str::to_owned));
        self.update_description();
        self.queue_draw();
    }

    /// Emit `display-selected` for the display at `index`.
    fn select(&self, index: usize) {
        let connector = self
            .imp()
            .displays
            .borrow()
            .get(index)
            .map(|d| d.connector.clone());
        if let Some(connector) = connector {
            self.emit_by_name::<()>("display-selected", &[&connector]);
        }
    }

    /// Index of the display that is the target now, else the first one.
    fn home_index(&self) -> Option<usize> {
        let imp = self.imp();
        let displays = imp.displays.borrow();
        let target = imp.target.borrow();
        target
            .as_deref()
            .and_then(|t| {
                displays
                    .iter()
                    .position(|d| d.connectors.iter().any(|c| c == t))
            })
            .or(if displays.is_empty() { None } else { Some(0) })
    }

    fn keyboard_visible(&self) -> bool {
        self.has_focus() && self.state_flags().contains(gtk::StateFlags::FOCUS_VISIBLE)
    }

    fn focus_changed(&self) {
        let imp = self.imp();
        if self.has_focus() {
            if imp.cursor.get().is_none() {
                imp.cursor.set(self.home_index());
            }
        } else {
            imp.cursor.set(None);
        }
        self.update_description();
        self.queue_draw();
    }

    fn key_pressed(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        let dir = match key {
            gdk::Key::Left | gdk::Key::KP_Left => Some(Dir::Left),
            gdk::Key::Right | gdk::Key::KP_Right => Some(Dir::Right),
            gdk::Key::Up | gdk::Key::KP_Up => Some(Dir::Up),
            gdk::Key::Down | gdk::Key::KP_Down => Some(Dir::Down),
            _ => None,
        };
        let imp = self.imp();
        if let Some(dir) = dir {
            let from = imp.cursor.get().or_else(|| self.home_index());
            let to = from.and_then(|from| preview::neighbor(&self.rects(), from, dir));
            if let Some(to) = to {
                imp.cursor.set(Some(to));
                self.update_description();
                self.queue_draw();
            }
            return glib::Propagation::Stop;
        }
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter | gdk::Key::space => {
                if let Some(i) = imp.cursor.get().or_else(|| self.home_index()) {
                    imp.cursor.set(Some(i));
                    self.select(i);
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    pub fn connect_display_selected<F: Fn(&Self, &str) + 'static>(
        &self,
        f: F,
    ) -> glib::SignalHandlerId {
        self.connect_local("display-selected", false, move |args| {
            let obj = args[0].get::<Self>().expect("signal receiver");
            let connector = args[1].get::<String>().expect("connector argument");
            f(&obj, &connector);
            None
        })
    }

    /// Screen reader text: the label names the widget. The description tells about the display
    /// under the keyboard cursor while the widget has the focus, else about all displays, with
    /// number, name, size, position and role.
    fn update_description(&self) {
        let imp = self.imp();
        let displays = imp.displays.borrow();
        let total = displays.len();
        let describe = |d: &DisplayEntry| display_description(d, total, self.role_kind(d));
        let cursor = imp
            .cursor
            .get()
            .filter(|_| self.has_focus())
            .and_then(|i| displays.get(i));
        let text = match cursor {
            Some(d) => {
                let hint = gettext(
                    "Arrow keys move between displays, Enter selects the display to align.",
                );
                format!("{} {hint}", describe(d))
            }
            None => displays.iter().map(describe).collect::<Vec<_>>().join(" "),
        };
        self.update_property(&[
            gtk::accessible::Property::Label(&gettext("Layout of the connected displays")),
            gtk::accessible::Property::Description(&text),
        ]);
    }

    fn role_kind(&self, d: &DisplayEntry) -> Option<Role> {
        let imp = self.imp();
        let is = |c: &RefCell<Option<String>>| {
            c.borrow()
                .as_deref()
                .is_some_and(|c| d.connectors.iter().any(|x| x == c))
        };
        if is(&imp.target) {
            Some(Role::Target)
        } else if is(&imp.reference) {
            Some(Role::Reference)
        } else {
            None
        }
    }

    fn rects(&self) -> Vec<Rect> {
        self.imp()
            .displays
            .borrow()
            .iter()
            .map(|d| d.rect)
            .collect()
    }

    fn fit(&self, rects: &[Rect]) -> Option<Fit> {
        preview::fit(
            rects,
            f64::from(self.width()),
            f64::from(self.height()),
            MARGIN,
        )
    }

    /// Index of the display under a widget point.
    fn display_at(&self, x: f64, y: f64) -> Option<usize> {
        let rects = self.rects();
        let fit = self.fit(&rects)?;
        preview::hit_test(&rects, &fit, x, y)
    }

    fn style_for(&self, d: &DisplayEntry, dark: bool, high_contrast: bool) -> Style {
        let imp = self.imp();
        let is = |c: &RefCell<Option<String>>| {
            c.borrow()
                .as_deref()
                .is_some_and(|c| d.connectors.iter().any(|x| x == c))
        };
        let (target, reference) = (is(&imp.target), is(&imp.reference));
        // Orange: display to align. Blue: reference. Darker shades in light mode for contrast.
        // High contrast: the strongest shades, thicker borders, stronger fill.
        let (color, border) = if target {
            let (n, f) = match (dark, high_contrast) {
                (true, false) => ("orange_2", "#ffa348"),
                (true, true) => ("orange_1", "#ffbe6f"),
                (false, false) => ("orange_4", "#e66100"),
                (false, true) => ("orange_5", "#c64600"),
            };
            (
                Some(palette(self, n, f)),
                if high_contrast { 4.0 } else { 3.0 },
            )
        } else if reference {
            let (n, f) = match (dark, high_contrast) {
                (true, false) => ("blue_2", "#62a0ea"),
                (true, true) => ("blue_1", "#99c1f1"),
                (false, false) => ("blue_4", "#1c71d8"),
                (false, true) => ("blue_5", "#1a5fb4"),
            };
            (
                Some(palette(self, n, f)),
                if high_contrast { 4.0 } else { 3.0 },
            )
        } else {
            (None, if high_contrast { 2.5 } else { 1.5 })
        };
        let fg = self.color();
        match color {
            Some(c) => Style {
                fill: gdk::RGBA::new(
                    c.red(),
                    c.green(),
                    c.blue(),
                    if high_contrast { 0.35 } else { 0.22 },
                ),
                outline: c,
                border,
            },
            None => Style {
                fill: gdk::RGBA::new(fg.red(), fg.green(), fg.blue(), 0.07),
                outline: gdk::RGBA::new(
                    fg.red(),
                    fg.green(),
                    fg.blue(),
                    if high_contrast { 0.9 } else { 0.35 },
                ),
                border,
            },
        }
    }

    fn role_of(&self, d: &DisplayEntry) -> Option<String> {
        self.role_kind(d).map(|role| match role {
            Role::Target => gettext("Align"),
            Role::Reference => gettext("Reference"),
        })
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let displays = self.imp().displays.borrow();
        let rects: Vec<Rect> = displays.iter().map(|d| d.rect).collect();
        let Some(fit) = self.fit(&rects) else {
            return;
        };
        let manager = adw::StyleManager::default();
        let (dark, high_contrast) = (manager.is_dark(), manager.is_high_contrast());
        let fg = self.color();
        let cursor = if self.keyboard_visible() {
            self.imp().cursor.get()
        } else {
            None
        };

        for (i, d) in displays.iter().enumerate() {
            let full = preview::map_rect(&fit, &d.rect);
            let inner = (
                full.x + GAP / 2.0,
                full.y + GAP / 2.0,
                (full.w - GAP).max(1.0),
                (full.h - GAP).max(1.0),
            );
            let bounds = graphene::Rect::new(
                inner.0 as f32,
                inner.1 as f32,
                inner.2 as f32,
                inner.3 as f32,
            );
            let rounded = gsk::RoundedRect::from_rect(bounds, RADIUS);
            let style = self.style_for(d, dark, high_contrast);

            snapshot.push_rounded_clip(&rounded);
            snapshot.append_color(&style.fill, &bounds);
            snapshot.pop();
            snapshot.append_border(
                &rounded,
                &[style.border; 4],
                &[style.outline, style.outline, style.outline, style.outline],
            );

            self.draw_labels(snapshot, d, bounds, &fg, &style.outline);

            // The keyboard cursor: a ring in the text color, outside the display's own border.
            // Blue and orange already mean "reference" and "display to align", and the system
            // accent can be either of them, so the accent is not used for the ring. The
            // focus outline of the whole widget (libadwaita) follows the accent.
            if cursor == Some(i) {
                let ring = gsk::RoundedRect::from_rect(
                    graphene::Rect::new(
                        bounds.x() - 4.0,
                        bounds.y() - 4.0,
                        bounds.width() + 8.0,
                        bounds.height() + 8.0,
                    ),
                    RADIUS + 4.0,
                );
                snapshot.append_border(&ring, &[3.0; 4], &[fg; 4]);
            }
        }
    }

    /// Number, name and connector, centered. When there is no space for all of it, only the
    /// number is drawn.
    fn draw_labels(
        &self,
        snapshot: &gtk::Snapshot,
        d: &DisplayEntry,
        bounds: graphene::Rect,
        fg: &gdk::RGBA,
        accent: &gdk::RGBA,
    ) {
        let esc = |s: &str| glib::markup_escape_text(s);
        let width = (bounds.width() - 12.0).max(1.0);
        let number = format!("<span size='xx-large' weight='bold'>{}</span>", d.number);
        let full = format!(
            "{number}\n{}\n<span size='small' alpha='70%'>{}</span>",
            esc(&d.name),
            esc(&d.connectors.join(" · ")),
        );
        let make = |markup: &str| {
            let layout = self.create_pango_layout(None);
            layout.set_markup(markup);
            layout.set_width((width * pango::SCALE as f32) as i32);
            layout.set_ellipsize(pango::EllipsizeMode::End);
            layout.set_alignment(pango::Alignment::Center);
            layout
        };
        let mut layout = make(&full);
        let mut size = layout.pixel_size();
        if (size.1 as f32) > bounds.height() - 8.0 {
            layout = make(&number);
            size = layout.pixel_size();
        }
        if (size.1 as f32) > bounds.height() {
            return;
        }
        let x = bounds.x() + (bounds.width() - width) / 2.0;
        let y = bounds.y() + (bounds.height() - size.1 as f32) / 2.0;
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x, y));
        snapshot.append_layout(&layout, fg);
        snapshot.restore();

        // "Align" / "Reference" tag in the top-left corner, when there is room.
        if let Some(role) = self.role_of(d) {
            let tag = self.create_pango_layout(None);
            tag.set_markup(&format!(
                "<span size='small' weight='bold'>{}</span>",
                esc(&role)
            ));
            let t = tag.pixel_size();
            if bounds.width() > (t.0 + 24) as f32
                && bounds.height() > (t.1 + 24) as f32 + size.1 as f32
            {
                snapshot.save();
                snapshot.translate(&graphene::Point::new(bounds.x() + 10.0, bounds.y() + 8.0));
                snapshot.append_layout(&tag, accent);
                snapshot.restore();
            }
        }
    }
}
