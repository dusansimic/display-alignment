// SPDX-License-Identifier: BSD-2-Clause
//! View model of the main window: which displays exist, which two are selected, what the info
//! banner says and which screen is shown. No GTK, so the rules are tested without a display.

use gettextrs::gettext;

use crate::dbus::State;
use crate::layout::{Layout, Rect, Side, relation};

/// One display in the window. A mirrored group (one logical monitor with several connectors)
/// is one display.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayEntry {
    /// The id of the display: the first connector of its logical monitor.
    pub connector: String,
    /// All connectors of the group (more than one for mirrored displays).
    pub connectors: Vec<String>,
    /// Human readable name. A mirrored group joins the names with `+`.
    pub name: String,
    /// Position and logical size in layout coordinates.
    pub rect: Rect,
    pub primary: bool,
    pub builtin: bool,
    /// 1-based number, counted left to right, then top to bottom.
    pub number: usize,
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// Before the first answer from Mutter.
    Loading,
    /// Two or more displays: the preview and the selection.
    Ready,
    /// Zero or one display: nothing to align.
    SingleDisplay,
    /// Mutter is not reachable (not GNOME) or its answer is not usable. Holds the error text.
    Unavailable(String),
}

/// State behind the window.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowModel {
    displays: Vec<DisplayEntry>,
    screen: Screen,
    locked: bool,
    target: Option<String>,
    reference: Option<String>,
}

impl Default for WindowModel {
    fn default() -> Self {
        Self::new()
    }
}

/// Replace `{key}` placeholders in a translated string.
pub fn fill(template: String, values: &[(&str, &str)]) -> String {
    values.iter().fold(template, |text, (key, value)| {
        text.replace(&format!("{{{key}}}"), value)
    })
}

impl WindowModel {
    pub fn new() -> Self {
        Self {
            displays: Vec::new(),
            screen: Screen::Loading,
            locked: false,
            target: None,
            reference: None,
        }
    }

