//! What an agent that guessed a tool's arguments is told. rmcp answers a
//! call whose arguments do not fit with `failed to deserialize parameters:
//! missing field ...` and nothing else; an agent that never saw the schema
//! then guesses again. The reply keeps that message and adds one line
//! naming the arguments the tool takes, written from the schema the server
//! lists, so the two never disagree.

use rmcp::model::{CallToolResponse, CallToolResult, ContentBlock, Tool};
use serde_json::{Map, Value};

/// How rmcp starts the text of an argument error.
const ARGUMENT_ERROR: &str = "failed to deserialize parameters:";
const SEPARATOR: &str = "; ";

/// `response` with the arguments `tool` takes named, when it is an
/// argument error and the tool is known; any other answer as it came.
pub(super) fn explained(response: CallToolResponse, tool: Option<&Tool>) -> CallToolResponse {
    match (response, tool) {
        (CallToolResponse::Complete(result), Some(tool)) => explain(result, tool).into(),
        (other, _) => other,
    }
}

fn explain(mut result: CallToolResult, tool: &Tool) -> CallToolResult {
    let is_error = result.is_error == Some(true);
    let message = match result.content.as_slice() {
        [block] => block.as_text().map(|text| text.text.as_str()),
        _ => None,
    };
    let Some(message) = message.filter(|text| is_error && text.starts_with(ARGUMENT_ERROR)) else {
        return result;
    };
    if let Some(takes) = takes(&tool.name, &tool.input_schema) {
        result.content = vec![ContentBlock::text(format!("{message}\n{takes}"))];
    }
    result
}

/// `name takes: a (required, string) - what it is; b (integer) ...`, the
/// required arguments first; none when the schema has no properties.
fn takes(name: &str, schema: &Map<String, Value>) -> Option<String> {
    let properties = schema.get("properties")?.as_object()?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let (needed, optional): (Vec<_>, Vec<_>) = properties
        .iter()
        .partition(|(property, _)| required.contains(&property.as_str()));
    let line: Vec<String> = needed
        .into_iter()
        .map(|(property, schema)| argument(property, schema, true))
        .chain(
            optional
                .into_iter()
                .map(|(property, schema)| argument(property, schema, false)),
        )
        .collect();
    (!line.is_empty()).then(|| format!("{name} takes: {}", line.join(SEPARATOR)))
}

/// One argument: its name, whether it is required and its type in
/// brackets, then the first sentence of its description.
fn argument(name: &str, schema: &Value, required: bool) -> String {
    let notes: Vec<String> = [required.then(|| "required".to_owned()), kind(schema)]
        .into_iter()
        .flatten()
        .collect();
    let notes = match notes.is_empty() {
        true => String::new(),
        false => format!(" ({})", notes.join(", ")),
    };
    let about = schema
        .get("description")
        .and_then(Value::as_str)
        .map(first_sentence)
        .filter(|sentence| !sentence.is_empty())
        .map(|sentence| format!(" - {sentence}"))
        .unwrap_or_default();
    format!("{name}{notes}{about}")
}

/// The type as a model reads it: `string`, `array of string`, `string|integer`.
fn kind(schema: &Value) -> Option<String> {
    match schema.get("type")? {
        Value::String(named) if named == "array" => {
            Some(match schema.get("items").and_then(kind) {
                Some(item) => format!("array of {item}"),
                None => named.clone(),
            })
        }
        Value::String(named) => Some(named.clone()),
        Value::Array(kinds) => {
            let kinds: Vec<&str> = kinds.iter().filter_map(Value::as_str).collect();
            (!kinds.is_empty()).then(|| kinds.join("|"))
        }
        _ => None,
    }
}

/// Up to the first full stop that ends a sentence, without it.
/// Whether a period followed by `rest` ends a sentence: the end of the
/// text, or a space and then a capital. "e.g. `origin/dev`" goes on.
fn ends_sentence(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some(c) if c.is_whitespace() => chars
            .find(|c| !c.is_whitespace())
            .is_none_or(char::is_uppercase),
        Some(_) => false,
    }
}

