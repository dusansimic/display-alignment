// SPDX-License-Identifier: BSD-2-Clause
//! Alignment session: opens the two overlays, collects the guide line and hands it, with the
//! state that it started from, to the caller. It never changes the layout: the apply flow is in
//! `display_alignment::apply`.
//!
//! States: overlays shown, then `Captured` (click or Enter), or `Cancelled` (Esc, displays
//! changed, an overlay that is not on its display, an overlay closed by the compositor).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use futures_util::StreamExt;
use gettextrs::gettext;
use gtk::{gdk, glib, prelude::*};

use display_alignment::{
    apply::displays_changed_text,
    dbus::{State, read_state},
    guides::{self, Edge, ReferenceGuide, TargetGuide},
    layout::{Axis, Capture, closest_side},
    viewmodel::{DisplayEntry, displays_of, fill},
};

use crate::ui::{DaOverlayWindow, DaWindow, OverlayEvent, View, find_monitor, line_to_layout};

/// A window must be on its display this long after it was opened, or the session is cancelled.
const MAP_DEADLINE: Duration = Duration::from_secs(2);

/// Why a session ended without a capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelReason {
    /// Esc. Nothing to tell the user.
    User,
    /// `MonitorsChanged` while the overlays were open (Mockup E).
    DisplaysChanged,
    /// A window is not on its display, has no `GdkMonitor`, or was closed by the compositor.
    Overlay { display: String },
    /// The state could not be read or is not usable.
    Failed(String),
}

impl CancelReason {
    /// Text for the user. `None` when the user cancelled on purpose.
    pub fn message(&self) -> Option<String> {
        match self {
            Self::User => None,
            Self::DisplaysChanged => Some(displays_changed_text()),
            Self::Overlay { display } => Some(fill(
                gettext("Could not show the overlay on {display}. The alignment was cancelled."),
                &[("display", display)],
            )),
            Self::Failed(error) => Some(fill(
                gettext("Cannot start the alignment: {error}"),
                &[("error", error)],
            )),
        }
    }
}

/// The result of a session.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// The user clicked or pressed Enter.
    Captured(Captured),
    Cancelled(CancelReason),
}

/// A guide line, with what is needed to apply it.
#[derive(Debug, Clone)]
pub struct Captured {
    /// Both positions are in layout coordinates, ready for `layout::align()`.
    pub capture: Capture,
    /// The state that the session started from. The apply flow checks that it is still true.
    pub state: State,
    /// Connector of the display to move.
    pub target: String,
    /// Connector of the reference display.
    pub reference: String,
}

type Done = Rc<RefCell<Option<Box<dyn FnOnce(Outcome)>>>>;

thread_local! {
    /// One session at a time.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// The running session. The overlay callbacks only hold weak references.
    static CURRENT: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
}

/// One display of the session.
struct Target {
    entry: DisplayEntry,
    scale: f64,
}

struct Session {
    window: DaWindow,
    overlays: RefCell<Vec<DaOverlayWindow>>,
    watcher: RefCell<Option<glib::JoinHandle<()>>>,
    reference_overlay: DaOverlayWindow,
    target_overlay: DaOverlayWindow,
    /// True when the arrow keys move the target line, false for the reference line.
    keys_to_target: Cell<bool>,
    target_layout: (i32, i32),
    reference_layout: (i32, i32),
    reference_name: String,
    target_name: String,
    state: State,
    target: String,
    reference: String,
    done: Done,
}

/// Start an alignment of `target` against `reference` (connector names of the displays).
///
/// `on_done` is called once, on the main thread. The main window is locked while the overlays
/// are open and shown again before `on_done` runs.
pub fn start_alignment<F>(window: &DaWindow, target: &str, reference: &str, on_done: F)
where
    F: FnOnce(Outcome) + 'static,
{
    if ACTIVE.get() {
        return;
    }
    ACTIVE.set(true);
    window.set_sensitive(false);
    let (window, target, reference) = (window.clone(), target.to_owned(), reference.to_owned());
    let done: Done = Rc::new(RefCell::new(Some(Box::new(on_done))));
    glib::spawn_future_local(async move {
        if let Err(reason) = open(&window, &target, &reference, &done).await {
            ACTIVE.set(false);
            window.set_sensitive(true);
            if let Some(on_done) = done.borrow_mut().take() {
                on_done(Outcome::Cancelled(reason));
            }
        }
    });
}

