// SPDX-License-Identifier: BSD-2-Clause
//! The About dialog and the keyboard shortcuts dialog.

use adw::prelude::*;
use gettextrs::gettext;

use crate::{config, version};

/// Website and issue tracker of the project.
const WEBSITE: &str = "https://github.com/dusansimic/display-alignment";
const ISSUES: &str = "https://github.com/dusansimic/display-alignment/issues";

/// The About dialog (`AdwAboutDialog`). The version is the git tag of the build.
pub fn about_dialog() -> adw::AboutDialog {
    let dialog = adw::AboutDialog::builder()
        .application_name(gettext("Display Alignment"))
        .application_icon(config::APP_ID)
        .version(version::display_version())
        .developer_name("Dušan Simić")
        .developers(["Dušan Simić"])
        .copyright("© 2026 Dušan Simić")
        .comments(gettext(
            "Line up the screens of a multi-monitor setup by matching a guide line across the gap.",
        ))
        .license_type(gtk::License::Bsd)
        .website(WEBSITE)
        .issue_url(ISSUES)
        .translator_credits(gettext("translator-credits"))
        .build();
    if config::PROFILE == "Devel" {
        dialog.add_css_class("devel");
    }
    dialog
}

/// The keyboard shortcuts dialog (`AdwShortcutsDialog`, libadwaita 1.8): the main window and
/// the overlays. Accelerators separated by a space are alternatives.
pub fn shortcuts_dialog() -> adw::ShortcutsDialog {
    let dialog = adw::ShortcutsDialog::new();

    let sections = [
        (
            gettext("General"),
            vec![
                (gettext("Refresh Displays"), None, "F5 <Control>r"),
                (gettext("Keyboard Shortcuts"), None, "<Control>question"),
                (gettext("Close Window"), None, "<Control>w"),
                (gettext("Quit"), None, "<Control>q"),
            ],
        ),
        (
            gettext("Display Preview"),
            vec![
                (gettext("Move Between Displays"), None, "Left Right Up Down"),
                (gettext("Select as Display to Align"), None, "Return space"),
            ],
        ),
        (
            gettext("Alignment Overlays"),
            vec![
                (
                    gettext("Move the Line"),
                    Some(gettext(
                        "The guide line or the reference line, whichever display is highlighted. Hold Shift to move 10 pixels.",
                    )),
                    "Up Down Left Right",
                ),
                (
                    gettext("Next Box"),
                    Some(gettext(
                        "Move the guide line to the next box of the display to align",
                    )),
                    "space",
                ),
                (
                    gettext("Switch Between the Displays"),
                    Some(gettext("Choose which line the arrow keys move")),
                    "Tab",
                ),
                (
                    gettext("Reset the Reference Line"),
                    Some(gettext("Back to the center of the reference display")),
                    "Home",
                ),
                (gettext("Apply the Guide Line"), None, "Return"),
                (gettext("Cancel the Alignment"), None, "Escape"),
            ],
        ),
    ];
    for (title, items) in sections {
        let section = adw::ShortcutsSection::new(Some(&title));
        for (title, subtitle, accelerator) in items {
            let item = adw::ShortcutsItem::new(&title, accelerator);
            if let Some(subtitle) = subtitle {
                item.set_subtitle(&subtitle);
            }
            section.add(item);
        }
        dialog.add(section);
    }
    dialog
}
