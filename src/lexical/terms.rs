//! The words of one file's chunks, counted: what BM25 needs, kept by blob
//! id like the vectors so a search never re-reads a file it has seen.

use super::words::words;
use crate::chunk::Chunk;

/// A word as a 32-bit FNV-1a hash: a quarter of the bytes of most words,
/// and a collision only merges two rare words' counts.
pub type Term = u32;

pub fn term(word: &str) -> Term {
    word.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ Term::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// The distinct terms of `text`, in no particular order.
pub fn query_terms(text: &str) -> Vec<Term> {
    let mut terms: Vec<Term> = words(text).iter().map(|word| term(word)).collect();
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// One chunk's terms with their counts, sorted by term, and how many
/// words it has in all.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bag {
    pub(crate) len: u32,
    pub(crate) counts: Vec<(Term, u16)>,
}

impl Bag {
    /// Its body, its name and the name of its file: a method is found by
    /// the words of the file it lives in too.
    pub fn of(path: &str, chunk: &Chunk) -> Bag {
        let file = path.rsplit('/').next().unwrap_or(path);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        Bag::counted(
            [chunk.text.as_str(), &chunk.span.name, stem]
                .iter()
                .flat_map(|text| words(text))
                .map(|word| term(&word))
                .collect(),
        )
    }

    /// The words of any text, such as one entry of a session transcript.
    pub fn of_text(text: &str) -> Bag {
        Bag::counted(words(text).iter().map(|word| term(word)).collect())
    }

    fn counted(mut terms: Vec<Term>) -> Bag {
        let len = u32::try_from(terms.len()).unwrap_or(u32::MAX);
        terms.sort_unstable();
        let mut counts: Vec<(Term, u16)> = Vec::new();
        for t in terms {
            match counts.last_mut() {
                Some((last, count)) if *last == t => *count = count.saturating_add(1),
                _ => counts.push((t, 1)),
            }
        }
        Bag { len, counts }
    }

    pub fn len(&self) -> u32 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How often `term` occurs.
    pub fn count(&self, term: Term) -> u32 {
        self.counts
            .binary_search_by_key(&term, |&(t, _)| t)
            .map_or(0, |i| u32::from(self.counts[i].1))
    }
}

/// Every chunk of one file as a bag, in the order of its vectors' spans.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileTerms {
    pub(crate) bags: Vec<Bag>,
}

impl FileTerms {
    pub fn of(path: &str, chunks: &[Chunk]) -> FileTerms {
        FileTerms {
            bags: chunks.iter().map(|chunk| Bag::of(path, chunk)).collect(),
        }
    }

    pub fn bags(&self) -> &[Bag] {
        &self.bags
    }
}