    pub fn displays(&self) -> &[DisplayEntry] {
        &self.displays
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// True when the system does not allow apps to change the display settings.
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Connector of the display to align.
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Connector of the reference display.
    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub fn target_index(&self) -> Option<usize> {
        self.index_of(self.target.as_deref()?)
    }

    pub fn reference_index(&self) -> Option<usize> {
        self.index_of(self.reference.as_deref()?)
    }

    fn index_of(&self, connector: &str) -> Option<usize> {
        self.displays
            .iter()
            .position(|d| d.connectors.iter().any(|c| c == connector))
    }

    /// Take the result of a state read. Keeps the selection by connector when the display is
    /// still there; else it picks a default.
    pub fn apply(&mut self, result: Result<&State, &str>) {
        let state = match result {
            Ok(state) => state,
            Err(message) => return self.fail(message.to_owned()),
        };
        let displays = match displays_of(state) {
            Ok(displays) => displays,
            Err(message) => return self.fail(message),
        };
        self.locked = state.apply_monitors_config_allowed == Some(false);
        self.displays = displays;
        self.screen = if self.displays.len() >= 2 {
            Screen::Ready
        } else {
            Screen::SingleDisplay
        };
        self.reselect();
    }

    fn fail(&mut self, message: String) {
        self.displays.clear();
        self.target = None;
        self.reference = None;
        self.locked = false;
        self.screen = Screen::Unavailable(message);
    }

    /// Keep the old connectors when they exist, else choose defaults. The reference defaults
    /// to the built-in display, else the primary one; the target to the first neighbor of the
    /// reference, else the first other display.
    fn reselect(&mut self) {
        let keep = |this: &Self, c: &Option<String>| {
            c.as_deref()
                .and_then(|c| this.index_of(c))
                .map(|i| this.displays[i].connector.clone())
        };
        let kept_target = keep(self, &self.target);
        let kept_reference = keep(self, &self.reference);

        let reference = kept_reference.or_else(|| {
            let avoid = kept_target.as_deref();
            let pick = |f: &dyn Fn(&DisplayEntry) -> bool| {
                self.displays
                    .iter()
                    .find(|d| Some(d.connector.as_str()) != avoid && f(d))
            };
            pick(&|d| d.builtin)
                .or_else(|| pick(&|d| d.primary))
                .or_else(|| pick(&|_| true))
                .map(|d| d.connector.clone())
        });
        let target = kept_target.or_else(|| {
            let reference_rect = reference
                .as_deref()
                .and_then(|c| self.index_of(c))
                .map(|i| self.displays[i].rect);
            let others = || {
                self.displays
                    .iter()
                    .filter(|d| Some(&d.connector) != reference.as_ref())
            };
            // Prefer a neighbor of the reference, so Start works without a change.
            others()
                .find(|d| reference_rect.is_some_and(|r| relation(&d.rect, &r).is_some()))
                .or_else(|| others().next())
                .map(|d| d.connector.clone())
        });
        self.target = target;
        self.reference = reference;
    }

    /// Select the display to align. When it is the reference now, the two swap, so a click
    /// in the preview never leaves the window in the "same display" state.
    pub fn select_target(&mut self, connector: &str) {
        let Some(i) = self.index_of(connector) else {
            return;
        };
        let new = self.displays[i].connector.clone();
        if self.reference_index() == Some(i) {
            self.reference = self.target.take();
        }
        self.target = Some(new);
    }

    /// Select the reference display. The target is not changed: when both are the same, the
    /// button is disabled and the banner tells why.
    pub fn select_reference(&mut self, connector: &str) {
        if let Some(i) = self.index_of(connector) {
            self.reference = Some(self.displays[i].connector.clone());
        }
    }

    /// Name for texts. When two displays have the same name, the connector is added.
    pub fn label(&self, index: usize) -> String {
        let d = &self.displays[index];
        let same = self.displays.iter().filter(|o| o.name == d.name).count();
        if same > 1 {
            format!("{} ({})", d.name, d.connectors.join(", "))
        } else {
            d.name.clone()
        }
    }

    /// Text of a combo row item: number, then name.
    pub fn row_label(&self, index: usize) -> String {
        format!("{} · {}", self.displays[index].number, self.label(index))
    }

    /// The selected pair when "Start Alignment" may run.
    pub fn start_pair(&self) -> Option<(&str, &str)> {
        if self.screen != Screen::Ready || self.locked {
            return None;
        }
        let (t, r) = (self.target_index()?, self.reference_index()?);
        (t != r).then(|| {
            (
                self.displays[t].connector.as_str(),
                self.displays[r].connector.as_str(),
            )
        })
    }

    /// Start needs two different displays. They do not have to share an edge.
    pub fn can_start(&self) -> bool {
        self.start_pair().is_some()
    }

    /// Relation of the target to the reference, if they share an edge.
    pub fn side(&self) -> Option<Side> {
        let (t, r) = (self.target_index()?, self.reference_index()?);
        if t == r {
            return None;
        }
        relation(&self.displays[t].rect, &self.displays[r].rect)
    }

    /// Text of the info banner under the selection. `None` outside of the `Ready` screen.
    pub fn info(&self) -> Option<String> {
        if self.screen != Screen::Ready {
            return None;
        }
        let (t, r) = (self.target_index()?, self.reference_index()?);
        if t == r {
            return Some(gettext(
                "Select two different displays. A display cannot be its own reference.",
            ));
        }
        let names = [("target", self.label(t)), ("reference", self.label(r))];
        let names: Vec<(&str, &str)> = names.iter().map(|(k, v)| (*k, v.as_str())).collect();
        Some(match self.side() {
            Some(Side::Right) => fill(
                gettext(
                    "{target} is right of {reference}. The box that you click sets its new side.",
                ),
                &names,
            ),
            Some(Side::Left) => fill(
                gettext(
                    "{target} is left of {reference}. The box that you click sets its new side.",
                ),
                &names,
            ),
            Some(Side::Above) => fill(
                gettext("{target} is above {reference}. The box that you click sets its new side."),
                &names,
            ),
            Some(Side::Below) => fill(
                gettext("{target} is below {reference}. The box that you click sets its new side."),
                &names,
            ),
            None => fill(
                gettext(
                    "{target} does not share an edge with {reference}. The box that you click sets on which side it goes.",
                ),
                &names,
            ),
        })
    }

    /// Text of the warning banner when the configuration is locked.
    pub fn locked_text() -> String {
        gettext(
            "Display configuration is locked. Your system does not allow apps to change display settings.",
        )
    }
}

/// What a display is in the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The display that will move.
    Target,
    /// The display that stays.
    Reference,
}

