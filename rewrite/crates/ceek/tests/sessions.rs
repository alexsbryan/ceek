//! One dispatcher behind two adapters: MCP stdio and mock chat tool calls.
//! Tests cover handshake and negotiation, tool inventory, typed arguments,
//! structured refusals, cancellation, pinned references and normalized result
//! equality. No live chat model is involved.
use ceek::acquisition::Cancellation;
use ceek::api::{
    Capability, CitationInput, ExactSelector, Host, Operation, PROTOCOL_VERSION, Reply, Request,
};
use ceek::sessions::{
    ChatMessage, ChatToolCall, LATEST_MCP_PROTOCOL_VERSION, MCP_PROTOCOL_VERSIONS, Session,
    StructuredError,
};
use corpus_protocol::{Citation, CorpusRef, Query};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

fn write_json(path: &Path, value: &impl serde::Serialize) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn workspace() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path().to_path_buf();
    let recipe = cwd.join("recipe.json");
    write_json(
        &recipe,
        &json!({
            "corpus": "sessions-demo",
            "scope": "Synthetic session corpus",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "cost (?<value>£[0-9]+)",
                    "subject": "record"
                }
            ]
        }),
    );
    let source = cwd.join("records.jsonl");
    fs::write(
        &source,
        [
            json!({"id":"doc-a","content":"Record A cost £10. alpha tram.","url":"https://example.test/a","author":"Ada"}),
            json!({"id":"doc-b","content":"Record B cost £20. beta tram timetable.","url":"https://example.test/b","author":"Grace"}),
            json!({"id":"doc-c","content":"Record C cost £30. gamma tram.","url":"https://example.test/c","author":"Ada"}),
        ]
        .iter()
        .map(|value| serde_json::to_string(value).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
            + "\n",
    )
    .unwrap();
    let root = cwd.join("store");
    (temp, cwd, recipe, source, root)
}

fn writer(cwd: &Path) -> Host {
    Host::new(Capability::Writer).allowing(cwd)
}

fn reader(cwd: &Path) -> Host {
    Host::new(Capability::ReadOnly).allowing(cwd)
}

fn build(host: &Host, root: &Path, recipe: &Path, source: &Path) -> CorpusRef {
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: root.to_path_buf(),
                recipe: recipe.to_path_buf(),
                source: source.to_path_buf(),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap();
    let Reply::CorpusRef(at) = reply else {
        panic!("expected corpus ref");
    };
    at
}

fn ask(host: &Host, root: &Path) -> ceek::Receipt {
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Ask {
                root: root.to_path_buf(),
                field: "record.cost".into(),
                subject: None,
                value: None,
            },
        )
        .unwrap();
    let Reply::Receipt(receipt) = reply else {
        panic!("expected receipt");
    };
    receipt
}

fn structured_error(value: &Value) -> StructuredError {
    serde_json::from_value(value["error"].clone()).unwrap()
}

fn mcp_call(session: &mut Session, id: u64, name: &str, arguments: Value) -> Value {
    let response = session
        .handle_mcp(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .unwrap();
    assert!(response.get("error").is_none(), "{response:#}");
    response["result"].clone()
}

#[test]
fn mcp_handshake_negotiates_version_and_keeps_notifications_quiet() {
    let (temp, cwd, _recipe, _source, _root) = workspace();
    let _ = temp;
    let mut session = Session::new(reader(&cwd));

    for version in MCP_PROTOCOL_VERSIONS {
        let response = session
            .handle_mcp(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": version }
            }))
            .unwrap();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["protocolVersion"], version);
        assert_eq!(response["result"]["serverInfo"]["name"], "ceek");
        assert_eq!(
            response["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        let instructions = response["result"]["instructions"].as_str().unwrap();
        assert!(instructions.contains("read-only"), "{instructions}");
    }

    // An unknown revision is countered with the newest supported one.
    let response = session
        .handle_mcp(json!({
            "jsonrpc": "2.0",
            "id": "init",
            "method": "initialize",
            "params": { "protocolVersion": "2099-01-01" }
        }))
        .unwrap();
    assert_eq!(
        response["result"]["protocolVersion"],
        LATEST_MCP_PROTOCOL_VERSION
    );
    assert_eq!(response["id"], "init");

    // Notifications never receive a reply.
    assert!(
        session
            .handle_mcp(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .is_none()
    );
    let ping = session
        .handle_mcp(json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}))
        .unwrap();
    assert_eq!(ping["result"], json!({}));

    let missing = session
        .handle_mcp(json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}))
        .unwrap();
    assert_eq!(missing["error"]["code"], -32601);
}

