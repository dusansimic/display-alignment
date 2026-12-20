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
    apply::{self, ApplyError, ChangeStatus, LastChange},
    dbus::{
        State,
        display_config::{self, DisplayConfigProxy},
        read_state,
    },
    viewmodel::{Screen, WindowModel},
};

use super::DaLayoutPreview;
use crate::{
    config,
    session::{self, Captured, Outcome},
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
        pub error_banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub result_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub result_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub undo_button: TemplateChild<gtk::Button>,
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
        /// The change that was applied last, for the result row and Undo.
        pub last_change: RefCell<Option<LastChange>>,
        /// The preview has the keyboard focus once, when the displays show for the first time.
        pub focus_set: Cell<bool>,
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
        fn on_error_dismissed(&self) {
            self.error_banner.set_revealed(false);
        }

        #[template_callback]
        fn on_undo_clicked(&self) {
            self.obj().undo_last_change();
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

            let refresh = gio::ActionEntry::builder("refresh")
                .activate(|win: &super::DaWindow, _, _| win.reload())
                .build();
            let shortcuts = gio::ActionEntry::builder("shortcuts")
                .activate(|win: &super::DaWindow, _, _| {
                    crate::ui::shortcuts_dialog().present(Some(win));
                })
                .build();
            obj.add_action_entries([refresh, shortcuts]);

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

    /// After the window was locked (overlays, apply): GTK drops the focus of a window that
    /// becomes insensitive, so put it back: on the Start button, else on the preview.
    pub(crate) fn restore_focus(&self) {
        let imp = self.imp();
        if imp.stack.visible_child_name().as_deref() != Some("main") {
            return;
        }
        if imp.start_button.is_sensitive() {
            imp.start_button.grab_focus();
        } else {
            imp.preview.grab_focus();
        }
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
                if let Ok(state) = &result {
                    win.refresh_last_change(state);
                }
                // Debug only: start the alignment that `DA_START_ALIGNMENT` asked for.
                if let Some((target, reference)) = imp.autostart.take()
                    && imp.model.borrow().screen() == &Screen::Ready
                {
                    // Show the same selection in the window, so the UI matches the overlays.
                    {
                        let mut model = imp.model.borrow_mut();
                        model.select_reference(&reference);
                        model.select_target(&target);
                    }
                    win.sync();
                    win.start_alignment(&target, &reference);
                }
            }
        ));
    }

    /// Open the overlays. A capture goes to [`Self::apply_capture`].
    fn start_alignment(&self, target: &str, reference: &str) {
        self.imp().error_banner.set_revealed(false);
        let win = self.clone();
        session::start_alignment(self, target, reference, move |outcome| match outcome {
            Outcome::Captured(captured) => {
                tracing::info!(capture = ?captured.capture, "alignment captured");
                win.apply_capture(captured);
            }
            Outcome::Cancelled(reason) => {
                tracing::info!(?reason, "alignment cancelled");
                if let Some(text) = reason.message() {
                    win.show_error(&text);
                }
            }
        });
    }

    /// Align, verify and apply (persistent: GNOME Shell asks "Keep these display settings?").
    fn apply_capture(&self, captured: Captured) {
        let Some(proxy) = self.proxy() else {
            self.show_error(
                &ApplyError::Failed("no connection to the display service".into()).message(),
            );
            return;
        };
        self.set_sensitive(false);
        let win = self.clone();
        glib::spawn_future_local(async move {
            let Captured {
                capture,
                state,
                target,
                reference,
            } = captured;
            let result = apply::align_and_apply(&proxy, &state, &target, &reference, capture).await;
            win.set_sensitive(true);
            win.restore_focus();
            match result {
                Ok(change) => {
                    win.imp().last_change.replace(Some(change));
                    win.show_last_change(ChangeStatus::Applied);
                    win.toast_aligned();
                }
                Err(error) => {
                    tracing::warn!(?error, "alignment not applied");
                    win.show_error(&error.message());
                }
            }
        });
    }

    /// Restore the layout from before the last change (verify first, then persistent).
    fn undo_last_change(&self) {
        let (Some(proxy), Some(change)) = (self.proxy(), self.imp().last_change.borrow().clone())
        else {
            return;
        };
        self.set_sensitive(false);
        let win = self.clone();
        glib::spawn_future_local(async move {
            let result = apply::undo(&proxy, &change).await;
            win.set_sensitive(true);
            win.restore_focus();
            match result {
                Ok(()) => {
                    win.imp().last_change.replace(None);
                    win.show_last_change(ChangeStatus::Changed);
                    win.toast(&gettext("Previous layout restored"));
                }
                Err(error) => {
                    tracing::warn!(?error, "undo failed");
                    win.show_error(&error.message());
                    // The layout is not the applied one any more: the row must tell the truth.
                    win.reload();
                }
            }
        });
    }

    /// Compare the new state with the last change: it can be reverted by the Shell dialog.
    fn refresh_last_change(&self, state: &State) {
        let status = self
            .imp()
            .last_change
            .borrow()
            .as_ref()
            .map(|change| change.status(state));
        match status {
            Some(ChangeStatus::Changed) => {
                self.imp().last_change.replace(None);
                self.show_last_change(ChangeStatus::Changed);
            }
            Some(status) => self.show_last_change(status),
            None => {}
        }
    }

    /// Show or hide the result row. Undo is only for an applied change.
    fn show_last_change(&self, status: ChangeStatus) {
        let imp = self.imp();
        let text = imp
            .last_change
            .borrow()
            .as_ref()
            .and_then(|change| change.row_text(status));
        imp.result_group.set_visible(text.is_some());
        imp.result_row.set_subtitle(&text.unwrap_or_default());
        imp.undo_button.set_visible(status == ChangeStatus::Applied);
    }

    fn show_error(&self, text: &str) {
        let banner = &self.imp().error_banner;
        banner.set_title(text);
        banner.set_revealed(true);
    }

    fn toast(&self, text: &str) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(6);
        self.imp().toast_overlay.add_toast(toast);
    }

    /// "Displays aligned", with a button that goes back to the selection.
    fn toast_aligned(&self) {
        let toast = adw::Toast::new(&gettext("Displays aligned"));
        toast.set_button_label(Some(&gettext("Align Another")));
        toast.set_timeout(10);
        toast.connect_button_clicked(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_| {
                win.imp().target_row.grab_focus();
            }
        ));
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
            Screen::Ready => {
                imp.stack.set_visible_child_name("main");
                // Keyboard users start at the preview, where the target is picked.
                if !imp.focus_set.replace(true) {
                    imp.preview.grab_focus();
                }
            }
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
        sync_combo_row(&imp.target_row, &labels, model.target_index());
        sync_combo_row(&imp.reference_row, &labels, model.reference_index());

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