/// Text for screen readers about one display of the preview, for example
/// `Display 2 of 3: DELL U2720Q, DP-1, 2560 × 1440, at 0, 0. Display to align.`
pub fn display_description(d: &DisplayEntry, total: usize, role: Option<Role>) -> String {
    let mut text = fill(
        gettext(
            "Display {number} of {total}: {name}, {connectors}, {width} × {height}, at {x}, {y}.",
        ),
        &[
            ("number", &d.number.to_string()),
            ("total", &total.to_string()),
            ("name", &d.name),
            ("connectors", &d.connectors.join(" + ")),
            ("width", &d.rect.w.to_string()),
            ("height", &d.rect.h.to_string()),
            ("x", &d.rect.x.to_string()),
            ("y", &d.rect.y.to_string()),
        ],
    );
    match role {
        Some(Role::Target) => text.push_str(&gettext(" Display to align.")),
        Some(Role::Reference) => text.push_str(&gettext(" Reference display.")),
        None => {}
    }
    text
}

/// Displays of a state, ordered left to right, then top to bottom, and numbered from 1.
pub fn displays_of(state: &State) -> Result<Vec<DisplayEntry>, String> {
    let layout = Layout::from_state(state).map_err(|e| e.to_string())?;
    let mut displays: Vec<DisplayEntry> = state
        .logical_monitors
        .iter()
        .zip(&layout.items)
        .map(|(lm, item)| {
            let monitors: Vec<_> = lm.connectors().filter_map(|c| state.monitor(c)).collect();
            let name = monitors
                .iter()
                .map(|m| m.display_name())
                .collect::<Vec<_>>()
                .join(" + ");
            DisplayEntry {
                connector: lm.connectors().next().unwrap_or_default().to_owned(),
                connectors: lm.connectors().map(str::to_owned).collect(),
                name,
                rect: item.rect,
                primary: item.primary,
                builtin: monitors.iter().any(|m| m.is_builtin()),
                number: 0,
            }
        })
        .collect();
    displays.sort_by_key(|d| (d.rect.x, d.rect.y));
    for (i, d) in displays.iter_mut().enumerate() {
        d.number = i + 1;
    }
    Ok(displays)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> State {
        let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn model(name: &str) -> WindowModel {
        let mut m = WindowModel::new();
        m.apply(Ok(&fixture(name)));
        m
    }

    #[test]
    fn display_description_names_role_and_position() {
        let m = model("headless-3mon-scaled");
        let d = &m.displays()[1];
        let text = display_description(d, 3, Some(Role::Target));
        assert!(text.starts_with("Display 2 of 3: "), "{text}");
        assert!(text.contains(&d.name) && text.contains("Meta-1"), "{text}");
        assert!(text.ends_with("Display to align."), "{text}");
        assert!(display_description(d, 3, Some(Role::Reference)).ends_with("Reference display."));
        assert!(display_description(d, 3, None).ends_with('.'));
        assert!(!display_description(d, 3, None).contains("Reference"));
    }

    #[test]
    fn starts_loading() {
        let m = WindowModel::new();
        assert_eq!(m.screen(), &Screen::Loading);
        assert!(!m.can_start());
        assert_eq!(m.info(), None);
    }

    #[test]
    fn displays_are_numbered_left_to_right() {
        // thinkpad-dock: DP-7 at x 0, DP-9 at 1920, eDP-1 at 4480.
        let m = model("thinkpad-dock");
        let order: Vec<_> = m
            .displays()
            .iter()
            .map(|d| (d.number, d.connector.as_str()))
            .collect();
        assert_eq!(order, [(1, "DP-7"), (2, "DP-9"), (3, "eDP-1")]);
        assert_eq!(m.screen(), &Screen::Ready);
    }

    #[test]
    fn mixed_scale_uses_logical_size() {
        let m = model("headless-3mon-scaled");
        let d = &m.displays()[2];
        assert_eq!(d.connector, "Meta-2");
        // 1920x1080 at 1.25 in logical layout mode.
        assert_eq!((d.rect.w, d.rect.h), (1536, 864));
    }

    #[test]
    fn defaults_prefer_builtin_reference_and_neighbor_target() {
        let m = model("thinkpad-dock");
        assert_eq!(m.reference(), Some("eDP-1"));
        // DP-7 comes first but does not touch eDP-1; DP-9 is the neighbor.
        assert_eq!(m.target(), Some("DP-9"));
        assert!(m.can_start());
    }

    #[test]
    fn defaults_without_builtin_use_primary() {
        let m = model("headless-3mon-scaled");
        assert_eq!(m.reference(), Some("Meta-0"));
        assert_eq!(m.target(), Some("Meta-1"));
    }

    #[test]
    fn clicking_the_reference_swaps() {
        let mut m = model("headless-3mon-scaled");
        m.select_target("Meta-0");
        assert_eq!(m.target(), Some("Meta-0"));
        assert_eq!(m.reference(), Some("Meta-1"));
        m.select_target("Meta-2");
        assert_eq!(m.target(), Some("Meta-2"));
        assert_eq!(m.reference(), Some("Meta-1"));
        m.select_target("unknown");
        assert_eq!(m.target(), Some("Meta-2"));
    }

    #[test]
    fn same_display_disables_start_and_explains() {
        let mut m = model("headless-3mon-scaled");
        m.select_reference("Meta-1");
        assert!(!m.can_start());
        assert_eq!(m.start_pair(), None);
        assert!(m.info().unwrap().contains("two different displays"));
        m.select_reference("Meta-0");
        assert_eq!(m.start_pair(), Some(("Meta-1", "Meta-0")));
    }

    #[test]
    fn banner_names_the_side() {
        let mut m = model("headless-3mon-scaled");
        // Meta-1 is right of Meta-0.
        assert_eq!(m.side(), Some(Side::Right));
        assert_eq!(
            m.info().unwrap(),
            "MetaVendor (Meta-1) is right of MetaVendor (Meta-0). The box that you click sets its new side."
        );
        m.select_target("Meta-0");
        m.select_reference("Meta-1");
        assert_eq!(m.side(), Some(Side::Left));
        assert!(m.info().unwrap().contains("is left of"));
        assert!(m.info().unwrap().contains("sets its new side"));
    }

    #[test]
    fn banner_for_vertical_neighbors() {
        let mut state = fixture("headless-2mon");
        // Put Meta-1 below Meta-0.
        state.logical_monitors[1].x = 0;
        state.logical_monitors[1].y = 1440;
        let mut m = WindowModel::new();
        m.apply(Ok(&state));
        assert_eq!(m.side(), Some(Side::Below));
        assert!(m.info().unwrap().contains("is below"));
        assert!(m.info().unwrap().contains("sets its new side"));
    }

    #[test]
    fn banner_names_use_display_names_when_unique() {
        let mut m = model("thinkpad-dock");
        // DP-7 (Ancor) and eDP-1 are not neighbors: DP-9 is between them.
        m.select_target("DP-7");
        assert_eq!(m.side(), None);
        assert_eq!(
            m.info().unwrap(),
            "Ancor Communications Inc 23\" does not share an edge with Built-in display. The box that you click sets on which side it goes."
        );
        // Displays that do not touch can still be aligned.
        assert!(m.can_start());
    }

    #[test]
    fn selection_is_kept_by_connector_across_updates() {
        let mut m = model("headless-3mon-scaled");
        m.select_target("Meta-2");
        m.select_reference("Meta-1");
        // The same state again.
        m.apply(Ok(&fixture("headless-3mon-scaled")));
        assert_eq!(
            (m.target(), m.reference()),
            (Some("Meta-2"), Some("Meta-1"))
        );
    }

    #[test]
    fn removed_target_gets_a_new_default_and_reference_stays() {
        let mut m = model("headless-3mon-scaled");
        m.select_target("Meta-2");
        m.select_reference("Meta-1");
        // Unplug Meta-2.
        let mut state = fixture("headless-3mon-scaled");
        state.logical_monitors.pop();
        state.monitors.pop();
        m.apply(Ok(&state));
        assert_eq!(m.reference(), Some("Meta-1"));
        assert_eq!(m.target(), Some("Meta-0"));
        assert!(m.can_start());
    }

    #[test]
    fn removed_reference_gets_a_default_that_differs_from_the_target() {
        let mut m = model("headless-3mon-scaled");
        m.select_target("Meta-0");
        m.select_reference("Meta-2");
        let mut state = fixture("headless-3mon-scaled");
        state.logical_monitors.pop();
        state.monitors.pop();
        m.apply(Ok(&state));
        assert_eq!(m.target(), Some("Meta-0"));
        assert_eq!(m.reference(), Some("Meta-1"));
    }

    #[test]
    fn only_one_display_shows_the_single_display_screen() {
        let mut m = model("headless-3mon-scaled");
        let mut state = fixture("headless-2mon");
        state.logical_monitors.pop();
        state.monitors.pop();
        m.apply(Ok(&state));
        assert_eq!(m.screen(), &Screen::SingleDisplay);
        assert!(!m.can_start());
        assert_eq!(m.info(), None);
        // Plugging a display back in brings the window back, with a valid selection.
        m.apply(Ok(&fixture("headless-2mon")));
        assert_eq!(m.screen(), &Screen::Ready);
        assert!(m.can_start());
    }

    #[test]
    fn no_displays_is_the_single_display_screen() {
        let mut state = fixture("headless-2mon");
        state.logical_monitors.clear();
        let mut m = WindowModel::new();
        m.apply(Ok(&state));
        assert_eq!(m.screen(), &Screen::SingleDisplay);
    }

    #[test]
    fn locked_configuration_keeps_the_preview_but_disables_start() {
        let mut state = fixture("headless-3mon-scaled");
        state.apply_monitors_config_allowed = Some(false);
        let mut m = WindowModel::new();
        m.apply(Ok(&state));
        assert!(m.locked());
        assert_eq!(m.screen(), &Screen::Ready);
        assert!(!m.can_start());
        assert!(m.info().is_some());
        // Unknown property value is not locked.
        state.apply_monitors_config_allowed = None;
        m.apply(Ok(&state));
        assert!(!m.locked());
        assert!(m.can_start());
    }

    #[test]
    fn dbus_error_is_the_unavailable_screen() {
        let mut m = model("headless-3mon-scaled");
        m.apply(Err("no such service"));
        assert_eq!(
            m.screen(),
            &Screen::Unavailable("no such service".to_owned())
        );
        assert!(m.displays().is_empty());
        assert_eq!((m.target(), m.reference()), (None, None));
        assert!(!m.can_start());
        // It recovers when Mutter answers.
        m.apply(Ok(&fixture("headless-3mon-scaled")));
        assert_eq!(m.screen(), &Screen::Ready);
    }

    #[test]
    fn unusable_state_is_the_unavailable_screen() {
        let mut state = fixture("headless-2mon");
        for mode in &mut state.monitors[0].modes {
            mode.is_current = false;
        }
        let mut m = WindowModel::new();
        m.apply(Ok(&state));
        assert!(matches!(m.screen(), Screen::Unavailable(_)));
    }

    #[test]
    fn mirrored_group_is_one_display() {
        let mut state = fixture("headless-3mon-scaled");
        // Mirror Meta-1 into Meta-0.
        let spec = state.logical_monitors[1].monitors[0].clone();
        state.logical_monitors[0].monitors.push(spec);
        state.logical_monitors.remove(1);
        // Meta-2 must stay connected to the group: move it next to the mirrored display.
        state.logical_monitors[1].x = 2560;
        let mut m = WindowModel::new();
        m.apply(Ok(&state));
        assert_eq!(m.displays().len(), 2);
        let group = &m.displays()[0];
        assert_eq!(group.connectors, ["Meta-0", "Meta-1"]);
        assert_eq!(group.connector, "Meta-0");
        assert_eq!(group.name, "MetaVendor + MetaVendor");
        // A selection by the second connector finds the group.
        let mut m2 = m.clone();
        m2.select_reference("Meta-1");
        assert_eq!(m2.reference(), Some("Meta-0"));
        assert_eq!(m2.reference_index(), Some(0));
    }

    #[test]
    fn row_labels_have_number_and_name() {
        let m = model("thinkpad-dock");
        assert_eq!(m.row_label(2), "3 · Built-in display");
    }
}