/// Read the state, create and show the overlays.
async fn open(
    window: &DaWindow,
    target: &str,
    reference: &str,
    done: &Done,
) -> Result<(), CancelReason> {
    let failed = |e: String| CancelReason::Failed(e);
    let state = window.fetch_state().await.map_err(failed)?;
    let proxy = window
        .proxy()
        .ok_or_else(|| failed("no connection to the display service".to_owned()))?;
    // Subscribe first, then read the state again: a change in between is seen by the serial.
    let mut changes = proxy
        .receive_monitors_changed()
        .await
        .map_err(|e| failed(e.to_string()))?;
    let state = {
        let fresh = read_state(&proxy)
            .await
            .map_err(|e| failed(e.to_string()))?;
        if fresh.serial != state.serial {
            return Err(CancelReason::DisplaysChanged);
        }
        fresh
    };

    let (t, r) = (find(&state, target)?, find(&state, reference)?);
    let side = closest_side(&t.entry.rect, &r.entry.rect);

    let app = window
        .application()
        .ok_or_else(|| failed("no application".to_owned()))?;
    let display = gdk::Display::default().ok_or_else(|| failed("no display".to_owned()))?;
    let monitor_of = |s: &Target| {
        find_monitor(&display, &s.entry.connectors, &s.entry.rect).ok_or_else(|| {
            glib::g_warning!(
                "display-alignment",
                "no GdkMonitor for {}",
                s.entry.connectors.join("+")
            );
            CancelReason::Overlay {
                display: s.entry.name.clone(),
            }
        })
    };
    let (t_monitor, r_monitor) = (monitor_of(&t)?, monitor_of(&r)?);

    let reference_overlay = DaOverlayWindow::new(
        &app,
        &r_monitor,
        &guides::reference_title(&r.entry.name),
        &guides::reference_hint(),
        &guides::reference_description(&r.entry.name),
        View::Reference(ReferenceGuide::new((r.entry.rect.w, r.entry.rect.h))),
        r.scale,
    );
    let target_overlay = DaOverlayWindow::new(
        &app,
        &t_monitor,
        &guides::target_title(&t.entry.name),
        &guides::target_hint(),
        &guides::target_description(&t.entry.name),
        View::Target(TargetGuide::new(Edge::for_placement(side))),
        t.scale,
    );

    let session = Rc::new(Session {
        window: window.clone(),
        overlays: RefCell::new(vec![reference_overlay.clone(), target_overlay.clone()]),
        watcher: RefCell::new(None),
        reference_overlay: reference_overlay.clone(),
        target_overlay: target_overlay.clone(),
        keys_to_target: Cell::new(true),
        target_layout: (t.entry.rect.w, t.entry.rect.h),
        reference_layout: (r.entry.rect.w, r.entry.rect.h),
        reference_name: r.entry.name.clone(),
        target_name: t.entry.name.clone(),
        state: state.clone(),
        target: target.to_owned(),
        reference: reference.to_owned(),
        done: done.clone(),
    });

    for overlay in [&reference_overlay, &target_overlay] {
        let weak: Weak<Session> = Rc::downgrade(&session);
        let is_target = overlay == &target_overlay;
        let name = if is_target {
            t.entry.name.clone()
        } else {
            r.entry.name.clone()
        };
        overlay.connect_event(move |event| {
            let Some(session) = weak.upgrade() else {
                return;
            };
            match event {
                OverlayEvent::Cancel => session.finish_cancelled(CancelReason::User),
                OverlayEvent::Closed => {
                    session.finish_cancelled(CancelReason::Overlay {
                        display: name.clone(),
                    });
                }
                OverlayEvent::Apply(line) if is_target => session.finish_captured(line),
                OverlayEvent::Apply(_) => {}
                // The compositor decides which window has the keyboard focus, so the keys do not
                // depend on it: the arrow keys move the line of the active overlay (the target
                // at first; Tab or the pointer change it), Enter applies the target line and
                // Home resets the reference line, from either window.
                OverlayEvent::Step { dx, dy, shift } => {
                    session.active_overlay().step(dx, dy, shift)
                }
                OverlayEvent::Confirm => session.target_overlay.confirm(),
                OverlayEvent::ResetReference => session.reference_overlay.reset_reference(),
                OverlayEvent::SwitchDisplay => session.set_active(!session.keys_to_target.get()),
                OverlayEvent::NextEdge => {
                    session.set_active(true);
                    session.target_overlay.next_edge();
                }
                OverlayEvent::Interact => session.set_active(is_target),
            }
        });
    }

    // MonitorsChanged cancels the session (Mockup E).
    let weak = Rc::downgrade(&session);
    let watcher = glib::spawn_future_local(async move {
        while changes.next().await.is_some() {
            let Some(session) = weak.upgrade() else {
                return;
            };
            session.finish_cancelled(CancelReason::DisplaysChanged);
        }
    });
    session.watcher.replace(Some(watcher));

    // The reference opens first; the target opens last, so it has the keyboard focus.
    reference_overlay.show_on_monitor();
    target_overlay.show_on_monitor();
    session.mark_active();

    // Safety: both windows must be on their display after the deadline.
    let weak = Rc::downgrade(&session);
    glib::timeout_add_local_once(MAP_DEADLINE, move || {
        let Some(session) = weak.upgrade() else {
            return;
        };
        session.check_monitors();
    });
    glib::g_message!(
        "display-alignment",
        "alignment started: target {} ({}), reference {} ({}), closest side {:?}",
        t.entry.connector,
        t.entry.name,
        r.entry.connector,
        r.entry.name,
        side
    );
    CURRENT.replace(Some(session));
    Ok(())
}

