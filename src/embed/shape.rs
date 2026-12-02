//! The fixed input lengths the model was converted for, and a token list
//! padded to the shortest that holds it.

/// Each is one function `tokens_<N>` of the model; the Neural Engine runs
/// only shapes fixed when the model is compiled.
pub const LENGTHS: [usize; 3] = [128, 256, 512];
pub const PAD_ID: i32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Padded {
    pub length: usize,
    pub input_ids: Vec<i32>,
    pub attention_mask: Vec<i32>,
}

/// `ids` padded to the smallest of `lengths` that fits, or cut to the
/// largest; `lengths` is ascending and not empty.
pub fn pad(ids: &[u32], lengths: &[usize]) -> Padded {
    let longest = lengths.last().copied().unwrap_or_default();
    let length = lengths
        .iter()
        .copied()
        .find(|&length| length >= ids.len())
        .unwrap_or(longest);
    let kept = ids.len().min(length);
    let mut input_ids: Vec<i32> = ids[..kept]
        .iter()
        .map(|&id| i32::try_from(id).unwrap_or(PAD_ID))
        .collect();
    let mut attention_mask = vec![1; kept];
    input_ids.resize(length, PAD_ID);
    attention_mask.resize(length, 0);
    Padded {
        length,
        input_ids,
        attention_mask,
    }
}
