//! Default data (PLAN T3.2): materials with spacing per thickness (Q9), standard sheet sizes (Q5) and the
//! quality presets (PLAN §4.6 `nest.quality`).

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A material: name, thickness and its `spacing.*` values (the Material layer of PLAN §4.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    /// Name, e.g. "Steel".
    pub name: String,
    /// Thickness, mm.
    pub thickness_mm: f64,
    /// Density, kg/m³ (for weights).
    pub density_kg_m3: f64,
    /// `spacing.part_mm`; `None` = max(2, thickness) (Q9).
    pub spacing_mm: Option<f64>,
    /// `spacing.edge_mm`.
    pub edge_mm: f64,
}

impl Default for Material {
    fn default() -> Self {
        Material {
            name: "Steel".into(),
            thickness_mm: 2.0,
            density_kg_m3: 7850.0,
            spacing_mm: None,
            edge_mm: 5.0,
        }
    }
}

impl Material {
    /// Distance between parts, mm.
    pub fn spacing(&self) -> f64 {
        self.spacing_mm
            .unwrap_or_else(|| self.thickness_mm.max(2.0))
    }

    /// Unique label, e.g. "Steel 2 mm" (also the key that job items refer to).
    pub fn label(&self) -> String {
        format!("{} {} mm", self.name, fmt_num(self.thickness_mm))
    }

    /// Weight of `area_mm2` of this material, kg.
    pub fn weight_kg(&self, area_mm2: f64) -> f64 {
        area_mm2 * 1e-6 * self.thickness_mm * 1e-3 * self.density_kg_m3
    }
}

/// Formats a number without trailing zeros (2, 1.5, 0.75).
pub fn fmt_num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Built-in materials: steel, stainless steel and aluminium in common thicknesses.
pub fn default_materials() -> Vec<Material> {
    let mut out = Vec::new();
    let mut add = |name: &str, density: f64, thk: &[f64]| {
        for &t in thk {
            out.push(Material {
                name: name.into(),
                thickness_mm: t,
                density_kg_m3: density,
                spacing_mm: None,
                edge_mm: 5.0,
            });
        }
    };
    add(
        "Steel",
        7850.0,
        &[
            0.8, 1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0,
        ],
    );
    add("Stainless", 7930.0, &[0.8, 1.0, 1.2, 1.5, 2.0, 3.0, 4.0]);
    add("Aluminium", 2700.0, &[1.0, 1.5, 2.0, 3.0, 4.0, 5.0]);
    out
}

/// A sheet size. `length` runs along X (the fill direction), `width` along Y.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetSize {
    /// Along X, mm.
    pub length_mm: f64,
    /// Along Y, mm.
    pub width_mm: f64,
}

impl SheetSize {
    /// Label "3000 × 1500".
    pub fn label(&self) -> String {
        format!("{} × {}", fmt_num(self.length_mm), fmt_num(self.width_mm))
    }

    /// Size as (x, y).
    pub fn xy(&self) -> (f64, f64) {
        (self.length_mm, self.width_mm)
    }
}

/// Standard sheet sizes (Q5).
pub fn default_sheet_sizes() -> Vec<SheetSize> {
    [
        (2000.0, 1000.0),
        (2500.0, 1250.0),
        (3000.0, 1500.0),
        (6000.0, 1500.0),
        (4000.0, 2000.0),
    ]
    .into_iter()
    .map(|(l, w)| SheetSize {
        length_mm: l,
        width_mm: w,
    })
    .collect()
}

/// `nest.quality`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// 5 s.
    Fast,
    /// 30 s.
    #[default]
    Normal,
    /// 180 s.
    Deep,
    /// Until the user stops.
    UntilStop,
}

impl Quality {
    /// All values, in menu order.
    pub const ALL: [Quality; 4] = [
        Quality::Fast,
        Quality::Normal,
        Quality::Deep,
        Quality::UntilStop,
    ];

    /// Time limit (`None` = until stopped).
    pub fn time(self) -> Option<Duration> {
        match self {
            Quality::Fast => Some(Duration::from_secs(5)),
            Quality::Normal => Some(Duration::from_secs(30)),
            Quality::Deep => Some(Duration::from_secs(180)),
            Quality::UntilStop => None,
        }
    }

    /// Stable key (settings and i18n).
    pub fn key(self) -> &'static str {
        match self {
            Quality::Fast => "fast",
            Quality::Normal => "normal",
            Quality::Deep => "deep",
            Quality::UntilStop => "until_stop",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_follows_thickness() {
        let m = Material {
            thickness_mm: 1.0,
            ..Material::default()
        };
        assert_eq!(m.spacing(), 2.0);
        let m = Material {
            thickness_mm: 6.0,
            ..Material::default()
        };
        assert_eq!(m.spacing(), 6.0);
        let m = Material {
            spacing_mm: Some(1.5),
            ..m
        };
        assert_eq!(m.spacing(), 1.5);
        assert_eq!(m.label(), "Steel 6 mm");
    }

    #[test]
    fn defaults_are_complete() {
        let mats = default_materials();
        assert!(mats.len() > 20);
        let mut labels: Vec<_> = mats.iter().map(Material::label).collect();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), mats.len(), "labels are unique");
        assert_eq!(default_sheet_sizes()[2].label(), "3000 × 1500");
        assert_eq!(fmt_num(1.5), "1.5");
        assert_eq!(fmt_num(0.0), "0");
        // 1 m² of 1 mm steel weighs 7.85 kg
        let st = Material {
            thickness_mm: 1.0,
            ..Material::default()
        };
        assert!((st.weight_kg(1e6) - 7.85).abs() < 1e-9);
    }
}
