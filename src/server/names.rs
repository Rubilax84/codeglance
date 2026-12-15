//! The names a lookup is about, the same in find_symbol, read_symbol and
//! find_uses: `names`, a list the schema shows, and `name`, the form older
//! callers and permission rules know, a string that may hold several names
//! (or, as before, a list).

use anyhow::{Result, bail};
use rmcp::schemars;
use serde::Deserialize;

/// What a call says about the names it wants. Neither field is `required`
/// in the schema (a top-level `anyOf` is refused by some clients); `asked`
/// says when one of the two is missing.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Lookup {
    /// Names to look up, up to 8 in one call: `["parseConfig", "Cart.add"]`.
    pub names: Option<Vec<String>>,
    /// One name or `Class.method`, or several space-separated; `names` is better.
    #[serde(default, deserialize_with = "one_or_several")]
    #[schemars(with = "Option<String>")]
    pub name: Option<String>,
}

impl Lookup {
    /// The names as `several` splits them: one string. Exactly one of
    /// `names` and `name` must be given, and `names` not empty.
    pub fn asked(&self) -> Result<String> {
        match (&self.names, &self.name) {
            (Some(_), Some(_)) => bail!("give `names` or `name`, not both"),
            (Some(names), None) if names.is_empty() => {
                bail!("`names` is empty: give at least one name")
            }
            (Some(names), None) => Ok(names.join(" ")),
            (None, Some(name)) => Ok(name.clone()),
            (None, None) => bail!("give `names`, e.g. [\"parseConfig\", \"Cart.add\"]"),
        }
    }
}

/// `name` as a string, or the list a model may send instead: its names
/// joined by a space, as `several` splits them.
fn one_or_several<'de, D: serde::Deserializer<'de>>(given: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Names {
        One(String),
        Several(Vec<String>),
    }
    Ok(
        Option::<Names>::deserialize(given)?.map(|names| match names {
            Names::One(name) => name,
            Names::Several(names) => names.join(" "),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn asked(args: serde_json::Value) -> Result<String> {
        serde_json::from_value::<Lookup>(args)?.asked()
    }

    #[test]
    fn a_names_array_is_the_names_joined() {
        assert_eq!(
            asked(json!({"names": ["parseConfig", "Cart.add"]})).unwrap(),
            "parseConfig Cart.add"
        );
    }

    #[test]
    fn a_name_string_stays_as_given_one_or_space_joined() {
        assert_eq!(asked(json!({"name": "Cart"})).unwrap(), "Cart");
        assert_eq!(asked(json!({"name": "A B,C"})).unwrap(), "A B,C");
    }

    #[test]
    fn a_name_list_is_still_accepted_and_nothing_else() {
        assert_eq!(
            asked(json!({"name": ["A", "Cart.add"]})).unwrap(),
            "A Cart.add"
        );
        assert!(asked(json!({"name": 3})).is_err());
        assert!(asked(json!({"names": "A"})).is_err());
    }

    #[test]
    fn both_given_is_refused_in_words_even_when_one_is_empty() {
        for both in [
            json!({"names": ["A"], "name": "B"}),
            json!({"names": [], "name": "B"}),
        ] {
            let error = asked(both).unwrap_err().to_string();
            assert!(error.contains("not both"), "{error}");
        }
    }

    #[test]
    fn an_empty_array_or_nothing_is_a_clear_error() {
        let empty = asked(json!({"names": []})).unwrap_err().to_string();
        assert!(empty.contains("`names` is empty"), "{empty}");
        let none = asked(json!({})).unwrap_err().to_string();
        assert!(none.contains("give `names`"), "{none}");
    }
}
