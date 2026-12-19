//! Stage 1b: tags → `RawDrawing` (header, layers, blocks, entities).

use crate::tags::Tag;
use std::collections::HashMap;

/// One entity: its type, its own tags (after the `0` tag), and following sub-entities (VERTEX, ATTRIB).
#[derive(Clone, Debug)]
pub struct RawEnt<'a> {
    /// Entity type (upper case), e.g. `LINE`.
    pub kind: String,
    /// Tags of the entity (without the leading `0` tag).
    pub tags: &'a [Tag<'a>],
    /// Position (line or byte offset) of the entity's `0` tag.
    pub pos: u64,
    /// VERTEX entities of a POLYLINE, ATTRIB entities of an INSERT.
    pub children: Vec<RawEnt<'a>>,
}

impl<'a> RawEnt<'a> {
    /// First tag with `code`.
    pub fn get(&self, code: i32) -> Option<&Tag<'a>> {
        self.tags.iter().find(|t| t.code == code)
    }
    /// f64 of the first tag with `code`, or `default`.
    pub fn f(&self, code: i32, default: f64) -> f64 {
        self.get(code).map_or(default, Tag::f)
    }
    /// i64 of the first tag with `code`, or `default`.
    pub fn i(&self, code: i32, default: i64) -> i64 {
        self.get(code).map_or(default, Tag::i)
    }
    /// Layer name (code 8), `0` when missing.
    pub fn layer(&self) -> String {
        self.get(8).map_or_else(|| "0".to_string(), Tag::text)
    }
    /// Extrusion direction (210/220/230), default +Z.
    pub fn extrusion(&self) -> (f64, f64, f64) {
        (self.f(210, 0.0), self.f(220, 0.0), self.f(230, 1.0))
    }
}

/// Layer table entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawLayer {
    /// Name.
    pub name: String,
    /// Off (negative colour) or frozen (flag bit 1).
    pub hidden: bool,
}

/// Block definition.
#[derive(Clone, Debug)]
pub struct RawBlock<'a> {
    /// Name as written.
    pub name: String,
    /// Base point.
    pub base: (f64, f64),
    /// Entities.
    pub ents: Vec<RawEnt<'a>>,
    /// Block flags (code 70): 4 = xref, 1 = anonymous.
    pub flags: i64,
}

/// Parsed DXF structure.
#[derive(Clone, Debug, Default)]
pub struct RawDrawing<'a> {
    /// `$ACADVER` (e.g. `AC1015`).
    pub acadver: String,
    /// `$INSUNITS` when present.
    pub insunits: Option<i64>,
    /// `$DWGCODEPAGE` raw bytes when present.
    pub codepage: Option<String>,
    /// Layer table.
    pub layers: Vec<RawLayer>,
    /// Blocks by upper-case name.
    pub blocks: HashMap<String, RawBlock<'a>>,
    /// Model-space entities of the ENTITIES section.
    pub ents: Vec<RawEnt<'a>>,
}

/// A structure error (position of the offending tag).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructError {
    /// Line / byte offset.
    pub pos: u64,
    /// Reason (English, technical).
    pub reason: String,
}

