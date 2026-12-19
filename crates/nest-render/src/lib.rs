//! CPU rendering of sheets and parts (PNG export, thumbnails), shared by CLI and app.
//!
//! See `PLAN.md` §6 for the architecture this crate belongs to.

#![warn(missing_docs)]

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
