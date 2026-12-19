//! Stage 1a: bytes → typed group tags (ASCII and binary DXF).
//!
//! Numeric values are parsed eagerly by group-code type, so later stages never see malformed numbers;
//! a malformed value is a parse error with its line number (ASCII) or byte offset (binary).

/// Tag value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val<'a> {
    /// String (raw bytes; decoded later with the file's code page).
    Str(&'a [u8]),
    /// Floating-point value.
    F(f64),
    /// Integer value.
    I(i64),
}

/// One group tag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tag<'a> {
    /// Group code.
    pub code: i32,
    /// Value.
    pub val: Val<'a>,
    /// Line of the group code (ASCII, 1-based) or byte offset (binary).
    pub pos: u64,
}

impl<'a> Tag<'a> {
    /// Value as f64 (integers are converted; strings give 0).
    pub fn f(&self) -> f64 {
        match self.val {
            Val::F(x) => x,
            Val::I(i) => i as f64,
            Val::Str(_) => 0.0,
        }
    }
    /// Value as i64 (floats are truncated; strings give 0).
    pub fn i(&self) -> i64 {
        match self.val {
            Val::I(i) => i,
            Val::F(x) if x.is_finite() => x as i64,
            _ => 0,
        }
    }
    /// Raw string bytes (empty for numbers).
    pub fn bytes(&self) -> &'a [u8] {
        match self.val {
            Val::Str(s) => s,
            _ => &[],
        }
    }
    /// String value when it is plain ASCII/UTF-8 (names, keywords); lossy otherwise.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(self.bytes()).trim().to_string()
    }
    /// True when this is `(code, keyword)` (case-sensitive, trimmed).
    pub fn is(&self, code: i32, kw: &str) -> bool {
        self.code == code && trim(self.bytes()) == kw.as_bytes()
    }
}

/// A tokenizer error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagError {
    /// Line number (ASCII) or byte offset (binary).
    pub pos: u64,
    /// True for binary files (pos is a byte offset).
    pub binary: bool,
    /// What went wrong (English, technical).
    pub reason: String,
}

/// Value type of a group code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Str,
    F64,
    I16,
    I32,
    I64,
    Bool,
    Bin,
}

fn kind(code: i32) -> Kind {
    match code {
        310..=319 | 1004 => Kind::Bin,
        10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => Kind::F64,
        60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => Kind::I16,
        90..=99 | 420..=429 | 440..=459 | 1071 => Kind::I32,
        160..=169 => Kind::I64,
        290..=299 => Kind::Bool,
        _ => Kind::Str,
    }
}

/// Binary DXF sentinel.
pub const BINARY_SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

fn trim(b: &[u8]) -> &[u8] {
    let s = b
        .iter()
        .position(|c| !c.is_ascii_whitespace())
        .unwrap_or(b.len());
    let e = b
        .iter()
        .rposition(|c| !c.is_ascii_whitespace())
        .map_or(s, |e| e + 1);
    &b[s..e.max(s)]
}

fn parse_f(b: &[u8]) -> Option<f64> {
    let s = std::str::from_utf8(trim(b)).ok()?;
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(v)
}

fn parse_i(b: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(trim(b)).ok()?;
    if s.is_empty() {
        return Some(0);
    }
    s.parse::<i64>().ok().or_else(|| {
        // Some writers emit integers as floats ("1.0").
        let f: f64 = s.parse().ok()?;
        (f.is_finite() && f.abs() < 9.0e18).then_some(f as i64)
    })
}

/// Splits an ASCII DXF into tags.
pub fn ascii(data: &[u8]) -> Result<Vec<Tag<'_>>, TagError> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    // A final line terminator does not start another line.
    let data = data.strip_suffix(b"\n").unwrap_or(data);
    let mut tags = Vec::with_capacity(data.len() / 12);
    let mut lines = data
        .split(|&c| c == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    let mut line_no: u64 = 0;
    while let Some(code_line) = lines.next() {
        line_no += 1;
        let code_line_no = line_no;
        let t = trim(code_line);
        if t.is_empty() {
            // Trailing empty lines at the end of the file are tolerated.
            if lines.clone().all(|l| trim(l).is_empty()) {
                break;
            }
            return Err(TagError {
                pos: code_line_no,
                binary: false,
                reason: "empty group code".into(),
            });
        }
        let code = std::str::from_utf8(t)
            .ok()
            .and_then(|s| s.parse::<i32>().ok())
            .ok_or_else(|| TagError {
                pos: code_line_no,
                binary: false,
                reason: format!("invalid group code {:?}", String::from_utf8_lossy(t)),
            })?;
        let Some(v) = lines.next() else {
            return Err(TagError {
                pos: code_line_no,
                binary: false,
                reason: "group code without a value at end of file".into(),
            });
        };
        line_no += 1;
        let bad = |what: &str| TagError {
            pos: line_no,
            binary: false,
            reason: format!(
                "{what} expected for group code {code}, found {:?}",
                String::from_utf8_lossy(trim(v))
            ),
        };
        let val = match kind(code) {
            Kind::F64 => Val::F(parse_f(v).ok_or_else(|| bad("number"))?),
            Kind::I16 | Kind::I32 | Kind::I64 | Kind::Bool => {
                Val::I(parse_i(v).ok_or_else(|| bad("integer"))?)
            }
            Kind::Str | Kind::Bin => Val::Str(v),
        };
        tags.push(Tag {
            code,
            val,
            pos: code_line_no,
        });
    }
    Ok(tags)
}

