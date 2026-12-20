// SPDX-License-Identifier: BSD-2-Clause

use std::ops::ControlFlow;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};

use crate::{config, ui::DaWindow, version};

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct DaApplication {}

    #[glib::object_subclass]
    impl ObjectSubclass for DaApplication {
        const NAME: &'static str = "DaApplication";
        type Type = super::DaApplication;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for DaApplication {}

    impl ApplicationImpl for DaApplication {
        fn activate(&self) {
            self.parent_activate();

            let app = self.obj();
            if let Some(window) = app.active_window() {
                window.present();
                return;
            }
            DaWindow::new(app.upcast_ref()).present();
        }

        fn startup(&self) {
            self.parent_startup();

            let app = self.obj();
            app.set_accels_for_action("app.quit", &["<Control>q"]);
            app.set_accels_for_action("window.close", &["<Control>w"]);
            app.set_accels_for_action("win.shortcuts", &["<Control>question", "<Control>slash"]);
            app.set_accels_for_action("win.refresh", &["F5", "<Control>r"]);

            let quit = gio::ActionEntry::builder("quit")
                .activate(|app: &super::DaApplication, _, _| app.quit())
                .build();
            let about = gio::ActionEntry::builder("about")
                .activate(|app: &super::DaApplication, _, _| {
                    if let Some(window) = app.active_window() {
                        crate::ui::about_dialog().present(Some(&window));
                    }
                })
                .build();
            app.add_action_entries([quit, about]);
        }
    }

    impl GtkApplicationImpl for DaApplication {}
    impl AdwApplicationImpl for DaApplication {}
}

glib::wrapper! {
    pub struct DaApplication(ObjectSubclass<imp::DaApplication>)
        @extends gio::Application, gtk::Application, adw::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

impl DaApplication {
    pub fn new() -> Self {
        let app: Self = glib::Object::builder()
            .property("application-id", config::APP_ID)
            .property("resource-base-path", config::PATH_ID)
            .build();

        app.add_main_option(
            "version",
            glib::Char::from(b'V'),
            glib::OptionFlags::NONE,
            glib::OptionArg::None,
            "Print the version and exit",
            None,
        );
        app.connect_handle_local_options(|_, options| {
            if options.contains("version") {
                println!("display-alignment {}", version::display_version());
                return ControlFlow::Break(glib::ExitCode::SUCCESS);
            }
            ControlFlow::Continue(())
        });
        app
    }
}

impl Default for DaApplication {
    fn default() -> Self {
        Self::new()
    }
}
