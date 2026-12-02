//! One file's vectors as bytes: a magic, the length of a JSON header with
//! the dimensions and the spans, then every value as little-endian f16.

use super::FileVectors;
use crate::chunk::Span;
use half::f16;
use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 4] = b"CGV1";
const LEN_BYTES: usize = 4;
const VALUE_BYTES: usize = 2;

#[derive(Serialize, Deserialize)]
struct Header {
    dims: usize,
    spans: Vec<Span>,
}

pub fn encode(vectors: &FileVectors) -> Option<Vec<u8>> {
    let header = serde_json::to_vec(&Header {
        dims: vectors.dims(),
        spans: vectors.spans().to_vec(),
    })
    .ok()?;
    let header_len = u32::try_from(header.len()).ok()?;
    let mut out = Vec::with_capacity(
        MAGIC.len() + LEN_BYTES + header.len() + vectors.values().len() * VALUE_BYTES,
    );
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&header);
    for value in vectors.values() {
        out.extend_from_slice(&value.to_le_bytes());
    }
    Some(out)
}

/// `None` for anything that is not exactly what `encode` writes.
pub fn decode(bytes: &[u8]) -> Option<FileVectors> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (len, rest) = rest.split_first_chunk::<LEN_BYTES>()?;
    let header_len = usize::try_from(u32::from_le_bytes(*len)).ok()?;
    if rest.len() < header_len {
        return None;
    }
    let (header, values) = rest.split_at(header_len);
    let header: Header = serde_json::from_slice(header).ok()?;
    let values = values
        .as_chunks::<VALUE_BYTES>()
        .0
        .iter()
        .map(|pair| f16::from_le_bytes(*pair))
        .collect();
    FileVectors::from_parts(header.dims, header.spans, values)
}