#[test]
fn tool_inventory_is_explicit_about_role_capability_and_matches_both_adapters() {
    let read_only = Session::new(Host::new(Capability::ReadOnly));
    let mut writer = Session::new(Host::new(Capability::Writer));

    let reader_tools = read_only.tools();
    let writer_tools = writer.tools();
    assert!(reader_tools.len() < writer_tools.len());
    for op in [
        Operation::Build,
        Operation::Refresh,
        Operation::Rebuild,
        Operation::Install,
        Operation::Pack,
        Operation::Publish,
        Operation::Research,
        Operation::Correction,
        Operation::KeepQuery,
    ] {
        assert!(
            reader_tools.iter().all(|tool| tool.operation != op),
            "{op:?} listed for read-only host"
        );
        assert!(writer_tools.iter().any(|tool| tool.operation == op));
    }
    for name in [
        "capabilities",
        "ask",
        "read",
        "select",
        "groups",
        "progress",
        "verify",
    ] {
        assert!(reader_tools.iter().any(|tool| tool.name == name), "{name}");
    }

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for tool in &writer_tools {
        *seen.entry(tool.name.clone()).or_default() += 1;
        assert_eq!(tool.input_schema["type"], "object");
        assert_eq!(tool.input_schema["additionalProperties"], false);
    }
    assert!(seen.values().all(|count| *count == 1));
    for op in Capability::Writer.operations() {
        let name = serde_json::to_value(op)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        assert!(seen.contains_key(&name), "missing tool {name}");
    }

    // MCP tools/list and the OpenAI-style chat inventory are projections of
    // the same descriptors.
    let listed = writer
        .handle_mcp(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
        .unwrap();
    assert_eq!(listed["result"]["tools"], json!(writer.mcp_tools()));
    let chat = writer.chat_tools();
    assert_eq!(chat.len(), writer_tools.len());
    for (entry, tool) in chat.iter().zip(writer_tools.iter()) {
        assert_eq!(entry["type"], "function");
        assert_eq!(entry["function"]["name"], tool.name);
        assert_eq!(entry["function"]["description"], tool.description);
        assert_eq!(entry["function"]["parameters"], tool.input_schema);
    }
}

#[test]
fn mock_chat_transcript_and_mcp_chat_direct_results_normalize_equal() {
    let (temp, cwd, recipe, source, root) = workspace();
    let _ = temp;
    let host = writer(&cwd);
    let at = build(&host, &root, &recipe, &source);
    let receipt = ask(&host, &root);
    let cite: Citation = receipt
        .answer
        .rows
        .iter()
        .find(|row| row.cite.document == "doc-a")
        .unwrap()
        .cite
        .clone();
    let mut fields = BTreeMap::new();
    fields.insert("author".to_string(), "Ada".to_string());
    let requests: Vec<(&str, Value, Request)> = vec![
        ("capabilities", json!({}), Request::Capabilities),
        (
            "ask",
            json!({"root": root, "field": "record.cost"}),
            Request::Ask {
                root: root.clone(),
                field: "record.cost".into(),
                subject: None,
                value: None,
            },
        ),
        (
            "select",
            json!({"root": root, "fields": {"author": "Ada"}, "contains": "tram", "limit": 5}),
            Request::Select {
                root: root.clone(),
                fields: fields.clone(),
                contains: Some("tram".into()),
                limit: 5,
            },
        ),
        (
            "read",
            json!({"root": root, "citation": serde_json::to_value(&cite).unwrap()}),
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&cite)),
            },
        ),
    ];

    let mut mcp = Session::new(host.clone());
    let mut chat = Session::new(host.clone());
    for (index, (name, arguments, request)) in requests.iter().enumerate() {
        let direct =
            serde_json::to_value(host.dispatch(PROTOCOL_VERSION, request.clone()).unwrap())
                .unwrap();
        let mcp_result = mcp_call(&mut mcp, index as u64 + 1, name, arguments.clone());
        assert_eq!(mcp_result["isError"], false, "{name}: {mcp_result:#}");
        assert_eq!(mcp_result["structuredContent"], direct, "{name}");
        assert_eq!(
            serde_json::from_str::<Value>(mcp_result["content"][0]["text"].as_str().unwrap())
                .unwrap(),
            direct,
            "{name}"
        );

        let call = ChatToolCall::new(format!("call-{index}"), *name, arguments.clone());
        let chat_result = chat.chat_call(&call);
        assert!(!chat_result.is_error, "{name}: {chat_result:?}");
        assert_eq!(chat_result.structured, direct, "{name}");
        assert_eq!(
            serde_json::from_str::<Value>(&chat_result.content).unwrap(),
            direct,
            "{name}"
        );
    }

    // The pinned reference also reopens from a citation file path.
    let cite_path = cwd.join("cite.json");
    write_json(&cite_path, &cite);
    let direct = serde_json::to_value(
        host.dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::File(cite_path.clone()),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let via_file = chat_call_ok(
        &mut chat,
        "cite-file",
        "read",
        json!({"root": root, "citation": cite_path}),
    );
    assert_eq!(via_file, direct);
    assert_eq!(direct["quote"], "cost £10");
    assert_eq!(direct["facts"][0]["field"], "record.cost");

    // A tampered exact selector is refused, never resolved by digest alone.
    let mut tampered = serde_json::to_value(&cite).unwrap();
    tampered["quote_hash"] =
        json!("0000000000000000000000000000000000000000000000000000000000000000");
    let refusal = mcp_call(
        &mut mcp,
        99,
        "read",
        json!({"root": root, "citation": tampered}),
    );
    assert_eq!(refusal["isError"], true);
    let error = structured_error(&refusal["structuredContent"]);
    assert_eq!(error.code, "operation_failed");

    // A recorded assistant turn with two calls yields two tool messages.
    let transcript = vec![
        ChatMessage::System {
            content: "Answer from the tools.".into(),
        },
        ChatMessage::User {
            content: "What do the records cost?".into(),
        },
        ChatMessage::Assistant {
            content: None,
            tool_calls: vec![
                ChatToolCall::new(
                    "t1",
                    "select",
                    json!({"root": root, "fields": {"author": "Ada"}, "contains": "tram", "limit": 5}),
                ),
                ChatToolCall::new(
                    "t2",
                    "ask",
                    json!({"root": root, "field": "record.cost", "value": "£20"}),
                ),
            ],
        },
    ];
    let messages = chat.chat_transcript(&transcript);
    assert_eq!(messages.len(), 2);
    let ChatMessage::Tool {
        tool_call_id,
        content,
    } = &messages[0]
    else {
        panic!("expected tool message");
    };
    assert_eq!(tool_call_id, "t1");
    let selected: Value = serde_json::from_str(content).unwrap();
    assert_eq!(selected["at"], serde_json::to_value(&at).unwrap());
    assert_eq!(selected["total"], 2);
    assert_eq!(selected["ids"], json!(["doc-a", "doc-c"]));
    let ChatMessage::Tool {
        tool_call_id,
        content,
    } = &messages[1]
    else {
        panic!("expected tool message");
    };
    assert_eq!(tool_call_id, "t2");
    let answered: ceek::Receipt = serde_json::from_str(content).unwrap();
    assert_eq!(answered.answer.rows.len(), 3);
    assert!(
        answered
            .answer
            .rows
            .iter()
            .any(|row| row.fact.value == "£20")
    );
}

