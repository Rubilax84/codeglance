//! The report: one line a check, its hint under it unless it is fine; or
//! one JSON object for scripts.

use super::{Check, State, healthy};
use serde::Serialize;

const HINT_MARK: &str = "    → ";

fn mark(state: State) -> char {
    match state {
        State::Ok => '✓',
        State::Warn => '!',
        State::Fail => '✗',
    }
}

/// The text report.
pub fn text(checks: &[Check]) -> String {
    let width = checks
        .iter()
        .map(|check| check.name.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for check in checks {
        out.push_str(&format!(
            "{} {:width$}  {}\n",
            mark(check.state),
            check.name,
            check.detail
        ));
        if let Some(hint) = check.hint.as_ref().filter(|_| check.state != State::Ok) {
            out.push_str(&format!("{HINT_MARK}{hint}\n"));
        }
    }
    out
}

#[derive(Serialize)]
struct Report<'a> {
    ok: bool,
    checks: &'a [Check],
}

/// `{"ok": bool, "checks": [{"name", "state": "ok"|"warn"|"fail", "detail", "hint"}]}`.
pub fn json(checks: &[Check]) -> String {
    let report = Report {
        ok: healthy(checks),
        checks,
    };
    serde_json::to_string_pretty(&report).expect("a report is plain data")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn sample() -> Vec<Check> {
        vec![
            Check::ok("cache", "fine"),
            Check::warn("semantic search", "no model", "codeglance model"),
            Check::fail("Codex server", "broken", "fix it"),
        ]
    }

    #[test]
    fn each_check_is_a_line_with_its_hint_under_it_unless_it_is_fine() {
        assert_eq!(
            text(&sample()),
            "✓ cache            fine\n\
             ! semantic search  no model\n    → codeglance model\n\
             ✗ Codex server     broken\n    → fix it\n"
        );
    }

    #[test]
    fn the_json_names_every_field_and_whether_all_is_well() {
        let report: Value = serde_json::from_str(&json(&sample())).unwrap();
        assert_eq!(report["ok"], false);
        assert_eq!(
            report["checks"][0],
            json!({"name": "cache", "state": "ok", "detail": "fine", "hint": null})
        );
        assert_eq!(report["checks"][1]["state"], "warn");
        assert_eq!(report["checks"][2]["state"], "fail");
        let fine: Value = serde_json::from_str(&json(&sample()[..2])).unwrap();
        assert_eq!(fine["ok"], true);
    }
}
