//! Nesting engine: shape cache, collision engine, placer, optimizer, clustering, validator.
//!
//! See `PLAN.md` §6 for the architecture this crate belongs to.

#![warn(missing_docs)]

pub mod angles;
pub mod collide;
pub mod edges;
pub mod engine;
pub mod filler;
pub mod finish;
pub mod model;
pub mod optimize;
pub mod pairs;
pub mod place;
pub mod problem;
pub mod shapes;
pub mod solution;
pub mod validate;

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
