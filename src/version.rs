// SPDX-License-Identifier: BSD-2-Clause

//! Version handling. The version comes only from the git tag (via Meson `vcs_tag()`).

use crate::config;

/// Turn raw `git describe` output into a user-facing version.
///
/// `v0.1.0` -> `0.1.0`, `v0.1.0-5-gabc1234` -> `0.1.0-5-gabc1234`, `0.0.0-dev` unchanged.
pub fn clean(raw: &str) -> &str {
    raw.strip_prefix('v').unwrap_or(raw)
}

/// The version of this build.
pub fn display_version() -> &'static str {
    clean(config::RAW_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tag_prefix() {
        assert_eq!(clean("v0.1.0"), "0.1.0");
        assert_eq!(clean("v0.1.0-5-gabc1234"), "0.1.0-5-gabc1234");
        assert_eq!(clean("v1.2.3-rc.1"), "1.2.3-rc.1");
    }

    #[test]
    fn keeps_fallback() {
        assert_eq!(clean("0.0.0-dev"), "0.0.0-dev");
    }

    #[test]
    fn build_version_is_not_empty() {
        assert!(!display_version().is_empty());
    }
}
