//! Binary columns (PLAN §6.6): `zstd( version byte ‖ postcard(value) )`, and plain compression for
//! source files.

use crate::StoreError;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Current format version of encoded values.
pub const FORMAT_VERSION: u8 = 1;

const LEVEL: i32 = 3;

/// Encodes a value: version byte, postcard, zstd.
pub fn encode<T: Serialize>(v: &T) -> Result<Vec<u8>, StoreError> {
    let mut raw = vec![FORMAT_VERSION];
    let body = postcard::to_stdvec(v).map_err(|e| StoreError::Blob(e.to_string()))?;
    raw.extend_from_slice(&body);
    compress(&raw)
}

/// Decodes a value written by [`encode`]. A newer format version is an error, never a guess.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, StoreError> {
    let raw = decompress(bytes)?;
    match raw.split_first() {
        Some((&FORMAT_VERSION, body)) => {
            postcard::from_bytes(body).map_err(|e| StoreError::Blob(e.to_string()))
        }
        Some((v, _)) => Err(StoreError::Blob(format!(
            "unsupported blob format version {v}"
        ))),
        None => Err(StoreError::Blob("empty blob".into())),
    }
}

/// zstd compression.
pub fn compress(bytes: &[u8]) -> Result<Vec<u8>, StoreError> {
    zstd::bulk::compress(bytes, LEVEL).map_err(|e| StoreError::Blob(e.to_string()))
}

/// Largest decompressed size accepted (a corrupted or hostile blob cannot exhaust memory).
pub const MAX_DECOMPRESSED: usize = 512 * 1024 * 1024;

/// zstd decompression.
pub fn decompress(bytes: &[u8]) -> Result<Vec<u8>, StoreError> {
    let mut out = Vec::new();
    let mut dec =
        zstd::stream::read::Decoder::new(bytes).map_err(|e| StoreError::Blob(e.to_string()))?;
    let mut limited = std::io::Read::take(&mut dec, MAX_DECOMPRESSED as u64 + 1);
    std::io::Read::read_to_end(&mut limited, &mut out)
        .map_err(|e| StoreError::Blob(e.to_string()))?;
    if out.len() > MAX_DECOMPRESSED {
        return Err(StoreError::Blob("blob too large".into()));
    }
    Ok(out)
}

/// Non-cryptographic 64-bit FNV-1a hash as hex (source file identity for "same file again").
pub fn hash_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_geom::{Contour, Edge, Island, P2, PartGeometry};

    #[test]
    fn round_trip_and_versioning() {
        let g = PartGeometry {
            islands: vec![Island {
                outer: Contour::new(vec![
                    Edge::Line {
                        a: P2 { x: 0.0, y: 0.0 },
                        b: P2 { x: 10.0, y: 0.0 },
                    },
                    Edge::Arc {
                        c: P2 { x: 10.0, y: 5.0 },
                        r: 5.0,
                        start: -1.5,
                        sweep: 3.1,
                    },
                ]),
                holes: vec![],
            }],
            ..PartGeometry::default()
        };
        let b = encode(&g).unwrap();
        let back: PartGeometry = decode(&b).unwrap();
        assert_eq!(back, g);
        // a future version is refused
        let mut raw = decompress(&b).unwrap();
        raw[0] = 99;
        let fut = compress(&raw).unwrap();
        assert!(decode::<PartGeometry>(&fut).is_err());
        assert!(decode::<PartGeometry>(b"garbage").is_err());
        assert_eq!(hash_hex(b""), "cbf29ce484222325");
    }
}
