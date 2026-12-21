//! Helpers shared by the engine integration tests.
#![allow(dead_code)]

use nest_engine::angles::{Alignment, AngleRequest, AngleSet, RotationMode};
use nest_engine::model::ItemSpec;
use nest_engine::shapes::PartShapes;
use nest_geom::{Contour, Island, P2, PartGeometry};
use std::sync::Arc;

/// A `w × h` rectangle centred on the origin, with an optional central hole of radius `hole`.
pub fn rect_geom(w: f64, h: f64, hole: Option<f64>) -> PartGeometry {
    let outer = Contour::polygon(&[
        P2::new(-w / 2.0, -h / 2.0),
        P2::new(w / 2.0, -h / 2.0),
        P2::new(w / 2.0, h / 2.0),
        P2::new(-w / 2.0, h / 2.0),
    ]);
    let mut isl = Island {
        outer,
        holes: hole
            .map(|r| vec![Contour::circle(P2::new(0.0, 0.0), r)])
            .unwrap_or_default(),
    };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..PartGeometry::default()
    }
}

/// An item without smart angles.
pub fn item(id: u64, g: PartGeometry, qty: u32, mode: RotationMode) -> ItemSpec {
    let shapes = Arc::new(PartShapes::new(id, g));
    let req = AngleRequest {
        mode,
        smart: false,
        ..AngleRequest::default()
    };
    ItemSpec {
        id,
        angles: AngleSet::resolve(&req, Alignment::of(&shapes)),
        shapes,
        qty_min: qty,
        qty_max: qty,
        priority: 0,
    }
}
