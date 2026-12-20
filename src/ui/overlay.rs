// SPDX-License-Identifier: BSD-2-Clause
//! One fullscreen overlay window on one display: the reference crosshair or the edge boxes of
//! the display to align (Mockups B and C).
//!
//! The window owns the labels and the keyboard. The drawing and the pointer are in
//! [`DaGuideCanvas`]; the decisions are in `display_alignment::guides`. The window reports what
//! happened through one callback of type [`OverlayEvent`]; the session decides what to do.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};

use display_alignment::{
    guides::{self, Line},
    layout::Axis,
};

use super::guide_canvas::{DaGuideCanvas, View};

/// What happened on an overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayEvent {
    /// Click or Enter with a guide line. The value is in local logical pixels of this window.
    Apply(Line),
    /// Esc.
    Cancel,
    /// An arrow key (`dx`, `dy` is its direction). Any overlay can have the keyboard focus, so
    /// the session sends the step to the target overlay.
    Step { dx: i32, dy: i32, shift: bool },
    /// Enter. Also sent to the target overlay by the session.
    Confirm,
    /// The window was closed by someone else (the compositor, the user).
    Closed,
}

type Callback = Rc<dyn Fn(OverlayEvent)>;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/me/dusansimic/DisplayAlignment/ui/overlay.ui")]
    pub struct DaOverlayWindow {
        #[template_child]
        pub canvas: TemplateChild<DaGuideCanvas>,
        #[template_child]
        pub title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub hint_label: TemplateChild<gtk::Label>,

        pub on_event: RefCell<Option<Callback>>,
        /// True while the session closes the window, so it is not reported as `Closed`.
        pub closing: Cell<bool>,
        pub monitor: RefCell<Option<gdk::Monitor>>,
    }

    impl std::fmt::Debug for DaOverlayWindow {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("DaOverlayWindow").finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DaOverlayWindow {
        const NAME: &'static str = "DaOverlayWindow";
        type Type = super::DaOverlayWindow;
        type ParentType = gtk::Window;

        fn class_init(klass: &mut Self::Class) {
            DaGuideCanvas::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DaOverlayWindow {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();

            let key = gtk::EventControllerKey::new();
            key.connect_key_pressed(glib::clone!(
                #[weak]
                obj,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, key, _, state| obj.key_pressed(key, state)
            ));
            obj.add_controller(key);

            self.canvas.connect_apply(glib::clone!(
                #[weak]
                obj,
                move |line| obj.emit(OverlayEvent::Apply(line))
            ));
        }
    }

    impl WidgetImpl for DaOverlayWindow {}

    impl WindowImpl for DaOverlayWindow {
        fn close_request(&self) -> glib::Propagation {
            if !self.closing.get() {
                self.obj().emit(OverlayEvent::Closed);
            }
            self.parent_close_request()
        }
    }
}

glib::wrapper! {
    pub struct DaOverlayWindow(ObjectSubclass<imp::DaOverlayWindow>)
        @extends gtk::Widget, gtk::Window,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl DaOverlayWindow {
    /// Create (but do not show) an overlay for `monitor`. `scale` is the real scale of the
    /// display from DisplayConfig.
    pub fn new(
        app: &gtk::Application,
        monitor: &gdk::Monitor,
        title: &str,
        hint: &str,
        view: View,
        scale: f64,
    ) -> Self {
        load_css();
        let obj: Self = glib::Object::builder().property("application", app).build();
        let imp = obj.imp();
        imp.title_label.set_label(title);
        imp.hint_label.set_label(hint);
        imp.canvas.set_scale(scale);
        imp.canvas.set_view(view);
        imp.monitor.replace(Some(monitor.clone()));
        obj
    }

    /// Report events to `f`. One callback only; a new one replaces the old one.
    pub fn connect_event<F: Fn(OverlayEvent) + 'static>(&self, f: F) {
        self.imp().on_event.replace(Some(Rc::new(f)));
    }

    fn emit(&self, event: OverlayEvent) {
        let callback = self.imp().on_event.borrow().clone();
        if let Some(callback) = callback {
            callback(event);
        }
    }

    /// Open fullscreen on the wanted monitor.
    pub fn show_on_monitor(&self) {
        if let Some(monitor) = self.imp().monitor.borrow().as_ref() {
            self.fullscreen_on_monitor(monitor);
        }
        self.present();
    }

    /// Close without an event.
    pub fn close_quietly(&self) {
        self.imp().closing.set(true);
        self.close();
    }

    /// Size of the drawing area in local logical pixels.
    pub fn local_size(&self) -> (i32, i32) {
        let canvas = &self.imp().canvas;
        (canvas.width(), canvas.height())
    }

    /// The window is on the wanted monitor, or the reason why not. Called by the session after
    /// the 2 second deadline.
    pub fn check_monitor(&self) -> Result<(), String> {
        let want = self.imp().monitor.borrow().clone();
        if !self.is_mapped() {
            return Err("the window was not shown".to_owned());
        }
        let got = self
            .surface()
            .and_then(|s| gdk::Display::default()?.monitor_at_surface(&s));
        match (want, got) {
            (Some(w), Some(g)) if w == g => Ok(()),
            (_, Some(g)) => Err(format!(
                "the window is on monitor {}",
                g.connector().as_deref().unwrap_or("?")
            )),
            _ => Err("the window has no monitor".to_owned()),
        }
    }

    fn key_pressed(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        let step = |dx, dy| OverlayEvent::Step { dx, dy, shift };
        let event = match key {
            gdk::Key::Escape => OverlayEvent::Cancel,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => OverlayEvent::Confirm,
            gdk::Key::Up | gdk::Key::KP_Up => step(0, -1),
            gdk::Key::Down | gdk::Key::KP_Down => step(0, 1),
            gdk::Key::Left | gdk::Key::KP_Left => step(-1, 0),
            gdk::Key::Right | gdk::Key::KP_Right => step(1, 0),
            _ => return glib::Propagation::Proceed,
        };
        self.emit(event);
        glib::Propagation::Stop
    }

    /// Move the guide line like the arrow keys do.
    pub fn step(&self, dx: i32, dy: i32, shift: bool) {
        self.imp().canvas.nudge_by_key(dx, dy, shift);
    }

    /// Apply the guide line like Enter does. Without a line nothing happens.
    pub fn confirm(&self) {
        self.imp().canvas.commit();
    }
}

/// Add the style of the overlays (dark layer, light text) once.
#[allow(deprecated)]
fn load_css() {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let provider = gtk::CssProvider::new();
        provider.load_from_resource("/me/dusansimic/DisplayAlignment/ui/overlay.css");
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
}

/// Convert a line of an overlay to a layout coordinate, with the logical size of the display
/// from DisplayConfig (not the scale of GDK).
pub fn line_to_layout(line: Line, local_size: (i32, i32), layout_size: (i32, i32)) -> i32 {
    match line.axis {
        Axis::X => guides::to_layout(line.value, local_size.0, layout_size.0),
        Axis::Y => guides::to_layout(line.value, local_size.1, layout_size.1),
    }
}