/// Splits a flat tag slice at `0` tags into entities, grouping POLYLINE→VERTEX→SEQEND and
/// INSERT→ATTRIB→SEQEND.
fn split_entities<'a>(tags: &'a [Tag<'a>]) -> Vec<RawEnt<'a>> {
    // First pass: flat list of (kind, tags, pos).
    let mut flat: Vec<RawEnt<'a>> = Vec::new();
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code != 0 {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut j = start;
        while j < tags.len() && tags[j].code != 0 {
            j += 1;
        }
        flat.push(RawEnt {
            kind: tags[i].text().to_ascii_uppercase(),
            tags: &tags[start..j],
            pos: tags[i].pos,
            children: Vec::new(),
        });
        i = j;
    }
    // Second pass: attach children.
    let mut out: Vec<RawEnt<'a>> = Vec::with_capacity(flat.len());
    let mut it = flat.into_iter().peekable();
    while let Some(mut e) = it.next() {
        let child_kind = match e.kind.as_str() {
            "POLYLINE" => Some("VERTEX"),
            "INSERT" => Some("ATTRIB"),
            _ => None,
        };
        if let Some(ck) = child_kind {
            while let Some(n) = it.peek() {
                if n.kind == ck {
                    if let Some(c) = it.next() {
                        e.children.push(c);
                    }
                } else if n.kind == "SEQEND" {
                    it.next();
                    break;
                } else {
                    break;
                }
            }
        } else if e.kind == "SEQEND" {
            continue; // stray
        }
        out.push(e);
    }
    out
}

/// Parses the section structure.
pub fn parse<'a>(tags: &'a [Tag<'a>]) -> Result<RawDrawing<'a>, StructError> {
    let mut d = RawDrawing::default();
    let mut i = 0;
    let n = tags.len();
    let mut saw_section = false;
    while i < n {
        let t = &tags[i];
        if t.is(0, "EOF") {
            return finish(d, saw_section, t.pos);
        }
        if t.code == 999 {
            i += 1;
            continue;
        }
        if !t.is(0, "SECTION") {
            return Err(StructError {
                pos: t.pos,
                reason: format!("expected SECTION, found group {} {:?}", t.code, t.text()),
            });
        }
        saw_section = true;
        let name = match tags.get(i + 1) {
            Some(nt) if nt.code == 2 => nt.text().to_ascii_uppercase(),
            _ => {
                return Err(StructError {
                    pos: t.pos,
                    reason: "SECTION without a name".into(),
                });
            }
        };
        let body_start = i + 2;
        let mut j = body_start;
        while j < n && !tags[j].is(0, "ENDSEC") {
            j += 1;
        }
        if j >= n {
            return Err(StructError {
                pos: tags.last().map_or(t.pos, |l| l.pos),
                reason: format!("unexpected end of file inside section {name}"),
            });
        }
        let body = &tags[body_start..j];
        match name.as_str() {
            "HEADER" => header(body, &mut d),
            "TABLES" => tables(body, &mut d),
            "BLOCKS" => blocks(body, &mut d)?,
            "ENTITIES" => {
                d.ents
                    .extend(split_entities(body).into_iter().filter(|e| !paper_space(e)));
            }
            _ => {}
        }
        i = j + 1;
    }
    // No EOF: accept only when every section was closed.
    let pos = tags.last().map_or(0, |t| t.pos);
    finish(d, saw_section, pos)
}

fn finish(d: RawDrawing<'_>, saw_section: bool, pos: u64) -> Result<RawDrawing<'_>, StructError> {
    if !saw_section {
        return Err(StructError {
            pos,
            reason: "no DXF sections found".into(),
        });
    }
    Ok(d)
}

fn paper_space(e: &RawEnt<'_>) -> bool {
    e.i(67, 0) == 1
}

fn header<'a>(body: &'a [Tag<'a>], d: &mut RawDrawing<'a>) {
    let mut i = 0;
    while i < body.len() {
        if body[i].code == 9 {
            let var = body[i].text().to_ascii_uppercase();
            let val = body.get(i + 1);
            match (var.as_str(), val) {
                ("$ACADVER", Some(v)) => d.acadver = v.text(),
                ("$INSUNITS", Some(v)) => d.insunits = Some(v.i()),
                ("$DWGCODEPAGE", Some(v)) => d.codepage = Some(v.text()),
                _ => {}
            }
        }
        i += 1;
    }
}

fn tables<'a>(body: &'a [Tag<'a>], d: &mut RawDrawing<'a>) {
    // Find TABLE LAYER … ENDTAB and read LAYER records.
    let mut i = 0;
    while i < body.len() {
        if body[i].is(0, "TABLE") && body.get(i + 1).is_some_and(|t| t.is(2, "LAYER")) {
            let mut j = i + 2;
            while j < body.len() && !body[j].is(0, "ENDTAB") {
                j += 1;
            }
            for e in split_entities(&body[i + 2..j]) {
                if e.kind == "LAYER" {
                    let name = e.get(2).map(Tag::text).unwrap_or_default();
                    let hidden = e.i(70, 0) & 1 == 1 || e.i(62, 7) < 0;
                    d.layers.push(RawLayer { name, hidden });
                }
            }
            i = j;
        }
        i += 1;
    }
}

fn blocks<'a>(body: &'a [Tag<'a>], d: &mut RawDrawing<'a>) -> Result<(), StructError> {
    let ents = split_entities(body);
    let mut it = ents.into_iter();
    while let Some(e) = it.next() {
        if e.kind != "BLOCK" {
            continue;
        }
        let name = e.get(2).map(Tag::text).unwrap_or_default();
        let base = (e.f(10, 0.0), e.f(20, 0.0));
        let flags = e.i(70, 0);
        let mut content = Vec::new();
        let mut closed = false;
        for c in it.by_ref() {
            if c.kind == "ENDBLK" {
                closed = true;
                break;
            }
            content.push(c);
        }
        if !closed {
            return Err(StructError {
                pos: e.pos,
                reason: format!("block {name:?} has no ENDBLK"),
            });
        }
        d.blocks.insert(
            name.to_uppercase(),
            RawBlock {
                name,
                base,
                ents: content,
                flags,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::ascii;

    #[test]
    fn sections_layers_blocks_entities() {
        let src = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                   0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n0\nLAYER\n2\nCUT\n70\n0\n62\n7\n\
                   0\nLAYER\n2\nOFF\n70\n0\n62\n-7\n0\nENDTAB\n0\nENDSEC\n\
                   0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nB1\n70\n0\n10\n1\n20\n2\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDBLK\n0\nENDSEC\n\
                   0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n8\nCUT\n66\n1\n70\n1\n0\nVERTEX\n10\n0\n20\n0\n0\nVERTEX\n10\n1\n20\n0\n0\nSEQEND\n\
                   0\nLINE\n8\nCUT\n67\n1\n10\n0\n20\n0\n11\n1\n21\n0\n0\nINSERT\n8\nCUT\n2\nb1\n0\nENDSEC\n0\nEOF\n";
        let tags = ascii(src.as_bytes()).unwrap();
        let d = parse(&tags).unwrap();
        assert_eq!(d.acadver, "AC1015");
        assert_eq!(d.insunits, Some(4));
        assert_eq!(d.layers.len(), 2);
        assert!(d.layers[1].hidden && !d.layers[0].hidden);
        assert_eq!(d.blocks["B1"].base, (1.0, 2.0));
        assert_eq!(d.blocks["B1"].ents.len(), 1);
        // paper-space LINE dropped; POLYLINE has 2 vertices
        assert_eq!(d.ents.len(), 2);
        assert_eq!(d.ents[0].children.len(), 2);
        assert_eq!(d.ents[1].kind, "INSERT");
    }

    #[test]
    fn truncated_section_is_an_error() {
        let tags = ascii(b"0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n").unwrap();
        assert!(parse(&tags).is_err());
        let tags = ascii(b"0\nLINE\n").unwrap();
        assert!(parse(&tags).is_err());
        // sections closed but no EOF → accepted
        let tags = ascii(b"0\nSECTION\n2\nENTITIES\n0\nENDSEC\n").unwrap();
        assert!(parse(&tags).is_ok());
    }
}
