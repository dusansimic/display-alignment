// SPDX-License-Identifier: BSD-2-Clause
//! Core logic of Display Alignment: the Mutter D-Bus layer and the pure layout model.
//!
//! The GTK UI lives in the binary crate (`main.rs`). Everything here has no GTK dependency, so
//! it can be tested on its own, against a mock D-Bus server or against headless Mutter.

pub mod apply;
pub mod cli;
pub mod dbus;
pub mod guides;
pub mod layout;
pub mod preview;
pub mod viewmodel;
