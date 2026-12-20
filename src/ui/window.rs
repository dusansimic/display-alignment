// SPDX-License-Identifier: BSD-2-Clause
//! The main window (Mockup A, with the error states of Mockup E).
//!
//! All decisions are in [`WindowModel`]; the window copies its state to the widgets. The D-Bus
//! calls are async and run on the glib main context (`glib::spawn_future_local`).

use std::cell::{Cell, RefCell};

use adw::{prelude::*, subclass::prelude::*};
use futures_util::StreamExt;
use gettextrs::gettext;
use gtk::{gio, glib};

use display_alignment::{
    dbus::{
        State,
        display_config::{self, DisplayConfigProxy},
        read_state,
    },
    layout::{Axis, Capture},
    viewmodel::{Screen, WindowModel},
};

use super::DaLayoutPreview;
use crate::{
    config,
    session::{self, Outcome},
};

/// Debug builds only: `DA_START_ALIGNMENT=<target>,<reference>` (connector names) opens the
/// overlays at start, without a click. It is for the headless tests (see docs/manual-tests.md).
fn debug_autostart() -> Option<(String, String)> {
    if config::PROFILE != "Devel" {
        return None;
    }
    let value = std::env::var("DA_START_ALIGNMENT").ok()?;
    let (target, reference) = value.split_once(',')?;
    Some((target.trim().to_owned(), reference.trim().to_owned()))
}

/// What the toast says about a capture, until P5 applies it.
fn capture_text(capture: Capture) -> String {
    let axis = match capture.axis {
        Axis::X => "x",
        Axis::Y => "y",
    };
    gettext("Guide line captured: {axis} = {value} px (reference line at {reference} px).")
        .replace("{axis}", axis)
        .replace("{value}", &capture.target_pos.to_string())
        .replace("{reference}", &capture.reference_pos.to_string())
}

mod imp {
    use super::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/me/dusansimic/DisplayAlignment/ui/window.ui")]
    pub struct DaWindow {
        #[template_child]
        pub toast_overlay: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub refresh_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub locked_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub preview: TemplateChild<DaLayoutPreview>,
        #[template_child]
        pub target_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub reference_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub info_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub info_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub start_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub status_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub retry_button: TemplateChild<gtk::Button>,

        pub model: RefCell<WindowModel>,
        /// Set while the widgets are written from the model, so their signals are ignored.
        pub syncing: Cell<bool>,
        /// Number of the newest reload. An older answer that arrives later is dropped.
        pub generation: Cell<u64>,
        pub proxy: RefCell<Option<DisplayConfigProxy<'static>>>,
        pub watcher: RefCell<Option<glib::JoinHandle<()>>>,
        /// `DA_START_ALIGNMENT` (debug builds): start once after the first state load.
        pub autostart: RefCell<Option<(String, String)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DaWindow {
        const NAME: &'static str = "DaWindow";
        type Type = super::DaWindow;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            DaLayoutPreview::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl DaWindow {
        #[template_callback]
        fn on_refresh_clicked(&self) {
            self.obj().reload();
        }

        #[template_callback]
        fn on_target_selected(&self) {
            if self.syncing.get() {
                return;
            }
            let index = self.target_row.selected() as usize;
            let connector = self
                .model
                .borrow()
                .displays()
                .get(index)
                .map(|d| d.connector.clone());
            if let Some(connector) = connector {
                self.model.borrow_mut().select_target(&connector);
                self.obj().sync();
            }
        }

        #[template_callback]
        fn on_reference_selected(&self) {
            if self.syncing.get() {
                return;
            }
            let index = self.reference_row.selected() as usize;
            let connector = self
                .model
                .borrow()
                .displays()
                .get(index)
                .map(|d| d.connector.clone());
            if let Some(connector) = connector {
                self.model.borrow_mut().select_reference(&connector);
                self.obj().sync();
            }
        }

        #[template_callback]
        fn on_start_clicked(&self) {
            let pair = self
                .model
                .borrow()
                .start_pair()
                .map(|(t, r)| (t.to_owned(), r.to_owned()));
            if let Some((target, reference)) = pair {
                self.obj().start_alignment(&target, &reference);
            }
        }
    }

    impl ObjectImpl for DaWindow {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();

            if config::PROFILE == "Devel" {
                obj.add_css_class("devel");
            }

            self.preview.connect_display_selected(glib::clone!(
                #[weak]
                obj,
                move |_, connector| {
                    obj.imp().model.borrow_mut().select_target(connector);
                    obj.sync();
                }
            ));

            self.autostart.replace(debug_autostart());
            obj.sync();
            obj.reload();
        }

        fn dispose(&self) {
            if let Some(handle) = self.watcher.take() {
                handle.abort();
            }
        }
    }

