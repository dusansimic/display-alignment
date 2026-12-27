// SPDX-License-Identifier: BSD-2-Clause
//! One fullscreen overlay window on one display: the reference crosshair or the edge boxes of
//! the display to align (Mockups B and C).
//!
//! The window owns the labels and the keyboard. The drawing and the pointer are in
//! [`DaGuideCanvas`]; the decisions are in `display_alignment::guides`. The window reports what
//! happened through one callback of type [`OverlayEvent`]; the session decides what to do.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib, subclass::prelude::*};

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
    /// An arrow key (`dx`, `dy` is its direction). The keyboard focus can be on either window
    /// (the compositor decides), so the session sends the step to the overlay that is active.
    Step { dx: i32, dy: i32, shift: bool },
    /// Enter. Also sent to the target overlay by the session.
    Confirm,
    /// Home: the reference line goes back to the center.
    ResetReference,
    /// Tab: the arrow keys go to the other overlay.
    SwitchDisplay,
    /// Space: the guide line goes to the next box of the target overlay.
    NextEdge,
    /// The pointer worked with a line of this overlay (hover in a box, drag of the reference
    /// line). The arrow keys follow it.
    Interact,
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
        #[template_child]
        pub card: TemplateChild<gtk::Box>,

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
            // Capture phase: Tab must not move the focus inside the window.
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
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

            self.canvas.connect_interact(glib::clone!(
                #[weak]
                obj,
                move || obj.emit(OverlayEvent::Interact)
            ));

            // High contrast: a stronger layer (see overlay.css). The canvas draws its own lines.
            let style = adw::StyleManager::default();
            obj.set_class_if(style.is_high_contrast());
            style.connect_high_contrast_notify(glib::clone!(
                #[weak]
                obj,
                move |style| obj.set_class_if(style.is_high_contrast())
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
        description: &str,
        view: View,
        scale: f64,
    ) -> Self {
        load_css();
        let obj: Self = glib::Object::builder().property("application", app).build();
        let imp = obj.imp();
        imp.title_label.set_label(title);
        imp.hint_label.set_label(hint);
        // Screen readers: the window is named by its title; the canvas, which has the focus,
        // says what the overlay is for and where its lines are.
        obj.set_title(Some(title));
        imp.canvas.set_accessible_text(title, description);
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

    fn set_class_if(&self, high_contrast: bool) {
        if high_contrast {
            self.add_css_class("high-contrast");
        } else {
            self.remove_css_class("high-contrast");
        }
    }

    /// Open fullscreen on the wanted monitor. The canvas has the keyboard focus, so the keys
    /// work at once and screen readers read the overlay.
    pub fn show_on_monitor(&self) {
        if let Some(monitor) = self.imp().monitor.borrow().as_ref() {
            self.fullscreen_on_monitor(monitor);
        }
        GtkWindowExt::set_focus(self, Some(&*self.imp().canvas));
        self.present();
    }

    /// Ask for the keyboard focus (Tab from the other overlay).
    pub fn take_focus(&self) {
        self.present();
        self.imp().canvas.grab_focus();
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
        // Shortcuts with Ctrl or Alt (Ctrl+Q, Ctrl+W) are for the application.
        if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        // The arrow keys move the line of the overlay that has the keyboard focus: the guide
        // line of the target, or the reference line.
        let step = |dx, dy| OverlayEvent::Step { dx, dy, shift };
        let event = match key {
            gdk::Key::Escape => OverlayEvent::Cancel,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => OverlayEvent::Confirm,
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab => OverlayEvent::SwitchDisplay,
            gdk::Key::space | gdk::Key::KP_Space => OverlayEvent::NextEdge,
            gdk::Key::Home | gdk::Key::KP_Home => OverlayEvent::ResetReference,
            gdk::Key::Up | gdk::Key::KP_Up => step(0, -1),
            gdk::Key::Down | gdk::Key::KP_Down => step(0, 1),
            gdk::Key::Left | gdk::Key::KP_Left => step(-1, 0),
            gdk::Key::Right | gdk::Key::KP_Right => step(1, 0),
            _ => return glib::Propagation::Proceed,
        };
        self.emit(event);
        glib::Propagation::Stop
    }

    /// Move the line of this overlay like the arrow keys do.
    pub fn step(&self, dx: i32, dy: i32, shift: bool) {
        self.imp().canvas.nudge_by_key(dx, dy, shift);
    }

    /// Space (target overlay): start the guide line or go to the next box.
    pub fn next_edge(&self) {
        self.imp().canvas.next_edge();
    }

    /// Home key (reference overlay): the lines go back to the center.
    pub fn reset_reference(&self) {
        self.imp().canvas.reset_reference();
    }

    /// Mark the overlay that gets the arrow keys: the card of the other one is dimmed.
    pub fn set_active(&self, active: bool) {
        let card = &*self.imp().card;
        if active {
            card.add_css_class("da-active");
        } else {
            card.remove_css_class("da-active");
        }
    }

    /// Position of the reference line of `axis` in layout coordinates (reference overlay).
    pub fn reference_pos(&self, axis: Axis) -> Option<i32> {
        self.imp().canvas.reference_pos(axis)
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
    match line.axis() {
        Axis::X => guides::to_layout(line.value, local_size.0, layout_size.0),
        Axis::Y => guides::to_layout(line.value, local_size.1, layout_size.1),
    }
}