fn first_sentence(text: &str) -> &str {
    let text = text.trim();
    let end = text
        .char_indices()
        .find(|(at, c)| *c == '.' && ends_sentence(&text[at + 1..]))
        .map_or(text.len(), |(at, _)| at);
    text[..end].trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(schema: Value) -> Tool {
        let Value::Object(schema) = schema else {
            panic!("a schema is an object")
        };
        Tool::new("review_diff", "Reviews.", std::sync::Arc::new(schema))
    }

    fn argument_error(message: &str) -> CallToolResponse {
        CallToolResult::error(vec![ContentBlock::text(message)]).into()
    }

    fn message(response: &CallToolResponse) -> &str {
        let CallToolResponse::Complete(result) = response else {
            panic!("a complete answer")
        };
        &result.content[0].as_text().unwrap().text
    }

    fn explained_text(schema: Value) -> String {
        let response = argument_error("failed to deserialize parameters: missing field `ref`");
        message(&explained(response, Some(&tool(schema)))).to_owned()
    }

    #[test]
    fn the_message_stays_first_and_the_line_names_required_before_optional() {
        let text = explained_text(json!({
            "type": "object",
            "properties": {
                "base": {"type": "string", "description": "The base. Rarely needed."},
                "ref": {"type": "string", "description": "A git ref."}
            },
            "required": ["ref"]
        }));
        assert_eq!(
            text,
            "failed to deserialize parameters: missing field `ref`\n\
             review_diff takes: ref (required, string) - A git ref; base (string) - The base"
        );
    }

    #[test]
    fn a_missing_type_or_description_is_left_out_not_invented() {
        let text = explained_text(json!({
            "properties": {"a": {}, "b": {"description": ""}},
            "required": ["a"]
        }));
        assert!(
            text.ends_with("review_diff takes: a (required); b"),
            "{text}"
        );
    }

    #[test]
    fn an_array_says_of_what_and_a_union_lists_its_types() {
        let text = explained_text(json!({
            "properties": {
                "files": {"type": "array", "items": {"type": "string"}},
                "any": {"type": "array"},
                "either": {"type": ["string", "integer"]}
            },
            "required": ["files"]
        }));
        assert!(
            text.ends_with(
                "takes: files (required, array of string); any (array); either (string|integer)"
            ),
            "{text}"
        );
    }

    #[test]
    fn a_description_without_a_full_stop_is_taken_whole_and_a_dot_inside_a_word_is_not_one() {
        assert_eq!(first_sentence("Rank v1.2 files"), "Rank v1.2 files");
        assert_eq!(first_sentence("One. Two."), "One");
        assert_eq!(first_sentence("Ends here."), "Ends here");
        assert_eq!(
            first_sentence("A ref, e.g. `dev`, or a tag. More."),
            "A ref, e.g. `dev`, or a tag"
        );
        assert_eq!(first_sentence("Trailing.  "), "Trailing");
    }

    #[test]
    fn a_tool_without_properties_or_an_unknown_tool_keeps_the_message() {
        let original = "failed to deserialize parameters: nope";
        for schema in [json!({"type": "object"}), json!({"properties": {}})] {
            let text =
                message(&explained(argument_error(original), Some(&tool(schema)))).to_owned();
            assert_eq!(text, original);
        }
        let unknown = explained(argument_error(original), None);
        assert_eq!(message(&unknown), original);
    }

    #[test]
    fn only_an_argument_error_is_explained() {
        let schema = json!({"properties": {"ref": {"type": "string"}}});
        let tool = tool(schema);
        let other_error: CallToolResponse =
            CallToolResult::error(vec![ContentBlock::text("no repository")]).into();
        assert_eq!(
            message(&explained(other_error, Some(&tool))),
            "no repository"
        );
        let success: CallToolResponse = CallToolResult::success(vec![ContentBlock::text(
            "failed to deserialize parameters: said by a file",
        )])
        .into();
        assert_eq!(
            message(&explained(success, Some(&tool))),
            "failed to deserialize parameters: said by a file"
        );
        let two_blocks: CallToolResponse = CallToolResult::error(vec![
            ContentBlock::text("failed to deserialize parameters: x"),
            ContentBlock::text("more"),
        ])
        .into();
        let CallToolResponse::Complete(result) = explained(two_blocks, Some(&tool)) else {
            panic!("a complete answer")
        };
        assert_eq!(result.content.len(), 2);
    }

    /// The message rmcp writes for `{"base": "dev"}`, over the schema the
    /// server really lists for review_diff.
    #[test]
    fn a_real_routes_wrong_call_is_told_what_the_tool_takes() {
        let mut router = super::super::allow::every_router();
        super::super::schema::slim_router(&mut router);
        let error =
            serde_json::from_value::<super::super::review::ReviewDiffArgs>(json!({"base": "dev"}))
                .unwrap_err();
        let response = argument_error(&format!("{ARGUMENT_ERROR} {error}"));
        let text = message(&explained(response, router.get("review_diff"))).to_owned();
        assert!(text.contains("missing field `ref`"), "{text}");
        let takes = text.lines().nth(1).unwrap();
        assert!(
            takes.starts_with("review_diff takes: ref (required, string)"),
            "{takes}"
        );
        assert!(takes.contains("depth (integer)"), "{takes}");
    }
}
