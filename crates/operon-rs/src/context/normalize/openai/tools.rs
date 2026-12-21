//! OpenAI Chat Completions tool schema serialization with optional strict-mode normalization.

use serde_json::{Map, Value, json};

use crate::context::normalize::strip_schema_keywords;
use crate::context::types::LoadedTool;
use crate::providers::ProviderCapabilities;

const STRICT_STRIP_KEYWORDS: &[&str] = &[
    "$schema",
    "default",
    "minItems",
    "maxItems",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
];

/// Serializes `tools` into OpenAI `{"type":"function","function":...}` definitions,
/// stripping unsupported JSON Schema keywords specified by `caps`.
///
/// When `caps.supports_strict_tools` is `true`, transforms compatible schemas to satisfy
/// OpenAI Structured Outputs (`"strict": true`, `"additionalProperties": false`, every
/// property required, optional properties widened to nullable).
#[must_use]
pub fn build_openai_tools(tools: &[LoadedTool], caps: &ProviderCapabilities) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            let clean_schema =
                strip_schema_keywords(&tool.input_schema, caps.strip_schema_keywords);
            if caps.supports_strict_tools
                && let Some(strict_schema) = to_openai_strict_schema(&clean_schema)
            {
                return json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "strict": true,
                        "parameters": strict_schema,
                    }
                });
            }
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": clean_schema,
                }
            })
        })
        .collect()
}

/// Converts a standard JSON Schema into OpenAI strict-mode form.
///
/// Returns `None` if the schema contains constructs OpenAI strict mode rejects (such as
/// `oneOf`, free-form objects without `properties`, or `additionalProperties: true`),
/// allowing the caller to fall back cleanly to non-strict decoding for that tool.
#[must_use]
pub fn to_openai_strict_schema(schema: &Value) -> Option<Value> {
    let stripped = strip_schema_keywords(schema, STRICT_STRIP_KEYWORDS);
    transform_strict_node(&stripped)
}

fn transform_strict_node(node: &Value) -> Option<Value> {
    let obj = node.as_object()?;
    if obj.contains_key("oneOf") {
        return None;
    }

    if let Some(ap) = obj.get("additionalProperties")
        && ap != &Value::Bool(false)
    {
        return None;
    }

    let mut next = Map::with_capacity(obj.len() + 2);
    let orig_required: Vec<String> = obj
        .get("required")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let is_object =
        obj.get("type").and_then(Value::as_str) == Some("object") || obj.contains_key("properties");

    if is_object {
        let props = obj.get("properties")?.as_object()?;
        let mut next_props = Map::with_capacity(props.len());
        let mut all_required = Vec::with_capacity(props.len());

        for (k, v) in props {
            let mut prop_schema = transform_strict_node(v)?;
            if !orig_required.iter().any(|r| r == k) {
                make_nullable(&mut prop_schema);
            }
            next_props.insert(k.clone(), prop_schema);
            all_required.push(Value::String(k.clone()));
        }

        for (k, v) in obj {
            if k == "properties" || k == "required" || k == "additionalProperties" {
                continue;
            }
            next.insert(k.clone(), v.clone());
        }
        next.insert("type".to_string(), Value::String("object".to_string()));
        next.insert("properties".to_string(), Value::Object(next_props));
        next.insert("required".to_string(), Value::Array(all_required));
        next.insert("additionalProperties".to_string(), Value::Bool(false));
        return Some(Value::Object(next));
    }

    for (k, v) in obj {
        if k == "items" {
            next.insert(k.clone(), transform_strict_node(v)?);
        } else if k == "anyOf" {
            let arr = v.as_array()?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(transform_strict_node(item)?);
            }
            next.insert(k.clone(), Value::Array(out));
        } else {
            next.insert(k.clone(), v.clone());
        }
    }

    Some(Value::Object(next))
}