fn chat_call_ok(session: &mut Session, id: &str, name: &str, arguments: Value) -> Value {
    let result = session.chat_call(&ChatToolCall::new(id, name, arguments));
    assert!(!result.is_error, "{result:?}");
    result.structured
}

#[test]
fn read_only_role_denies_mutations_with_structured_refusals() {
    let (temp, cwd, _recipe, _source, root) = workspace();
    let _ = temp;
    let mut session = Session::new(reader(&cwd));
    let package = cwd.join("package");
    let reference = cwd.join("reference.json");

    let arguments = json!({
        "root": root,
        "directory": package,
        "reference": reference
    });
    let mcp = mcp_call(&mut session, 1, "install", arguments.clone());
    assert_eq!(mcp["isError"], true);
    let mcp_error = structured_error(&mcp["structuredContent"]);
    assert_eq!(mcp_error.code, "capability_denied");
    let detail = mcp_error.detail.clone().unwrap();
    assert_eq!(detail["operation"], "install");
    assert_eq!(detail["capability"], "read-only");

    let chat = session.chat_call(&ChatToolCall::new("call-1", "install", arguments));
    assert!(chat.is_error);
    assert_eq!(
        structured_error(&chat.structured),
        mcp_error,
        "both adapters must produce the same structured refusal"
    );
    assert!(!root.exists());
    assert!(!package.exists());

    // A writer is still bounded by its allowed roots.
    let outside = tempfile::tempdir().unwrap();
    let mut writer_session =
        Session::new(Host::new(Capability::Writer).allowing(cwd.join("allowed")));
    let denied = mcp_call(
        &mut writer_session,
        2,
        "progress",
        json!({"root": outside.path()}),
    );
    assert_eq!(denied["isError"], true);
    let error = structured_error(&denied["structuredContent"]);
    assert_eq!(error.code, "path_denied");
}