    impl WidgetImpl for DaWindow {}
    impl WindowImpl for DaWindow {}
    impl ApplicationWindowImpl for DaWindow {}
    impl AdwApplicationWindowImpl for DaWindow {}
}

glib::wrapper! {
    pub struct DaWindow(ObjectSubclass<imp::DaWindow>)
        @extends gtk::Widget, gtk::Window, gtk::ApplicationWindow, adw::ApplicationWindow,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl DaWindow {
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    /// Read the state from Mutter and show it. Called at start, by the refresh button and on
    /// `MonitorsChanged`.
    fn reload(&self) {
        let imp = self.imp();
        let generation = imp.generation.get() + 1;
        imp.generation.set(generation);
        imp.refresh_button.set_sensitive(false);

        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let result = win.fetch_state().await;
                let imp = win.imp();
                if imp.generation.get() != generation {
                    return;
                }
                imp.refresh_button.set_sensitive(true);
                glib::g_debug!(
                    "display-alignment",
                    "state loaded: {}",
                    match &result {
                        Ok(state) => format!("{} logical monitors", state.logical_monitors.len()),
                        Err(error) => format!("error: {error}"),
                    }
                );
                imp.model
                    .borrow_mut()
                    .apply(result.as_ref().map_err(String::as_str));
                win.sync();
                // Debug only: start the alignment that `DA_START_ALIGNMENT` asked for.
                if let Some((target, reference)) = imp.autostart.take()
                    && imp.model.borrow().screen() == &Screen::Ready
                {
                    win.start_alignment(&target, &reference);
                }
            }
        ));
    }

    /// Open the overlays. P4 only shows what the session returned; P5 aligns and applies.
    fn start_alignment(&self, target: &str, reference: &str) {
        let win = self.clone();
        session::start_alignment(self, target, reference, move |outcome| match outcome {
            Outcome::Captured(capture) => {
                glib::g_message!("display-alignment", "alignment captured: {capture:?}");
                win.toast(&capture_text(capture));
            }
            Outcome::Cancelled(reason) => {
                glib::g_message!("display-alignment", "alignment cancelled: {reason:?}");
                if let Some(text) = reason.message() {
                    win.toast(&text);
                }
            }
        });
    }

    fn toast(&self, text: &str) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(6);
        self.imp().toast_overlay.add_toast(toast);
    }

    /// Connect on first use, then read the state.
    pub(crate) async fn fetch_state(&self) -> Result<State, String> {
        let existing = self.imp().proxy.borrow().clone();
        let proxy = match existing {
            Some(proxy) => proxy,
            None => {
                let proxy = display_config::connect().await.map_err(|e| {
                    gettext("Cannot connect to the session bus: {error}")
                        .replace("{error}", &e.to_string())
                })?;
                if self.imp().proxy.borrow().is_none() {
                    self.imp().proxy.replace(Some(proxy.clone()));
                    self.watch(proxy.clone());
                }
                proxy
            }
        };
        read_state(&proxy).await.map_err(|e| e.to_string())
    }

    /// The D-Bus proxy, once the first state was read.
    pub(crate) fn proxy(&self) -> Option<DisplayConfigProxy<'static>> {
        self.imp().proxy.borrow().clone()
    }

    /// Reload on every `MonitorsChanged` until the window is gone.
    fn watch(&self, proxy: DisplayConfigProxy<'static>) {
        let weak = self.downgrade();
        let handle = glib::spawn_future_local(async move {
            let Ok(mut signals) = proxy.receive_monitors_changed().await else {
                return;
            };
            while signals.next().await.is_some() {
                let Some(win) = weak.upgrade() else {
                    return;
                };
                win.reload();
            }
        });
        self.imp().watcher.replace(Some(handle));
    }

    /// Copy the model to the widgets.
    fn sync(&self) {
        let imp = self.imp();
        imp.syncing.set(true);
        let model = imp.model.borrow();

        match model.screen() {
            Screen::Ready => imp.stack.set_visible_child_name("main"),
            other => {
                let (icon, title, description, retry) = match other {
                    Screen::Loading => (
                        "content-loading-symbolic",
                        gettext("Loading Displays"),
                        String::new(),
                        false,
                    ),
                    Screen::SingleDisplay => (
                        "video-display-symbolic",
                        gettext("Only One Display"),
                        gettext(
                            "Connect another display to align it. The window updates by itself.",
                        ),
                        false,
                    ),
                    Screen::Unavailable(error) => (
                        "dialog-warning-symbolic",
                        gettext("Display Settings Not Available"),
                        gettext(
                            "Display Alignment needs the GNOME display service (org.gnome.Mutter.DisplayConfig). Run it in a GNOME session.",
                        ) + "\n\n"
                            + error,
                        true,
                    ),
                    Screen::Ready => unreachable!(),
                };
                imp.status_page.set_icon_name(Some(icon));
                imp.status_page.set_title(&title);
                imp.status_page.set_description(Some(&description));
                imp.retry_button.set_visible(retry);
                imp.stack.set_visible_child_name("status");
            }
        }

        imp.locked_banner.set_title(&WindowModel::locked_text());
        imp.locked_banner.set_revealed(model.locked());

        imp.preview.set_displays(model.displays().to_vec());
        imp.preview.set_selection(model.target(), model.reference());

        let labels: Vec<String> = (0..model.displays().len())
            .map(|i| model.row_label(i))
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let list = gtk::StringList::new(&labels);
        for (row, selected) in [
            (&*imp.target_row, model.target_index()),
            (&*imp.reference_row, model.reference_index()),
        ] {
            row.set_model(Some(&list));
            row.set_selected(selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
        }

        match model.info() {
            Some(text) => {
                imp.info_label.set_label(&text);
                imp.info_box.set_visible(true);
            }
            None => imp.info_box.set_visible(false),
        }
        imp.start_button.set_sensitive(model.can_start());

        drop(model);
        imp.syncing.set(false);
    }
}
