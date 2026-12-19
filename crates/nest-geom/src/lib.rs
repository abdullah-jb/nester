//! Geometry for Nest (PLAN §6.3, §6.4).
//!
//! Two geometries exist side by side (G1):
//! - **original geometry** ([`orig`]): `f64` millimetres, lines and arcs exactly as imported; used for export,
//!   validation and display;
//! - **engine geometry** ([`int`]): `i64` micrometres, polygons only; used by the nesting engine.
//!
//! [`pose`] holds the single pose type and the single transform used for both (G5).

#![warn(missing_docs)]

pub mod int;
pub mod orig;
pub mod polygonize;
pub mod pose;

pub use int::{IP, IPoly, IPolyHoles, IRect, MilliDeg, Um};
pub use orig::{Contour, Edge, Island, MarkPath, P2, PartGeometry, TextMark};
pub use pose::{Affine2, Pose};

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Micrometres per millimetre.
pub const UM_PER_MM: f64 = 1000.0;