#[test]
fn absent_or_partial_exact_selectors_refuse_before_any_io() {
    let (temp, cwd, _recipe, _source, _root) = workspace();
    let _ = temp;
    let mut session = Session::new(reader(&cwd));
    let missing_root = cwd.join("does-not-exist");

    // No fields at all: the first exact field is named.
    let empty = mcp_call(
        &mut session,
        1,
        "read",
        json!({"root": missing_root, "citation": {}}),
    );
    assert_eq!(empty["isError"], true);
    let empty_error = structured_error(&empty["structuredContent"]);
    assert_eq!(empty_error.code, "missing_selector");
    assert_eq!(empty_error.detail.as_ref().unwrap()["field"], "at");

    // A partial selector names the first absent field rather than falling
    // back to a digest-only read against the nonexistent root.
    let partial = json!({
        "at": {"version": 1, "corpus": "sessions-demo", "revision": "r1"},
        "document": "doc-a",
        "record_hash": "abc",
        "start": 0,
        "end": 4
    });
    let refused = mcp_call(
        &mut session,
        2,
        "read",
        json!({"root": missing_root, "citation": partial}),
    );
    assert_eq!(refused["isError"], true);
    let partial_error = structured_error(&refused["structuredContent"]);
    assert_eq!(partial_error.code, "missing_selector");
    assert_eq!(
        partial_error.detail.as_ref().unwrap()["field"],
        "quote_hash"
    );

    let chat = session.chat_call(&ChatToolCall::new(
        "call-2",
        "read",
        json!({"root": missing_root, "citation": partial}),
    ));
    assert!(chat.is_error);
    assert_eq!(structured_error(&chat.structured), partial_error);

    // Omitting the citation argument is a typed-argument refusal, not a read.
    let absent = mcp_call(&mut session, 3, "read", json!({"root": missing_root}));
    assert_eq!(absent["isError"], true);
    assert_eq!(
        structured_error(&absent["structuredContent"]).code,
        "invalid_arguments"
    );
}

