// SPDX-License-Identifier: BSD-2-Clause

use adw::subclass::prelude::*;
use gtk::{gio, glib, prelude::*};

use crate::config;

mod imp {
    use super::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/me/dusansimic/DisplayAlignment/ui/window.ui")]
    pub struct DaWindow {}

    #[glib::object_subclass]
    impl ObjectSubclass for DaWindow {
        const NAME: &'static str = "DaWindow";
        type Type = super::DaWindow;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DaWindow {
        fn constructed(&self) {
            self.parent_constructed();

            if config::PROFILE == "Devel" {
                self.obj().add_css_class("devel");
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
}
