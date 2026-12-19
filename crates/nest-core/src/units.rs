//! Display units and number formatting (PLAN G10, `general.units`, `general.decimals`).
//!
//! Internally everything is millimetres (geometry) or micrometres (engine). Units only change how a
//! value is shown and how typed input is read. Digits stay Western (0–9) and the decimal separator is
//! a point in both languages; typed input also accepts a comma.

use serde::{Deserialize, Serialize};

/// `general.units`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    /// Millimetres.
    #[default]
    Mm,
    /// Inches.
    Inch,
}

/// Millimetres per inch.
pub const MM_PER_INCH: f64 = 25.4;

impl Units {
    /// From the setting value (`mm` / `inch`); anything else is millimetres.
    pub fn from_key(s: &str) -> Units {
        if s == "inch" { Units::Inch } else { Units::Mm }
    }

    /// Setting value.
    pub fn key(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Inch => "inch",
        }
    }

    /// Unit symbol (the same in every language).
    pub fn symbol(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Inch => "in",
        }
    }

    /// mm → display value.
    pub fn from_mm(self, mm: f64) -> f64 {
        match self {
            Units::Mm => mm,
            Units::Inch => mm / MM_PER_INCH,
        }
    }

    /// Display value → mm.
    pub fn to_mm(self, v: f64) -> f64 {
        match self {
            Units::Mm => v,
            Units::Inch => v * MM_PER_INCH,
        }
    }

    /// Decimals used for lengths: the setting for mm, two more for inches (0.01 mm ≈ 0.0004 in).
    pub fn length_decimals(self, decimals: u8) -> usize {
        match self {
            Units::Mm => usize::from(decimals.min(6)),
            Units::Inch => usize::from(decimals.min(6)) + 2,
        }
    }
}

/// A number with a fixed count of decimals, trailing zeros removed, no `-0`.
pub fn fmt_number(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" { "0".into() } else { s }
}

