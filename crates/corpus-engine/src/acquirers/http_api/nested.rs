// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[[acquire.nested]]`: the rest of a record's nested GraphQL connection,
//! asked for page by page (operator Addition, 2026-11-07, third batch;
//! docs/OPEN_LAYERS.md §10.1). GitHub returns at most 100 of an issue's
//! comments in the query that lists the issue; 11 llama.cpp issues have more
//! (the longest 210). For each record whose connection says
//! `pageInfo.hasNextPage`, the acquirer posts `body` to the request's URL,
//! `{record}` the record's `key` as JSON and `{after}` the connection's
//! `endCursor`, adds the answer's `nodes` to the record's and takes its
//! `pageInfo`, until `hasNextPage` is false. An answer with no connection at
//! `response` stops the pull, naming its keys.

use serde_json::Value;

use crate::error::{Error, Result};

/// Whether `connection` (`{pageInfo: {hasNextPage, endCursor}, nodes}`) says
/// there is more, and the cursor to ask for it with, as JSON.
pub(super) fn wants_more(connection: &Value) -> Option<String> {
    let info = connection.get("pageInfo")?;
    if info.get("hasNextPage").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    info.get("endCursor")
        .and_then(Value::as_str)
        .map(|c| Value::String(c.to_string()).to_string())
}

/// The connection an answer carries at `path`, or the refusal naming the
/// answer's keys (a GraphQL `errors` answer has no `data`).
pub(super) fn answered_connection(body: &Value, path: &str) -> Result<Value> {
    use jsonpath_rust::JsonPath;
    let jp = JsonPath::try_from(path)
        .map_err(|e| Error::Recipe(format!("invalid nested.response JSONPath `{path}`: {e}")))?;
    let found = match jp.find(body) {
        Value::Array(mut hits) if !hits.is_empty() => hits.swap_remove(0),
        _ => Value::Null,
    };
    if found.get("nodes").and_then(Value::as_array).is_none() {
        let keys = match body {
            Value::Object(m) => m.keys().cloned().collect::<Vec<_>>().join(", "),
            _ => "not an object".into(),
        };
        let errors = body
            .get("errors")
            .map(|e| {
                format!(
                    "; its errors: {}",
                    e.to_string().chars().take(300).collect::<String>()
                )
            })
            .unwrap_or_default();
        return Err(Error::Recipe(format!(
            "http_api: nested: the answer has no connection with nodes at `{path}` (its keys: \
             {keys}{errors}); a record without the rest of its list is not complete, so the \
             pull stops here"
        )));
    }
    Ok(found)
}

/// Add `more`'s nodes to `connection`'s and take its `pageInfo`.
pub(super) fn extend(connection: &mut Value, more: &Value) {
    let new_nodes: Vec<Value> = more
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(Value::Array(nodes)) = connection.get_mut("nodes") {
        nodes.extend(new_nodes);
    }
    if let (Some(slot), Some(info)) = (connection.get_mut("pageInfo"), more.get("pageInfo")) {
        *slot = info.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_connection_with_more_names_its_cursor_and_extends() {
        let mut c = json!({"pageInfo": {"hasNextPage": true, "endCursor": "k2"}, "nodes": [1, 2]});
        assert_eq!(wants_more(&c).as_deref(), Some("\"k2\""));
        extend(
            &mut c,
            &json!({"pageInfo": {"hasNextPage": false, "endCursor": "k3"}, "nodes": [3]}),
        );
        assert_eq!(c["nodes"], json!([1, 2, 3]));
        assert_eq!(wants_more(&c), None);
        let err = answered_connection(&json!({"errors": [{"type": "RATE_LIMITED"}]}), "$.data.x")
            .unwrap_err()
            .to_string();
        assert!(err.contains("RATE_LIMITED"), "{err}");
    }
}