#[test]
fn cancellation_is_honored_before_dispatch_for_both_adapters() {
    let (temp, cwd, _recipe, _source, root) = workspace();
    let _ = temp;
    let mut session = Session::new(writer(&cwd));

    // MCP: a cancellation notification for an id cancels that queued call.
    assert!(
        session
            .handle_mcp(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": 9, "reason": "user stopped" }
            }))
            .is_none()
    );
    let cancelled = session
        .handle_mcp(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "build",
                "arguments": {
                    "root": root,
                    "recipe": cwd.join("recipe.json"),
                    "source": cwd.join("records.jsonl")
                }
            }
        }))
        .unwrap();
    assert_eq!(cancelled["error"]["code"], -32800);
    assert_eq!(cancelled["error"]["data"]["code"], "cancelled");
    assert!(!root.exists(), "cancelled build must not run");

    // The cancellation is consumed; the same id can be used again.
    let after = mcp_call(&mut session, 9, "capabilities", json!({}));
    assert_eq!(after["isError"], false);

    // Chat: cancelling a tool call id refuses that call without side effects.
    session.cancel("call-stop");
    let chat = session.chat_call(&ChatToolCall::new(
        "call-stop",
        "build",
        json!({
            "root": root,
            "recipe": cwd.join("recipe.json"),
            "source": cwd.join("records.jsonl")
        }),
    ));
    assert!(chat.is_error);
    let error = structured_error(&chat.structured);
    assert_eq!(error.code, "cancelled");
    assert_eq!(error.detail.as_ref().unwrap()["id"], "call-stop");
    assert!(!root.exists(), "cancelled chat build must not run");
}

#[test]
fn typed_arguments_and_protocol_failures_are_structured() {
    let (temp, cwd, _recipe, _source, _root) = workspace();
    let _ = temp;
    let mut session = Session::new(reader(&cwd));

    // Missing tool name and unknown tool are JSON-RPC errors.
    let no_name = session
        .handle_mcp(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {}
        }))
        .unwrap();
    assert_eq!(no_name["error"]["code"], -32602);
    let unknown_tool = session
        .handle_mcp(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "no-such-tool", "arguments": {} }
        }))
        .unwrap();
    assert_eq!(unknown_tool["error"]["code"], -32601);

    // Unknown argument name, wrong type and missing required field are tool
    // refusals with structured detail.
    let extra = mcp_call(
        &mut session,
        3,
        "ask",
        json!({"root": cwd, "field": "record.cost", "bogus": true}),
    );
    assert_eq!(extra["isError"], true);
    let error = structured_error(&extra["structuredContent"]);
    assert_eq!(error.code, "invalid_arguments");
    assert_eq!(error.detail.as_ref().unwrap()["argument"], "bogus");
    assert_eq!(error.detail.as_ref().unwrap()["reason"], "unknown");

    let wrong_type = mcp_call(
        &mut session,
        4,
        "select",
        json!({"root": cwd, "fields": {}, "limit": "five"}),
    );
    assert_eq!(wrong_type["isError"], true);
    let error = structured_error(&wrong_type["structuredContent"]);
    assert_eq!(error.code, "invalid_arguments");
    assert_eq!(error.detail.as_ref().unwrap()["argument"], "limit");

    let missing = mcp_call(&mut session, 5, "progress", json!({}));
    assert_eq!(missing["isError"], true);
    let error = structured_error(&missing["structuredContent"]);
    assert_eq!(error.code, "invalid_arguments");
    assert_eq!(error.detail.as_ref().unwrap()["argument"], "root");
    assert_eq!(error.detail.as_ref().unwrap()["reason"], "missing");

    let map_type = mcp_call(
        &mut session,
        6,
        "select",
        json!({"root": cwd, "fields": {"author": 4}, "limit": 1}),
    );
    assert_eq!(map_type["isError"], true);
    assert_eq!(
        structured_error(&map_type["structuredContent"]).code,
        "invalid_arguments"
    );

    // Chat arguments arrive as JSON text; malformed text is a refusal.
    let bad_json = ChatToolCall {
        id: "call-bad".into(),
        kind: "function".into(),
        function: ceek::sessions::ChatFunctionCall {
            name: "ask".into(),
            arguments: "{".into(),
        },
    };
    let result = session.chat_call(&bad_json);
    assert!(result.is_error);
    assert_eq!(
        structured_error(&result.structured).code,
        "invalid_arguments"
    );

    // Malformed lines and empty batches are protocol errors, not panics.
    let parse_error = session.handle_mcp_line("not json").unwrap();
    assert_eq!(parse_error["error"]["code"], -32700);
    assert_eq!(parse_error["id"], Value::Null);
    let empty_batch = session.handle_mcp(json!([])).unwrap();
    assert_eq!(empty_batch["error"]["code"], -32600);
    let quiet_batch = session.handle_mcp(json!([
        {"jsonrpc": "2.0", "method": "notifications/initialized"}
    ]));
    assert!(quiet_batch.is_none());
    let mixed_batch = session
        .handle_mcp(json!([
            {"jsonrpc": "2.0", "id": 10, "method": "ping"},
            {"jsonrpc": "2.0", "method": "notifications/initialized"}
        ]))
        .unwrap();
    assert_eq!(mixed_batch.as_array().unwrap().len(), 1);
    assert_eq!(mixed_batch[0]["result"], json!({}));
}