/// Thousands separated with a thin space (12 500).
pub fn fmt_grouped(v: f64, decimals: usize) -> String {
    let s = fmt_number(v, decimals);
    let (sign, rest) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (int, frac) = rest
        .split_once('.')
        .map_or((rest, None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

/// A length in mm for display: `12.5 mm`, `0.4921 in`.
pub fn fmt_length(mm: f64, units: Units, decimals: u8) -> String {
    format!(
        "{} {}",
        fmt_grouped(units.from_mm(mm), units.length_decimals(decimals)),
        units.symbol()
    )
}

/// A sheet or part size: `3000 × 1500 mm`.
pub fn fmt_size(w_mm: f64, h_mm: f64, units: Units, decimals: u8) -> String {
    let d = units.length_decimals(decimals);
    format!(
        "{} × {} {}",
        fmt_grouped(units.from_mm(w_mm), d),
        fmt_grouped(units.from_mm(h_mm), d),
        units.symbol()
    )
}

/// An area in mm²: m² (mm) or ft² (inch) above one, else mm² / in².
pub fn fmt_area(mm2: f64, units: Units, decimals: u8) -> String {
    let d = usize::from(decimals.min(6));
    match units {
        Units::Mm if mm2.abs() >= 1e6 => format!("{} m²", fmt_grouped(mm2 / 1e6, d)),
        Units::Mm => format!("{} mm²", fmt_grouped(mm2, d)),
        Units::Inch => {
            let in2 = mm2 / (MM_PER_INCH * MM_PER_INCH);
            if in2.abs() >= 144.0 {
                format!("{} ft²", fmt_grouped(in2 / 144.0, d))
            } else {
                format!("{} in²", fmt_grouped(in2, d))
            }
        }
    }
}

/// A ratio 0–1 as a percentage: `81.4 %`.
pub fn fmt_percent(ratio: f64, decimals: u8) -> String {
    format!(
        "{} %",
        fmt_number(ratio * 100.0, usize::from(decimals.min(4)))
    )
}

/// An angle in millidegrees: `90°`, `12.5°`.
pub fn fmt_angle(millideg: i32) -> String {
    format!("{}°", fmt_number(f64::from(millideg) / 1000.0, 3))
}

/// A weight in kg: `12.3 kg`, `1.25 t` from 1000 kg.
pub fn fmt_weight(kg: f64, decimals: u8) -> String {
    let d = usize::from(decimals.min(4));
    if kg.abs() >= 1000.0 {
        format!("{} t", fmt_grouped(kg / 1000.0, d))
    } else {
        format!("{} kg", fmt_grouped(kg, d))
    }
}

/// A duration: `0:42`, `12:05`, `1:02:03`.
pub fn fmt_duration(secs: f64) -> String {
    let s = if secs.is_finite() {
        secs.max(0.0) as u64
    } else {
        0
    };
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Typed input could not be read as a length.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a length: {0}")]
pub struct ParseLengthError(pub String);

/// Reads a typed length and returns mm. Accepts `12.5`, `12,5`, `12.5 mm`, `1.2cm`, `0.5 in`, `0.5"`,
/// `1/2 in`, `1 1/2"`. A bare number is in `units`. Arabic-Indic digits are accepted too.
pub fn parse_length(input: &str, units: Units) -> Result<f64, ParseLengthError> {
    let err = || ParseLengthError(input.to_string());
    let mut s: String = input
        .trim()
        .chars()
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٫' | ',' => '.',
            _ => c,
        })
        .collect();
    s = s.to_lowercase();
    let (num, factor) = if let Some(r) = s.strip_suffix("mm") {
        (r, 1.0)
    } else if let Some(r) = s.strip_suffix("cm") {
        (r, 10.0)
    } else if let Some(r) = s.strip_suffix("in").or_else(|| s.strip_suffix('"')) {
        (r, MM_PER_INCH)
    } else if let Some(r) = s.strip_suffix('m') {
        (r, 1000.0)
    } else {
        (s.as_str(), units.to_mm(1.0))
    };
    let num = num.trim();
    if num.is_empty() {
        return Err(err());
    }
    let value = parse_mixed(num).ok_or_else(err)?;
    let mm = value * factor;
    if mm.is_finite() { Ok(mm) } else { Err(err()) }
}

/// `1.5`, `3/4`, `1 3/4`, `-2`.
fn parse_mixed(s: &str) -> Option<f64> {
    let frac = |t: &str| -> Option<f64> {
        let (a, b) = t.split_once('/')?;
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        (b != 0.0).then_some(a / b)
    };
    let parts: Vec<&str> = s.split_whitespace().collect();
    match parts.as_slice() {
        [one] if one.contains('/') => frac(one),
        [one] => one.parse().ok(),
        [whole, f] if f.contains('/') => {
            let w: f64 = whole.parse().ok()?;
            let f = frac(f)?;
            Some(if w < 0.0 { w - f } else { w + f })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(fmt_number(2.0, 2), "2");
        assert_eq!(fmt_number(2.50, 2), "2.5");
        assert_eq!(fmt_number(-0.001, 2), "0");
        assert_eq!(fmt_number(f64::NAN, 2), "–");
        assert_eq!(fmt_grouped(1_234_567.891, 2), "1\u{2009}234\u{2009}567.89");
        assert_eq!(fmt_grouped(-12_500.0, 0), "-12\u{2009}500");
        assert_eq!(fmt_grouped(999.0, 0), "999");
    }

    #[test]
    fn lengths_and_sizes() {
        assert_eq!(fmt_length(12.5, Units::Mm, 2), "12.5 mm");
        assert_eq!(fmt_length(25.4, Units::Inch, 2), "1 in");
        assert_eq!(fmt_length(12.7, Units::Inch, 2), "0.5 in");
        assert_eq!(fmt_length(0.01, Units::Inch, 2), "0.0004 in");
        assert_eq!(
            fmt_size(3000.0, 1500.0, Units::Mm, 2),
            "3\u{2009}000 × 1\u{2009}500 mm"
        );
        assert_eq!(Units::from_key("inch"), Units::Inch);
        assert_eq!(Units::from_key("??"), Units::Mm);
        assert_eq!(Units::Inch.key(), "inch");
    }

    #[test]
    fn areas_weights_angles_times() {
        assert_eq!(fmt_area(4.5e6, Units::Mm, 2), "4.5 m²");
        assert_eq!(fmt_area(500.0, Units::Mm, 0), "500 mm²");
        assert_eq!(fmt_area(645.16, Units::Inch, 2), "1 in²");
        assert_eq!(fmt_area(645.16 * 288.0, Units::Inch, 2), "2 ft²");
        assert_eq!(fmt_percent(0.8137, 1), "81.4 %");
        assert_eq!(fmt_angle(90_000), "90°");
        assert_eq!(fmt_angle(12_500), "12.5°");
        assert_eq!(fmt_weight(12.345, 1), "12.3 kg");
        assert_eq!(fmt_weight(1250.0, 2), "1.25 t");
        assert_eq!(fmt_duration(42.9), "0:42");
        assert_eq!(fmt_duration(725.0), "12:05");
        assert_eq!(fmt_duration(3723.0), "1:02:03");
    }

    #[test]
    fn parsing_typed_lengths() {
        let mm = |s: &str| parse_length(s, Units::Mm).unwrap();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(mm("12.5"), 12.5));
        assert!(close(mm("12,5"), 12.5));
        assert!(close(mm(" 12.5 mm "), 12.5));
        assert!(close(mm("1.2cm"), 12.0));
        assert!(close(mm("1.5m"), 1500.0));
        assert!(close(mm("0.5 in"), 12.7));
        assert!(close(mm("1/2\""), 12.7));
        assert!(close(mm("1 1/2 in"), 38.1));
        assert!(close(mm("١٢٫٥"), 12.5), "Arabic-Indic digits");
        assert!(close(parse_length("2", Units::Inch).unwrap(), 50.8));
        assert!(close(parse_length("-1 1/2", Units::Inch).unwrap(), -38.1));
        for bad in ["", "mm", "abc", "1/0", "1 2 3", "nan", "inf"] {
            assert!(parse_length(bad, Units::Mm).is_err(), "{bad:?}");
        }
        // round trip within display precision
        for v in [0.1, 2.0, 12.345, 3000.0] {
            for u in [Units::Mm, Units::Inch] {
                let shown = fmt_number(u.from_mm(v), 6);
                let back = parse_length(&shown, u).unwrap();
                assert!((back - v).abs() < 1e-4, "{v} {u:?}");
            }
        }
    }
}
