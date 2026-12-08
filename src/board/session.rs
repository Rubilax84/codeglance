//! The session a seat or an entry belongs to, as the agent's own client
//! names it (Claude Code: the `session_id` of a hook event, its
//! transcript's file name). It links a claim to the conversation that made
//! it. Only a plain id is kept: letters, digits, `-` and `_`, at most
//! `SESSION_CHARS`; anything else is dropped, never stored or shown.

use serde::{Deserialize, Deserializer};

/// The longest session id kept.
pub const SESSION_CHARS: usize = 64;
/// As much of a session id as a board line shows: enough for a prefix
/// `envai recall --session` takes.
pub const SESSION_SHOWN: usize = 8;

/// `raw` when it is a plain session id, else nothing.
pub fn session_id(raw: &str) -> Option<String> {
    let plain = !raw.is_empty()
        && raw.len() <= SESSION_CHARS
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| raw.to_owned())
}

/// The head of `id` a board line shows.
pub fn session_shown(id: &str) -> &str {
    id.get(..SESSION_SHOWN).unwrap_or(id)
}

/// Reads a session id from a board file, dropping one that is not plain:
/// what a file holds passes the same check as what a hook gives.
pub(super) fn plain_or_none<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let raw: Option<String> = Option::deserialize(deserializer)?;
    Ok(raw.as_deref().and_then(session_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_id_of_at_most_sixty_four_characters_is_kept() {
        for plain in [
            "0b7d3c1e-5f2a-4c8e-9d61-3a4b5c6d7e8f",
            "a_b-C9",
            &"x".repeat(SESSION_CHARS),
        ] {
            assert_eq!(session_id(plain).as_deref(), Some(plain), "{plain}");
        }
        for odd in [
            "",
            "a b",
            "a/b",
            "..",
            "../x",
            "a\nb",
            "é1234567",
            &"x".repeat(SESSION_CHARS + 1),
        ] {
            assert_eq!(session_id(odd), None, "{odd:?}");
        }
    }

    #[test]
    fn a_line_shows_the_first_eight_characters() {
        assert_eq!(session_shown("0b7d3c1e-5f2a"), "0b7d3c1e");
        assert_eq!(session_shown("abc"), "abc");
    }
}