/// Reads the ACADVER value from the start of a binary file (to choose 1- or 2-byte group codes).
fn binary_is_r12(data: &[u8]) -> bool {
    let window = &data[..data.len().min(1024)];
    let key = b"$ACADVER";
    let Some(i) = window.windows(key.len()).position(|w| w == key) else {
        return true;
    };
    // After "$ACADVER\0" comes the group code (1 or 2 bytes) then "AC10xx".
    let rest = &data[(i + key.len() + 1).min(data.len())..];
    let ver_at = if rest.get(1) == Some(&b'A') { 1 } else { 2 };
    let ver = rest.get(ver_at..ver_at + 6).unwrap_or(b"AC1009");
    ver <= b"AC1009".as_slice()
}

/// Splits a binary DXF into tags.
pub fn binary(data: &[u8]) -> Result<Vec<Tag<'_>>, TagError> {
    let r12 = binary_is_r12(data);
    let mut tags = Vec::with_capacity(data.len() / 10);
    let mut i = BINARY_SENTINEL.len();
    let err = |pos: usize, reason: &str| TagError {
        pos: pos as u64,
        binary: true,
        reason: reason.into(),
    };
    let take = |i: usize, n: usize| -> Result<&[u8], TagError> {
        data.get(i..i + n)
            .ok_or_else(|| err(i, "unexpected end of file"))
    };
    while i < data.len() {
        let start = i;
        let code = if r12 {
            let c = take(i, 1)?[0];
            i += 1;
            if c == 255 {
                let b = take(i, 2)?;
                i += 2;
                i32::from(i16::from_le_bytes([b[0], b[1]]))
            } else {
                i32::from(c)
            }
        } else {
            let b = take(i, 2)?;
            i += 2;
            i32::from(u16::from_le_bytes([b[0], b[1]]))
        };
        let val = match kind(code) {
            Kind::Bin => {
                let n = usize::from(take(i, 1)?[0]);
                i += 1;
                let b = take(i, n)?;
                i += n;
                Val::Str(b)
            }
            Kind::F64 => {
                let b = take(i, 8)?;
                i += 8;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                let v = f64::from_le_bytes(a);
                if !v.is_finite() {
                    return Err(err(start, "non-finite number"));
                }
                Val::F(v)
            }
            Kind::I16 => {
                let b = take(i, 2)?;
                i += 2;
                Val::I(i64::from(i16::from_le_bytes([b[0], b[1]])))
            }
            Kind::I32 => {
                let b = take(i, 4)?;
                i += 4;
                Val::I(i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])))
            }
            Kind::I64 => {
                let b = take(i, 8)?;
                i += 8;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                Val::I(i64::from_le_bytes(a))
            }
            Kind::Bool => {
                let b = take(i, 1)?;
                i += 1;
                Val::I(i64::from(b[0]))
            }
            Kind::Str => {
                let rest = data.get(i..).unwrap_or(&[]);
                let n = rest
                    .iter()
                    .position(|&c| c == 0)
                    .ok_or_else(|| err(i, "unterminated string"))?;
                let s = &rest[..n];
                i += n + 1;
                Val::Str(s)
            }
        };
        tags.push(Tag {
            code,
            val,
            pos: start as u64,
        });
    }
    Ok(tags)
}

/// True when the data starts like a DWG file ("AC10xx" magic).
pub fn looks_like_dwg(data: &[u8]) -> bool {
    data.len() >= 6 && data.starts_with(b"AC10") && data[4..6].iter().all(u8::is_ascii_digit)
}

/// Tokenizes ASCII or binary DXF.
pub fn tokenize(data: &[u8]) -> Result<Vec<Tag<'_>>, TagError> {
    if data.starts_with(BINARY_SENTINEL) {
        binary(data)
    } else {
        ascii(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_typed_values_and_lines() {
        let t =
            ascii(b"  0\r\nSECTION\r\n 10\r\n1.5E+02\r\n 70\r\n     1\r\n 62\r\n1.0\r\n").unwrap();
        assert_eq!(t.len(), 4);
        assert!(t[0].is(0, "SECTION"));
        assert_eq!(t[1].f(), 150.0);
        assert_eq!(t[2].i(), 1);
        assert_eq!(t[3].i(), 1);
        assert_eq!(t[3].pos, 7);
    }

    #[test]
    fn ascii_errors_carry_the_line() {
        let e = ascii(b"  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n 10\nnot-a-number\n 20\n0\n")
            .unwrap_err();
        assert_eq!(e.pos, 8);
        let e = ascii(b"  0\nSECTION\nxx\nfoo\n").unwrap_err();
        assert_eq!(e.pos, 3);
        let e = ascii(b"  0\nSECTION\n  2\n").unwrap_err();
        assert_eq!(e.pos, 3);
        // BOM and trailing blank lines are fine
        assert_eq!(ascii(b"\xEF\xBB\xBF  0\nEOF\n\n\n").unwrap().len(), 1);
    }

    #[test]
    fn binary_two_byte_codes() {
        let mut d = BINARY_SENTINEL.to_vec();
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(b"SECTION\0");
        d.extend_from_slice(&9u16.to_le_bytes());
        d.extend_from_slice(b"$ACADVER\0");
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(b"AC1015\0");
        d.extend_from_slice(&10u16.to_le_bytes());
        d.extend_from_slice(&2.5f64.to_le_bytes());
        d.extend_from_slice(&70u16.to_le_bytes());
        d.extend_from_slice(&7i16.to_le_bytes());
        let t = binary(&d).unwrap();
        assert!(t[0].is(0, "SECTION"));
        assert_eq!(t[3].f(), 2.5);
        assert_eq!(t[4].i(), 7);
        // truncated value → error, never a panic
        let e = binary(&d[..d.len() - 1]).unwrap_err();
        assert!(e.binary);
    }

    #[test]
    fn dwg_magic() {
        assert!(looks_like_dwg(b"AC1032\0\0\0"));
        assert!(!looks_like_dwg(b"  0\nSECTION"));
    }
}
