//! One file's terms as bytes: a magic, the number of bags, then per bag
//! its length, its number of terms and each term with its count, all
//! little-endian.

use super::terms::{Bag, FileTerms};

const MAGIC: &[u8; 4] = b"CGT1";
const TERM_BYTES: usize = 6;

pub fn encode(terms: &FileTerms) -> Option<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&u32::try_from(terms.bags.len()).ok()?.to_le_bytes());
    for bag in &terms.bags {
        out.extend_from_slice(&bag.len.to_le_bytes());
        out.extend_from_slice(&u32::try_from(bag.counts.len()).ok()?.to_le_bytes());
        for (term, count) in &bag.counts {
            out.extend_from_slice(&term.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
        }
    }
    Some(out)
}

/// `None` for anything that is not exactly what `encode` writes.
pub fn decode(bytes: &[u8]) -> Option<FileTerms> {
    let mut rest = bytes.strip_prefix(MAGIC)?;
    let bag_count = take_u32(&mut rest)?;
    let mut bags = Vec::new();
    for _ in 0..bag_count {
        let len = take_u32(&mut rest)?;
        let term_count = usize::try_from(take_u32(&mut rest)?).ok()?;
        let (terms, after) = rest.split_at_checked(term_count.checked_mul(TERM_BYTES)?)?;
        rest = after;
        let counts: Vec<(u32, u16)> = terms
            .as_chunks::<TERM_BYTES>()
            .0
            .iter()
            .map(|t| {
                let term = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
                (term, u16::from_le_bytes([t[4], t[5]]))
            })
            .collect();
        if !counts.is_sorted_by(|a, b| a.0 < b.0) {
            return None;
        }
        bags.push(Bag { len, counts });
    }
    rest.is_empty().then_some(FileTerms { bags })
}

fn take_u32(rest: &mut &[u8]) -> Option<u32> {
    let (value, after) = rest.split_first_chunk::<4>()?;
    *rest = after;
    Some(u32::from_le_bytes(*value))
}