#[test]
fn merged_endpoint_tools_are_dispatched_through_both_adapters() {
    let (temp, cwd, recipe, source, root) = workspace();
    let _ = temp;
    let host = writer(&cwd);
    let at = build(&host, &root, &recipe, &source);
    let mut session = Session::new(host.clone());
    let mut chat = Session::new(host.clone());

    let requests: Vec<(&str, Value, Request)> = vec![
        (
            "survey",
            json!({
                "roots": [root],
                "pins": [at],
                "query": {"field": "record.cost"}
            }),
            Request::Survey {
                roots: vec![root.clone()],
                pins: vec![Some(at.clone())],
                query: Query::field("record.cost"),
            },
        ),
        (
            "map",
            json!({
                "root": root,
                "at": at,
                "group_by": "author"
            }),
            Request::Map {
                root: root.clone(),
                at: Some(at.clone()),
                since: None,
                group_by: Some("author".into()),
                time_by: None,
            },
        ),
        (
            "explore",
            json!({
                "root": root,
                "at": at,
                "by": "author",
                "limit": 10
            }),
            Request::Explore {
                root: root.clone(),
                at: Some(at.clone()),
                since: None,
                fields: BTreeMap::new(),
                contains: None,
                by: Some("author".into()),
                limit: 10,
            },
        ),
        (
            "claims",
            json!({"root": root, "at": at}),
            Request::Claims {
                root: root.clone(),
                at: Some(at.clone()),
                since: None,
            },
        ),
    ];

    for (index, (name, arguments, request)) in requests.iter().enumerate() {
        let direct =
            serde_json::to_value(host.dispatch(PROTOCOL_VERSION, request.clone()).unwrap())
                .unwrap();
        let mcp = mcp_call(&mut session, index as u64 + 1, name, arguments.clone());
        assert_eq!(mcp["isError"], false, "{name}: {mcp:#}");
        assert_eq!(mcp["structuredContent"], direct, "{name}");
        let chat_result = chat.chat_call(&ChatToolCall::new(
            format!("merged-{index}"),
            *name,
            arguments.clone(),
        ));
        assert!(!chat_result.is_error, "{name}: {chat_result:?}");
        assert_eq!(chat_result.structured, direct, "{name}");
    }

    // The path-bearing endpoints that need input files convert their typed
    // arguments before dispatch and fail in the operation, not in validation.
    let missing = cwd.join("missing.json");
    let pin_list = json!([at]);
    let missing_input_calls = [
        ("questions", json!({"root": root, "input": missing})),
        ("consult", json!({"root": root, "input": missing})),
        ("citation-chain", json!({"root": root, "input": missing})),
        ("challenge", json!({"root": root, "input": missing})),
        (
            "investigate",
            json!({
                "roots": [root],
                "pins": pin_list,
                "run": cwd.join("investigation-run"),
                "input": missing
            }),
        ),
        (
            "resume-investigation",
            json!({
                "roots": [root],
                "pins": pin_list,
                "run": cwd.join("investigation-run"),
                "input": missing
            }),
        ),
        (
            "render-investigation",
            json!({
                "roots": [root],
                "pins": pin_list,
                "run": cwd.join("investigation-run")
            }),
        ),
    ];
    for (index, (name, arguments)) in missing_input_calls.iter().enumerate() {
        let outcome = session.call(name, arguments.clone()).unwrap();
        assert!(outcome.is_error, "{name}: {outcome:?}");
        assert_eq!(
            outcome.error().unwrap().code,
            "operation_failed",
            "{name}: {outcome:?}"
        );
        let chat_result = chat.chat_call(&ChatToolCall::new(
            format!("missing-{index}"),
            *name,
            arguments.clone(),
        ));
        assert!(chat_result.is_error, "{name}: {chat_result:?}");
        assert_eq!(
            chat_result.error().unwrap().code,
            "operation_failed",
            "{name}"
        );
    }

    // Typed array arguments refuse wrong element types before dispatch.
    let bad_roots = session
        .call("survey", json!({"roots": "not-an-array"}))
        .unwrap();
    assert!(bad_roots.is_error);
    let error = bad_roots.error().unwrap();
    assert_eq!(error.code, "invalid_arguments");
    assert_eq!(error.detail.as_ref().unwrap()["argument"], "roots");

    let bad_pins = session
        .call(
            "survey",
            json!({
                "roots": [root],
                "pins": ["not-a-pin"],
                "query": {"field": "record.cost"}
            }),
        )
        .unwrap();
    assert!(bad_pins.is_error);
    let error = bad_pins.error().unwrap();
    assert_eq!(error.code, "invalid_arguments");
    assert_eq!(error.detail.as_ref().unwrap()["argument"], "pins");

    // An explicit cancellation handle refuses before dispatch with the same
    // structured code through the session boundary.
    let cancel = Cancellation::new();
    cancel.cancel();
    let refused = session
        .call_with_cancellation(
            "build",
            json!({"root": root, "recipe": recipe, "source": source}),
            Some(&cancel),
        )
        .unwrap();
    assert!(refused.is_error);
    assert_eq!(refused.error().unwrap().code, "cancelled");
}

#[test]
fn stdio_framing_writes_one_response_per_request_line() {
    let (temp, cwd, _recipe, _source, _root) = workspace();
    let _ = temp;
    let input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        String::new(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(),
        "not json".to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "capabilities", "arguments": {}}}).to_string(),
    ]
    .join("\n")
        + "\n";
    let mut output = Vec::new();
    ceek::sessions::serve_mcp_io(reader(&cwd), Cursor::new(input), &mut output).unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 4, "{replies:#?}");
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[1]["id"], 2);
    assert!(!replies[1]["result"]["tools"].as_array().unwrap().is_empty());
    assert_eq!(replies[2]["error"]["code"], -32700);
    assert_eq!(replies[3]["id"], 3);
    let caps: ceek::api::Capabilities =
        serde_json::from_value(replies[3]["result"]["structuredContent"].clone()).unwrap();
    assert_eq!(caps.capability, Capability::ReadOnly);
    assert!(caps.read_only);
    assert!(!caps.operations.contains(&Operation::Install));
}
