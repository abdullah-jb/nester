//! Domain model, settings system, feature flags, job logic, statistics.
//!
//! See `PLAN.md` §6 for the architecture this crate belongs to.

#![warn(missing_docs)]

pub mod comfort;
pub mod commands;
pub mod crash;
pub mod edit;
pub mod filler;
pub mod i18n;
pub mod job;
pub mod layers;
pub mod library;
pub mod library_ops;
pub mod model;
pub mod paste;
pub mod project;
pub mod recovery;
pub mod settings;
pub mod tasks;
pub mod units;

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
