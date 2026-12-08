//! A path as git quotes it in what it prints for people (a `diff`
//! header): between double quotes, with C escapes for a quote, a
//! backslash, a control character and, unless `core.quotePath` is off,
//! each byte past ASCII as three octal digits.

/// The path `text` stands for when git quoted it (`"we\"ird.ts"`); `None`
/// for text that is not one quoted path or does not decode to UTF-8.
pub fn unquoted(text: &str) -> Option<String> {
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut bytes = Vec::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            return None;
        }
        if c != '\\' {
            let mut buffer = [0; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            continue;
        }
        let escaped = chars.next()?;
        bytes.push(match escaped {
            'a' => 0x07,
            'b' => 0x08,
            't' => b'\t',
            'n' => b'\n',
            'v' => 0x0b,
            'f' => 0x0c,
            'r' => b'\r',
            '"' | '\\' => escaped as u8,
            '0'..='3' => {
                let digits = [Some(escaped), chars.next(), chars.next()];
                let mut byte = 0u8;
                for digit in digits {
                    byte = byte * 8 + digit?.to_digit(8)? as u8;
                }
                byte
            }
            _ => return None,
        });
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_path_is_read_back_and_anything_else_is_none() {
        assert_eq!(
            unquoted(r#""b/we\"ird.ts""#).as_deref(),
            Some("b/we\"ird.ts")
        );
        assert_eq!(unquoted(r#""b/a\\b.ts""#).as_deref(), Some("b/a\\b.ts"));
        assert_eq!(unquoted(r#""b/a\"""#).as_deref(), Some("b/a\""));
        assert_eq!(
            unquoted(r#""b/caf\303\251.ts""#).as_deref(),
            Some("b/café.ts")
        );
        assert_eq!(
            unquoted(r#""b/a\nb\t\a\b\v\f\r""#).as_deref(),
            Some("b/a\nb\t\u{7}\u{8}\u{b}\u{c}\r")
        );
        for odd in [
            "b/plain.ts",
            r#""b/open"#,
            r#""b/a"b""#,
            r#""b/a\q""#,
            r#""\""#,
            r#""b/\4""#,
            r#""b/\38""#,
            r#""b/\377""#,
        ] {
            assert_eq!(unquoted(odd), None, "{odd}");
        }
    }
}
