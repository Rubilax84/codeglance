//! Text to the words a developer would type: identifiers split at case,
//! digit and punctuation boundaries, lowercased, common English words
//! dropped and plurals folded (Harman's S-stemmer); a Russian or Ukrainian
//! word cut to its start, where its endings no longer tell its forms apart.

/// Words too common to tell two chunks apart.
const STOP_WORDS: &[&str] = &[
    "a", "about", "above", "after", "again", "against", "all", "also", "am", "an", "and", "any",
    "are", "as", "at", "be", "because", "been", "before", "being", "below", "between", "both",
    "but", "by", "can", "could", "did", "do", "does", "doing", "don", "down", "during", "each",
    "else", "every", "few", "for", "from", "further", "get", "gets", "got", "had", "has", "have",
    "having", "here", "how", "if", "in", "into", "is", "it", "its", "just", "let", "may", "me",
    "might", "more", "most", "must", "my", "no", "nor", "not", "now", "of", "off", "on", "once",
    "one", "only", "or", "other", "our", "out", "over", "own", "same", "shall", "should", "so",
    "some", "such", "than", "that", "the", "their", "them", "then", "there", "these", "they",
    "this", "those", "through", "to", "too", "under", "until", "up", "very", "was", "we", "were",
    "what", "when", "where", "which", "while", "who", "whom", "whose", "why", "will", "with",
    "would", "you", "your",
];
/// A word of one character says nothing.
const MIN_CHARS: usize = 2;
/// How much of a Cyrillic word is kept: Russian and Ukrainian put case and
/// number in the ending, so `хранение`, `хранения` and `хранением` count as
/// one word. Measured on questions asked of past sessions in other words
/// than their answers: more answers among the first ten than the whole
/// word, or six letters, found.
const CYRILLIC_STEM_CHARS: usize = 5;
const CYRILLIC: std::ops::RangeInclusive<char> = '\u{0400}'..='\u{04FF}';

/// The words of `text`, in order, repeats kept.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for run in text.split(|c: char| !c.is_alphanumeric()) {
        for part in parts(run) {
            let word = part.to_lowercase();
            if word.chars().count() >= MIN_CHARS && !STOP_WORDS.contains(&word.as_str()) {
                out.push(stem(word));
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Lower,
    Upper,
    Digit,
}

fn class(c: char) -> Class {
    match c {
        _ if c.is_numeric() => Class::Digit,
        _ if c.is_uppercase() => Class::Upper,
        _ => Class::Lower,
    }
}

/// `parseHTTPRequest2` -> `parse`, `HTTP`, `Request`, `2`.
pub(crate) fn parts(run: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = run.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        let (before, here) = (class(chars[i - 1].1), class(chars[i].1));
        let next_lower = chars
            .get(i + 1)
            .is_some_and(|&(_, c)| class(c) == Class::Lower);
        let boundary = match (before, here) {
            (Class::Lower, Class::Upper) => true,
            (Class::Upper, Class::Upper) => next_lower,
            (a, b) => (a == Class::Digit) != (b == Class::Digit),
        };
        if boundary {
            out.push(&run[chars[start].0..chars[i].0]);
            start = i;
        }
    }
    if !chars.is_empty() {
        out.push(&run[chars[start].0..]);
    }
    out
}

/// Harman's S-stemmer (its `-es` to `-e` rule is the same as dropping the
/// `s`): `entries` -> `entry`, `caches` -> `cache`, `orders` -> `order`;
/// `status` and `class` stay.
fn stem(mut word: String) -> String {
    if word.chars().any(|c| CYRILLIC.contains(&c)) {
        return word.chars().take(CYRILLIC_STEM_CHARS).collect();
    }
    let ends = |suffixes: &[&str], word: &str| suffixes.iter().any(|s| word.ends_with(s));
    if word.len() > 3 && word.ends_with("ies") && !ends(&["eies", "aies"], &word) {
        word.truncate(word.len() - 3);
        word.push('y');
    } else if word.len() > 2 && word.ends_with('s') && !ends(&["us", "ss"], &word) {
        word.pop();
    }
    word
}