fn make_nullable(schema: &mut Value) {
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    if let Some(ty) = obj.get("type").cloned() {
        match ty {
            Value::String(s) if s != "null" => {
                obj.insert(
                    "type".to_string(),
                    Value::Array(vec![Value::String(s), Value::String("null".to_string())]),
                );
            }
            Value::Array(mut arr) if !arr.iter().any(|v| v.as_str() == Some("null")) => {
                arr.push(Value::String("null".to_string()));
                obj.insert("type".to_string(), Value::Array(arr));
            }
            _ => {}
        }
    }
    if let Some(Value::Array(enum_vals)) = obj.get_mut("enum")
        && !enum_vals.iter().any(Value::is_null)
    {
        enum_vals.push(Value::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::PermissionPolicyDecision;
    use crate::providers::Provider;
    use crate::tools::fs::read_file;

    #[test]
    fn emits_strict_mode_only_for_openai_and_normalizes_optional_fields() {
        let tool = LoadedTool {
            name: "read_file".into(),
            source: "builtin".into(),
            permission: PermissionPolicyDecision::Allow,
            description: read_file::args::tool_description().into(),
            input_schema: read_file::args::tool_input_schema(),
        };

        let oai_caps = ProviderCapabilities::for_provider(Provider::OpenAi, None, false);
        let built_oai = build_openai_tools(std::slice::from_ref(&tool), &oai_caps);
        let func = &built_oai[0]["function"];
        assert_eq!(func["strict"], true);
        let params = &func["parameters"];
        assert_eq!(params["additionalProperties"], false);
        assert_eq!(params["properties"]["path"]["type"], "string");
        assert_eq!(
            params["properties"]["start_line"]["type"],
            json!(["integer", "null"])
        );
        assert!(params["properties"]["start_line"].get("minimum").is_none());
        let req = params["required"].as_array().unwrap();
        assert_eq!(req.len(), 3);

        // Non-OpenAI compatible provider omits `strict: true` and keeps original schema bounds.
        let groq_caps = ProviderCapabilities::for_provider(Provider::Groq, None, false);
        let built_groq = build_openai_tools(&[tool], &groq_caps);
        assert!(built_groq[0]["function"].get("strict").is_none());
        assert!(
            built_groq[0]["function"]["parameters"]["properties"]["start_line"]
                .get("minimum")
                .is_some()
        );
    }

    #[test]
    fn falls_back_gracefully_for_free_form_objects_and_one_of() {
        let free_form = json!({ "type": "object" });
        assert!(to_openai_strict_schema(&free_form).is_none());

        let with_one_of = json!({
            "type": "object",
            "properties": {
                "x": { "oneOf": [{ "type": "string" }, { "type": "integer" }] }
            }
        });
        assert!(to_openai_strict_schema(&with_one_of).is_none());
    }

    #[test]
    fn all_memory_tool_schemas_compile_to_openai_strict_mode() {
        use crate::tools::memory::{
            memory_delete, memory_edit, memory_list, memory_read, memory_search, memory_write,
        };

        let schemas = [
            ("memory_list", memory_list::args::tool_input_schema()),
            ("memory_read", memory_read::args::tool_input_schema()),
            ("memory_search", memory_search::args::tool_input_schema()),
            ("memory_write", memory_write::args::tool_input_schema()),
            ("memory_edit", memory_edit::args::tool_input_schema()),
            ("memory_delete", memory_delete::args::tool_input_schema()),
        ];

        for (name, schema) in schemas {
            let strict = to_openai_strict_schema(&schema).unwrap_or_else(|| {
                panic!("{name} schema must be compatible with OpenAI strict mode")
            });
            assert_eq!(strict["additionalProperties"], false, "{name}");
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let run_cmd_schema = crate::tools::shell::run_command::args::tool_input_schema();
            let strict = to_openai_strict_schema(&run_cmd_schema)
                .expect("run_command schema must be compatible with OpenAI strict mode");
            assert_eq!(strict["additionalProperties"], false);
            assert_eq!(
                strict["properties"]["cwd"]["type"],
                json!(["string", "null"])
            );
        }
    }
}