fn find(state: &State, connector: &str) -> Result<Target, CancelReason> {
    let entries = displays_of(state).map_err(CancelReason::Failed)?;
    let entry = entries
        .into_iter()
        .find(|d| d.connectors.iter().any(|c| c == connector))
        .ok_or_else(|| CancelReason::Failed(format!("unknown display {connector}")))?;
    let scale = state
        .logical_index_of(connector)
        .map_or(1.0, |i| state.logical_monitors[i].scale);
    Ok(Target { entry, scale })
}

impl Session {
    fn active_overlay(&self) -> &DaOverlayWindow {
        if self.keys_to_target.get() {
            &self.target_overlay
        } else {
            &self.reference_overlay
        }
    }

    /// The arrow keys go to the target overlay (`true`) or to the reference overlay.
    fn set_active(&self, target: bool) {
        if self.keys_to_target.replace(target) == target {
            return;
        }
        self.mark_active();
        // Also ask for the keyboard focus, so a screen reader follows. The compositor may
        // refuse; the keys work either way.
        self.active_overlay().take_focus();
    }

    /// Show which overlay gets the arrow keys.
    fn mark_active(&self) {
        let target = self.keys_to_target.get();
        self.target_overlay.set_active(target);
        self.reference_overlay.set_active(!target);
    }

    fn check_monitors(self: &Rc<Self>) {
        let overlays = self.overlays.borrow().clone();
        for overlay in overlays {
            if let Err(reason) = overlay.check_monitor() {
                let target = self.target_overlay == overlay;
                let display = if target {
                    self.target_name.clone()
                } else {
                    self.reference_name.clone()
                };
                glib::g_warning!(
                    "display-alignment",
                    "overlay for {display} is not on its display: {reason}"
                );
                self.finish_cancelled(CancelReason::Overlay { display });
                return;
            }
        }
    }

    fn finish_captured(self: &Rc<Self>, line: guides::Line) {
        let overlay = &self.target_overlay;
        let axis = line.axis();
        let target_pos = line_to_layout(line, overlay.local_size(), self.target_layout);
        // The reference line is at the center unless the user moved it.
        let reference_pos = self
            .reference_overlay
            .reference_pos(axis)
            .unwrap_or_else(|| {
                let size = match axis {
                    Axis::X => self.reference_layout.0,
                    Axis::Y => self.reference_layout.1,
                };
                guides::reference_center(size)
            });
        let capture = Capture {
            side: line.edge.placement(),
            reference_pos,
            target_pos,
        };
        self.finish(Outcome::Captured(Captured {
            capture,
            state: self.state.clone(),
            target: self.target.clone(),
            reference: self.reference.clone(),
        }));
    }

    fn finish_cancelled(self: &Rc<Self>, reason: CancelReason) {
        self.finish(Outcome::Cancelled(reason));
    }

    /// End the session once: close the overlays, unlock the main window, report.
    fn finish(self: &Rc<Self>, outcome: Outcome) {
        let Some(on_done) = self.done.borrow_mut().take() else {
            return;
        };
        if let Some(watcher) = self.watcher.take() {
            watcher.abort();
        }
        for overlay in self.overlays.take() {
            overlay.close_quietly();
        }
        ACTIVE.set(false);
        CURRENT.take();
        self.window.set_sensitive(true);
        self.window.present();
        self.window.restore_focus();
        on_done(outcome);
    }
}