/// Write the labels and the selection to a combo row, and touch only what differs.
///
/// A combo row notifies `selected` from inside the activation of its own pop-over list. To replace
/// its model there, or to set a selection that is already set, makes GTK queue more
/// notifications. They arrive after the `syncing` flag of the window is false again, and every
/// one starts another sync: the window loops at 100 % CPU (the freeze when the reference was
/// picked from the drop-down). A call with the state that the row already has changes nothing.
fn sync_combo_row(row: &adw::ComboRow, labels: &[String], selected: Option<usize>) {
    let up_to_date = row
        .model()
        .and_then(|model| model.downcast::<gtk::StringList>().ok())
        .is_some_and(|list| {
            list.n_items() as usize == labels.len()
                && labels
                    .iter()
                    .enumerate()
                    .all(|(i, label)| list.string(i as u32).as_deref() == Some(label.as_str()))
        });
    if !up_to_date {
        let items: Vec<&str> = labels.iter().map(String::as_str).collect();
        row.set_model(Some(&gtk::StringList::new(&items)));
    }
    let selected = selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
    if row.selected() != selected {
        row.set_selected(selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a display (GTK is initialized): run it in the headless container, never on a
    /// desktop session: `mise run headless:exec -- cargo test --bin display-alignment -- --ignored`.
    #[test]
    #[ignore = "needs a display, see the doc comment"]
    fn sync_combo_row_touches_only_what_changed() {
        adw::init().expect("no display");
        let labels: Vec<String> = ["1 · A", "2 · B", "3 · C"].map(String::from).to_vec();
        let row = adw::ComboRow::new();
        let notified = std::rc::Rc::new(Cell::new(0));
        let models = std::rc::Rc::new(Cell::new(0));
        row.connect_selected_notify({
            let notified = notified.clone();
            move |_| notified.set(notified.get() + 1)
        });
        row.connect_model_notify({
            let models = models.clone();
            move |_| models.set(models.get() + 1)
        });

        sync_combo_row(&row, &labels, Some(1));
        assert_eq!(row.selected(), 1);
        assert_eq!(models.get(), 1);
        let (n, m) = (notified.get(), models.get());

        // The same state again: no new model, no notification.
        sync_combo_row(&row, &labels, Some(1));
        assert_eq!((notified.get(), models.get()), (n, m));

        // Another selection: the model stays, one notification.
        sync_combo_row(&row, &labels, Some(2));
        assert_eq!((row.selected(), models.get()), (2, m));
        assert_eq!(notified.get(), n + 1);

        // Other labels: the model is replaced.
        sync_combo_row(&row, &labels[..2], Some(0));
        assert_eq!((row.selected(), row.model().unwrap().n_items()), (0, 2));
        assert_eq!(models.get(), m + 1);
    }
}
