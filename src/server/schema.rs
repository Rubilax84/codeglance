//! The input schemas the server lists. They ride in every model request of
//! every agent, so they say only what the model needs: schemars writes an
//! `Option` as `"type": ["string", "null"]`, adds `$schema`, and a `format`
//! (`uint64`) nothing reads; a field the model may leave out is already
//! said by not being `required`. `slim` takes those out, in one place,
//! after the router is built.

use super::Server;
use rmcp::handler::server::router::tool::ToolRouter;
use serde_json::{Map, Value};
use std::sync::Arc;

/// Keys whose value is a map of schemas by name; its keys are not keywords.
const SCHEMA_MAPS: [&str; 3] = ["properties", "$defs", "definitions"];
/// Keys whose value is data, never a schema.
const DATA_KEYS: [&str; 4] = ["default", "enum", "const", "examples"];
const NULL: &str = "null";

/// Slims the input schema of every tool in `router`.
pub(super) fn slim_router(router: &mut ToolRouter<Server>) {
    for route in router.map.values_mut() {
        let mut schema = Map::clone(&route.attr.input_schema);
        slim(&mut schema);
        route.attr.input_schema = Arc::new(schema);
    }
}

/// Removes `$schema` and `format`, and `null` from a `type` list (a list of
/// one becomes the type itself), in the schema and every schema below it.
fn slim(schema: &mut Map<String, Value>) {
    schema.remove("$schema");
    schema.remove("format");
    if let Some(Value::Array(types)) = schema.get_mut("type") {
        let had_null = types.iter().any(|kind| kind == NULL);
        types.retain(|kind| kind != NULL);
        if types.is_empty() && had_null {
            types.push(Value::from(NULL));
        }
        if let [only] = types.as_slice() {
            let only = only.clone();
            schema.insert("type".to_owned(), only);
        }
    }
    for (key, value) in schema.iter_mut() {
        if DATA_KEYS.contains(&key.as_str()) {
            continue;
        }
        match (SCHEMA_MAPS.contains(&key.as_str()), value) {
            (true, Value::Object(named)) => named.values_mut().for_each(slim_value),
            (false, value) => slim_value(value),
            _ => {}
        }
    }
}

fn slim_value(value: &mut Value) {
    match value {
        Value::Object(schema) => slim(schema),
        Value::Array(schemas) => schemas.iter_mut().for_each(slim_value),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every tool the server can list, search_code and the board included.
    fn every_tool() -> ToolRouter<Server> {
        let mut router = super::super::allow::every_router();
        slim_router(&mut router);
        router
    }

    /// Where `schema` still has `$schema`, an array `type` or a `format` key
    /// (a property may be called `format`: only schemas are looked at).
    fn leftovers(schema: &Value, at: &str, found: &mut Vec<String>) {
        let Value::Object(map) = schema else { return };
        for bad in ["$schema", "format"] {
            if map.contains_key(bad) {
                found.push(format!("{at}.{bad}"));
            }
        }
        if map.get("type").is_some_and(Value::is_array) {
            found.push(format!("{at}.type"));
        }
        for (key, value) in map {
            if SCHEMA_MAPS.contains(&key.as_str()) {
                for (name, sub) in value.as_object().into_iter().flatten() {
                    leftovers(sub, &format!("{at}.{key}.{name}"), found);
                }
            } else if !DATA_KEYS.contains(&key.as_str()) {
                match value {
                    Value::Array(subs) => subs.iter().for_each(|s| leftovers(s, at, found)),
                    sub => leftovers(sub, &format!("{at}.{key}"), found),
                }
            }
        }
    }

    #[test]
    fn no_listed_input_schema_carries_the_schema_key_an_array_type_or_a_format() {
        let tools = every_tool().list_all();
        assert_eq!(tools.len(), 13, "every tool is listed");
        for tool in tools {
            let mut found = Vec::new();
            leftovers(
                &Value::Object(Map::clone(&tool.input_schema)),
                "",
                &mut found,
            );
            assert!(found.is_empty(), "{}: {found:?}", tool.name);
        }
    }

    #[test]
    fn a_server_lists_only_slimmed_schemas() {
        let roots = crate::roots::Roots::new(
            None,
            crate::tools::Tools::nowhere(std::path::PathBuf::from("/")),
            None,
            None,
        );
        let server = Server::new(roots, None, None);
        for tool in server.tool_router.list_all() {
            let text = serde_json::to_string(&*tool.input_schema).unwrap();
            assert!(
                !text.contains("$schema") && !text.contains("\"null\""),
                "{text}"
            );
        }
    }

    #[test]
    fn an_optional_field_is_a_plain_type_left_out_of_required() {
        let claim = every_tool()
            .list_all()
            .into_iter()
            .find(|tool| tool.name == "claim")
            .unwrap();
        let schema = Value::Object(Map::clone(&claim.input_schema));
        assert_eq!(schema["properties"]["why"]["type"], "string");
        assert_eq!(schema["properties"]["minutes"]["type"], "integer");
        assert_eq!(schema["properties"]["minutes"]["minimum"], 0);
        assert_eq!(schema["properties"]["files"]["type"], "array");
        assert_eq!(schema["required"], json!(["files"]));
    }

    #[test]
    fn slimming_leaves_a_type_that_is_not_nullable_and_a_property_called_format() {
        let mut schema = json!({
            "$schema": "x",
            "type": "object",
            "properties": {
                "format": {"type": ["string", "null"], "format": "uri"},
                "n": {"type": ["integer", "null"], "format": "uint64", "minimum": 0},
                "either": {"type": ["string", "integer"]},
                "list": {"anyOf": [{"type": "array", "items": {"type": ["string", "null"]}}, {"type": "null"}]},
                "pick": {"enum": ["format", "null"], "default": {"format": 1}},
                "nothing": {"type": ["null"]}
            }
        });
        slim(schema.as_object_mut().unwrap());
        let props = &schema["properties"];
        assert_eq!(schema.get("$schema"), None);
        assert_eq!(props["format"], json!({"type": "string"}));
        assert_eq!(props["n"], json!({"type": "integer", "minimum": 0}));
        assert_eq!(props["either"]["type"], json!(["string", "integer"]));
        assert_eq!(props["list"]["anyOf"][0]["items"]["type"], "string");
        assert_eq!(props["pick"]["default"], json!({"format": 1}), "data kept");
        assert_eq!(
            props["nothing"],
            json!({"type": "null"}),
            "never an empty list"
        );
    }

    /// Each tool's arguments as a model writes them from the slim schema: the
    /// required ones alone, then every one, with the optional ones plain.
    #[test]
    fn every_tool_still_takes_a_call_written_from_its_slim_schema() {
        use super::super::{board::*, dead::*, review::*, structure::*, uses::*};
        fn takes<T: serde::de::DeserializeOwned>(args: Value) {
            serde_json::from_value::<T>(args.clone()).unwrap_or_else(|e| panic!("{args}: {e}"));
        }
        let at = json!({"repo": "/work/repo"});
        takes::<ListProjectsArgs>(json!({}));
        takes::<ListProjectsArgs>(at.clone());
        takes::<MapProjectArgs>(json!({"target": "app"}));
        takes::<MapProjectArgs>(json!({"target": "app", "budget_tokens": 900, "repo": "/r"}));
        takes::<MapFileArgs>(json!({"path": "src/a.rs", "repo": "/r"}));
        takes::<FindSymbolArgs>(json!({"name": "f"}));
        takes::<FindSymbolArgs>(json!({"name": "f", "target": "app", "repo": "/r"}));
        takes::<ReadSymbolArgs>(json!({"name": "A.f", "target": "app"}));
        takes::<SearchCodeArgs>(json!({"query": "q", "target": "app", "repo": "/r"}));
        takes::<ReviewDiffArgs>(json!({"ref": "origin/main"}));
        takes::<ReviewDiffArgs>(json!({"ref": "origin/main", "depth": 2}));
        takes::<FindUsesArgs>(json!({"name": "f"}));
        takes::<FindUsesArgs>(json!({"name": ["f", "A.g"], "depth": 3, "repo": "/r"}));
        takes::<DeadCodeArgs>(json!({"target": "app", "repo": "/r"}));
        takes::<NoteArgs>(json!({"text": "t"}));
        takes::<ClaimArgs>(json!({"files": ["a"]}));
        takes::<ClaimArgs>(json!({"files": ["a"], "why": "w", "minutes": 30}));
        takes::<ReleaseArgs>(json!({}));
        takes::<ReleaseArgs>(json!({"files": ["a"]}));
    }
}
