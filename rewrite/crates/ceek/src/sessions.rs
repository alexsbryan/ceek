//! Session adapters over the single host dispatcher.
//!
//! Both the MCP stdio server and the OpenAI-style chat tool adapter build the
//! same typed [`Request`] and send it through [`Host::dispatch`]. Discovery
//! comes from one tool descriptor table, filtered by the host's explicit
//! [`Capability`]; a read-only host never lists a mutating tool and refuses a
//! direct call with the same structured `capability_denied` error the CLI
//! sees. Arguments are validated against the descriptor before dispatch so a
//! missing field, unknown field or wrong type is a named refusal. Exact reads
//! keep their pinned selector requirement: the adapter never fills a missing
//! selector or falls back to a digest-only read.
//!
//! Cancellation is cooperative and synchronous: a cancelled request id is
//! recorded by `notifications/cancelled` (MCP) or [`Session::cancel`] (chat)
//! and refused before dispatch, so a cancelled mutation does not touch disk.
//! A call may also carry an explicit [`Cancellation`] handle, which the host
//! checks before execution and between committed investigation steps.

use crate::acquisition::Cancellation;
use crate::api::{Capability, Host, HostError, Operation, PROTOCOL_VERSION, Request};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    io::{self, BufRead, Write},
};

/// MCP protocol revisions this server speaks, newest first.
pub const MCP_PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// The newest MCP revision; also the counter-offer for an unknown request.
pub const LATEST_MCP_PROTOCOL_VERSION: &str = MCP_PROTOCOL_VERSIONS[0];

/// Server name reported in MCP `initialize`.
pub const SERVER_NAME: &str = "ceek";

/// Server version reported in MCP `initialize`.
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Negotiate an MCP revision: echo a supported request, else offer the newest.
pub fn negotiate_mcp_version(params: Option<&Value>) -> &'static str {
    params
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str)
        .and_then(|requested| {
            MCP_PROTOCOL_VERSIONS
                .iter()
                .find(|version| **version == requested)
                .copied()
        })
        .unwrap_or(LATEST_MCP_PROTOCOL_VERSION)
}

/// A typed, machine-readable refusal shared by both adapters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

impl StructuredError {
    fn new(code: impl Into<String>, message: impl Into<String>, detail: Option<Value>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail,
        }
    }
}

/// One operation exposed to clients, with the JSON schema of its arguments.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tool {
    pub name: String,
    pub operation: Operation,
    pub description: String,
    pub input_schema: Value,
}

/// The normalized outcome of one tool call. Both adapters project this same
/// value: MCP puts it in `structuredContent` and the chat adapter in the
/// tool message content as JSON text.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolOutcome {
    pub is_error: bool,
    pub structured: Value,
    pub text: String,
}

impl ToolOutcome {
    fn success(reply: Value) -> Self {
        let text = serde_json::to_string(&reply).unwrap_or_else(|_| "null".into());
        Self {
            is_error: false,
            structured: reply,
            text,
        }
    }

    fn refusal(error: StructuredError) -> Self {
        let structured = json!({ "error": error });
        let text = serde_json::to_string(&structured).unwrap_or_else(|_| "{}".into());
        Self {
            is_error: true,
            structured,
            text,
        }
    }

    /// The structured refusal, when this outcome failed.
    pub fn error(&self) -> Option<StructuredError> {
        if !self.is_error {
            return None;
        }
        serde_json::from_value(self.structured.get("error")?.clone()).ok()
    }

    /// The MCP `CallToolResult` projection.
    pub fn to_mcp_result(&self) -> Value {
        json!({
            "content": [ { "type": "text", "text": self.text } ],
            "structuredContent": self.structured,
            "isError": self.is_error,
        })
    }
}

/// An OpenAI-compatible tool call as a chat model emits it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatToolCall {
    pub id: String,
    #[serde(rename = "type", default = "default_tool_kind")]
    pub kind: String,
    pub function: ChatFunctionCall,
}

fn default_tool_kind() -> String {
    "function".into()
}

/// The function name and JSON-text arguments of a chat tool call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatFunctionCall {
    pub name: String,
    pub arguments: String,
}

impl ChatToolCall {
    /// Build a function call, encoding `arguments` as OpenAI's JSON text.
    pub fn new(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        let arguments = serde_json::to_string(&arguments).unwrap_or_else(|_| "null".into());
        Self {
            id: id.into(),
            kind: default_tool_kind(),
            function: ChatFunctionCall {
                name: name.into(),
                arguments,
            },
        }
    }
}

/// One message of a recorded chat transcript. Tests supply assistant tool
/// calls directly; no live model is called by this module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum ChatMessage {
    System {
        content: String,
    },
    User {
        content: String,
    },
    Assistant {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<ChatToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

/// The result of running one chat tool call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatToolResult {
    pub tool_call_id: String,
    pub name: String,
    pub is_error: bool,
    pub structured: Value,
    pub content: String,
}

impl ChatToolResult {
    /// The `role: "tool"` message to append to the transcript.
    pub fn message(&self) -> ChatMessage {
        ChatMessage::Tool {
            tool_call_id: self.tool_call_id.clone(),
            content: self.content.clone(),
        }
    }

    /// The structured refusal, when this call failed.
    pub fn error(&self) -> Option<StructuredError> {
        if !self.is_error {
            return None;
        }
        serde_json::from_value(self.structured.get("error")?.clone()).ok()
    }
}

/// A stateful session around one host: tool inventory, dispatch and
/// cooperative cancellation shared by MCP and chat.
#[derive(Clone, Debug)]
pub struct Session {
    host: Host,
    cancelled: BTreeSet<String>,
    completed: BTreeSet<String>,
}

impl Session {
    /// Create a session with the host's explicit capability and allowed roots.
    pub fn new(host: Host) -> Self {
        Self {
            host,
            cancelled: BTreeSet::new(),
            completed: BTreeSet::new(),
        }
    }

    /// The wrapped host.
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// The role capability this session carries.
    pub fn capability(&self) -> Capability {
        self.host.capability()
    }

    /// Tools this session exposes, filtered by its capability.
    pub fn tools(&self) -> Vec<Tool> {
        let capability = self.host.capability();
        tool_specs()
            .into_iter()
            .filter(|spec| capability.allows(spec.operation))
            .map(|spec| Tool {
                name: spec.name.into(),
                operation: spec.operation,
                description: spec.description.into(),
                input_schema: schema_for(&spec),
            })
            .collect()
    }

    /// MCP `tools/list` entries.
    pub fn mcp_tools(&self) -> Vec<Value> {
        self.tools()
            .into_iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                })
            })
            .collect()
    }

    /// OpenAI chat tool entries.
    pub fn chat_tools(&self) -> Vec<Value> {
        self.tools()
            .into_iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    }
                })
            })
            .collect()
    }

    /// Record a cancellation for a request or tool-call id. A cancelled id is
    /// consumed the next time it is presented and refused before dispatch.
    pub fn cancel(&mut self, id: impl AsRef<str>) {
        self.cancelled.insert(id.as_ref().to_string());
    }

    /// Whether an id is waiting to be refused as cancelled.
    pub fn is_cancelled(&self, id: &str) -> bool {
        self.cancelled.contains(id)
    }

    /// Run one named tool through the host dispatcher. `None` means no tool
    /// has that name; an operation refusal is `Some` with `is_error` set.
    pub fn call(&mut self, name: &str, arguments: Value) -> Option<ToolOutcome> {
        self.call_with_cancellation(name, arguments, None)
    }

    /// Run one named tool with an explicit cancellation handle, so a long
    /// investigation can be stopped between committed steps through the same
    /// typed dispatcher. A cancelled call is a structured `cancelled` refusal.
    pub fn call_with_cancellation(
        &mut self,
        name: &str,
        arguments: Value,
        cancellation: Option<&Cancellation>,
    ) -> Option<ToolOutcome> {
        let spec = tool_specs().into_iter().find(|spec| spec.name == name)?;
        let request = match prepare_arguments(&spec, arguments) {
            Ok(request) => request,
            Err(error) => return Some(ToolOutcome::refusal(error)),
        };
        let result = match cancellation {
            Some(cancellation) => {
                self.host
                    .dispatch_with_cancel(PROTOCOL_VERSION, request, cancellation)
            }
            None => self.host.dispatch(PROTOCOL_VERSION, request),
        };
        match result {
            Ok(reply) => match serde_json::to_value(&reply) {
                Ok(value) => Some(ToolOutcome::success(value)),
                Err(error) => Some(ToolOutcome::refusal(StructuredError::new(
                    "serialization_failed",
                    error.to_string(),
                    None,
                ))),
            },
            Err(error) => Some(ToolOutcome::refusal(structured_from_host(error))),
        }
    }

    /// Handle one MCP JSON-RPC message (single or batch). `None` means the
    /// message needed no reply (a notification or a notification-only batch).
    pub fn handle_mcp(&mut self, message: Value) -> Option<Value> {
        match message {
            Value::Array(items) => {
                if items.is_empty() {
                    return Some(rpc_error(Value::Null, -32600, "empty batch"));
                }
                let mut responses = Vec::new();
                for item in items {
                    if let Some(response) = self.handle_mcp_single(item) {
                        responses.push(response);
                    }
                }
                (!responses.is_empty()).then_some(Value::Array(responses))
            }
            single => self.handle_mcp_single(single),
        }
    }

    fn handle_mcp_single(&mut self, message: Value) -> Option<Value> {
        let Value::Object(object) = message else {
            return Some(rpc_error(Value::Null, -32600, "invalid request"));
        };
        let id = object.get("id").filter(|value| !value.is_null()).cloned();
        if object
            .get("jsonrpc")
            .is_some_and(|version| version.as_str() != Some("2.0"))
        {
            return Some(rpc_error(
                id.unwrap_or(Value::Null),
                -32600,
                "invalid request: jsonrpc must be 2.0",
            ));
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return Some(rpc_error(
                id.unwrap_or(Value::Null),
                -32600,
                "invalid request: missing method",
            ));
        };
        let params = object.get("params").cloned().unwrap_or(Value::Null);

        if method == "notifications/cancelled" {
            if let Some(request_id) = params.get("requestId") {
                let canonical = canonical_id(request_id);
                // A late cancellation for an already answered id is inert: it
                // must not linger and refuse a later request that reuses the id.
                if !self.completed.contains(&canonical) {
                    self.cancel(canonical);
                }
            }
            return id.map(|id| rpc_result(id, json!({})));
        }
        let Some(id) = id else {
            // Any other notification gets no reply by JSON-RPC 2.0.
            return None;
        };

        let canonical = canonical_id(&id);
        self.completed.remove(&canonical);
        if self.cancelled.remove(&canonical) {
            return Some(rpc_error_data(
                id,
                -32800,
                "request cancelled",
                json!({ "code": "cancelled", "id": canonical }),
            ));
        }

        let response = match method {
            "initialize" => Some(rpc_result(
                id,
                json!({
                    "protocolVersion": negotiate_mcp_version(Some(&params)),
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": SERVER_VERSION,
                    },
                    "instructions": format!(
                        "ceek {} host. Use the listed tools for typed local evidence operations; every call uses the same dispatcher as the CLI.",
                        capability_name(self.host.capability())
                    ),
                }),
            )),
            "ping" => Some(rpc_result(id, json!({}))),
            "tools/list" => Some(rpc_result(id, json!({ "tools": self.mcp_tools() }))),
            "tools/call" => {
                let Some(params) = params.as_object() else {
                    return Some(rpc_error(id, -32602, "invalid params: expected an object"));
                };
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(rpc_error(id, -32602, "invalid params: missing tool name"));
                };
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call(name, arguments) {
                    Some(outcome) => Some(rpc_result(id, outcome.to_mcp_result())),
                    None => Some(rpc_error(id, -32601, format!("tool not found: {name}"))),
                }
            }
            other => Some(rpc_error(id, -32601, format!("method not found: {other}"))),
        };
        self.completed.insert(canonical);
        response
    }

    /// Parse one MCP stdio line and handle it. Blank lines produce no reply;
    /// malformed JSON produces a parse-error response with a null id.
    pub fn handle_mcp_line(&mut self, line: &str) -> Option<Value> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(message) => self.handle_mcp(message),
            Err(error) => Some(rpc_error(
                Value::Null,
                -32700,
                format!("parse error: {error}"),
            )),
        }
    }

    /// Serve newline-delimited MCP JSON-RPC until the reader closes. Only
    /// responses are written; blank lines and notifications stay quiet.
    pub fn serve_mcp<R: BufRead, W: Write>(
        &mut self,
        mut reader: R,
        mut writer: W,
    ) -> io::Result<()> {
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            if let Some(response) = self.handle_mcp_line(&line) {
                serde_json::to_writer(&mut writer, &response)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Run one recorded chat tool call. Invalid JSON arguments, an unknown
    /// tool and a cancelled call id are structured refusals, never panics.
    pub fn chat_call(&mut self, call: &ChatToolCall) -> ChatToolResult {
        if self.cancelled.remove(&call.id) {
            let error = StructuredError::new(
                "cancelled",
                format!("request {} was cancelled", call.id),
                Some(json!({ "id": call.id })),
            );
            return chat_result(call, ToolOutcome::refusal(error));
        }
        let arguments = if call.function.arguments.trim().is_empty() {
            Ok(json!({}))
        } else {
            serde_json::from_str::<Value>(&call.function.arguments).map_err(|error| {
                invalid(
                    &call.function.name,
                    None,
                    "syntax",
                    format!("invalid JSON arguments: {error}"),
                )
            })
        };
        let outcome = match arguments {
            Ok(arguments) => match self.call(&call.function.name, arguments) {
                Some(outcome) => outcome,
                None => ToolOutcome::refusal(StructuredError::new(
                    "unknown_tool",
                    format!("tool not found: {}", call.function.name),
                    Some(json!({ "tool": call.function.name })),
                )),
            },
            Err(error) => ToolOutcome::refusal(error),
        };
        chat_result(call, outcome)
    }

    /// Execute every unanswered assistant tool call in a recorded transcript
    /// and return the tool messages in order. Already-answered call ids are
    /// skipped so replaying a longer transcript does not run a call twice.
    pub fn chat_transcript(&mut self, messages: &[ChatMessage]) -> Vec<ChatMessage> {
        let answered: BTreeSet<String> = messages
            .iter()
            .filter_map(|message| match message {
                ChatMessage::Tool { tool_call_id, .. } => Some(tool_call_id.clone()),
                _ => None,
            })
            .collect();
        let mut produced = Vec::new();
        for message in messages {
            if let ChatMessage::Assistant { tool_calls, .. } = message {
                for call in tool_calls {
                    if answered.contains(&call.id) {
                        continue;
                    }
                    produced.push(self.chat_call(call).message());
                }
            }
        }
        produced
    }
}

/// Tools exposed by a host, filtered by its capability.
pub fn tools(host: &Host) -> Vec<Tool> {
    Session::new(host.clone()).tools()
}

/// MCP `tools/list` entries for a host.
pub fn mcp_tools(host: &Host) -> Vec<Value> {
    Session::new(host.clone()).mcp_tools()
}

/// OpenAI chat tool entries for a host.
pub fn chat_tools(host: &Host) -> Vec<Value> {
    Session::new(host.clone()).chat_tools()
}

/// Serve MCP stdio over any reader and writer. Exported for the CLI owner.
pub fn serve_mcp_io<R: BufRead, W: Write>(host: Host, reader: R, writer: W) -> io::Result<()> {
    Session::new(host).serve_mcp(reader, writer)
}

/// Serve MCP newline-delimited JSON-RPC on this process's stdin/stdout.
pub fn serve_mcp_stdio(host: Host) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve_mcp_io(host, stdin.lock(), stdout.lock())
}

fn chat_result(call: &ChatToolCall, outcome: ToolOutcome) -> ChatToolResult {
    ChatToolResult {
        tool_call_id: call.id.clone(),
        name: call.function.name.clone(),
        is_error: outcome.is_error,
        structured: outcome.structured,
        content: outcome.text,
    }
}

fn capability_name(capability: Capability) -> String {
    match serde_json::to_value(capability) {
        Ok(Value::String(name)) => name,
        _ => "unknown".into(),
    }
}

fn canonical_id(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into() }
    })
}

fn rpc_error_data(id: Value, code: i32, message: impl Into<String>, data: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into(), "data": data }
    })
}

fn structured_from_host(error: HostError) -> StructuredError {
    match error {
        HostError::UnsupportedVersion {
            requested,
            supported,
        } => StructuredError::new(
            "unsupported_version",
            format!("unsupported host version {requested}; supported version is {supported}"),
            Some(json!({ "requested": requested, "supported": supported })),
        ),
        HostError::CapabilityDenied {
            capability,
            operation,
        } => StructuredError::new(
            "capability_denied",
            format!(
                "{} capability cannot perform {}",
                capability_name(capability),
                operation_name(operation)
            ),
            Some(json!({ "capability": capability, "operation": operation })),
        ),
        HostError::PathDenied { path } => StructuredError::new(
            "path_denied",
            format!("path {} is outside allowed roots", path.display()),
            Some(json!({ "path": path.to_string_lossy() })),
        ),
        HostError::MissingSelector(field) => StructuredError::new(
            "missing_selector",
            format!("missing exact selector: {field}"),
            Some(json!({ "field": field })),
        ),
        HostError::StalePin {
            side,
            expected,
            current,
        } => StructuredError::new(
            "stale_pin",
            format!(
                "stale {side} pin {}@{}; current is {}@{}",
                expected.corpus, expected.revision, current.corpus, current.revision
            ),
            Some(json!({ "side": side, "expected": expected, "current": current })),
        ),
        HostError::Cancelled => StructuredError::new("cancelled", "operation cancelled", None),
        HostError::Operation(error) => {
            let detail = error
                .downcast_ref::<corpus_protocol::Refusal>()
                .map(|refusal| {
                    let kind = match refusal {
                        corpus_protocol::Refusal::Unknown(_) => "unknown_field",
                        corpus_protocol::Refusal::Citation(_) => "citation",
                        corpus_protocol::Refusal::Snapshot => "snapshot",
                        corpus_protocol::Refusal::Invalid(_) => "invalid",
                    };
                    json!({ "kind": kind })
                });
            StructuredError::new("operation_failed", format!("{error:#}"), detail)
        }
    }
}

fn operation_name(operation: Operation) -> String {
    match serde_json::to_value(operation) {
        Ok(Value::String(name)) => name,
        _ => "unknown".into(),
    }
}

fn invalid(
    tool: &str,
    argument: Option<&str>,
    reason: &str,
    message: impl Into<String>,
) -> StructuredError {
    let mut detail = json!({ "tool": tool, "reason": reason });
    if let Some(argument) = argument {
        detail["argument"] = json!(argument);
    }
    StructuredError::new("invalid_arguments", message, Some(detail))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldKind {
    String,
    StringList,
    Bool,
    UInt,
    StringMap,
    Object,
    PinList,
    Citation,
    Grant,
}

#[derive(Clone, Debug)]
struct FieldSpec {
    name: &'static str,
    kind: FieldKind,
    required: bool,
    default: Option<Value>,
    description: &'static str,
}

fn required(name: &'static str, kind: FieldKind, description: &'static str) -> FieldSpec {
    FieldSpec {
        name,
        kind,
        required: true,
        default: None,
        description,
    }
}

fn optional(name: &'static str, kind: FieldKind, description: &'static str) -> FieldSpec {
    FieldSpec {
        name,
        kind,
        required: false,
        default: None,
        description,
    }
}

fn defaulted(
    name: &'static str,
    kind: FieldKind,
    default: Value,
    description: &'static str,
) -> FieldSpec {
    FieldSpec {
        name,
        kind,
        required: false,
        default: Some(default),
        description,
    }
}

#[derive(Clone, Debug)]
struct ToolSpec {
    name: &'static str,
    operation: Operation,
    description: &'static str,
    fields: Vec<FieldSpec>,
    fixed: Vec<(&'static str, Value)>,
}

fn spec(
    name: &'static str,
    operation: Operation,
    description: &'static str,
    fields: Vec<FieldSpec>,
) -> ToolSpec {
    ToolSpec {
        name,
        operation,
        description,
        fields,
        fixed: Vec::new(),
    }
}

fn build_fields() -> Vec<FieldSpec> {
    vec![
        required("root", FieldKind::String, "Corpus root directory."),
        required("recipe", FieldKind::String, "Recipe JSON path."),
        required(
            "source",
            FieldKind::String,
            "Markdown directory or prepared JSONL file.",
        ),
        optional(
            "metadata",
            FieldKind::String,
            "Optional metadata JSON path for Markdown sources.",
        ),
        defaulted(
            "refresh",
            FieldKind::Bool,
            json!(false),
            "Refresh the existing revision instead of building a new one.",
        ),
        optional(
            "reader_model",
            FieldKind::String,
            "Exact served local reader model id.",
        ),
        optional(
            "local_reader_port",
            FieldKind::UInt,
            "Loopback port of the declared local reader.",
        ),
    ]
}

fn tool_specs() -> Vec<ToolSpec> {
    vec![
        spec(
            "capabilities",
            Operation::Capabilities,
            "Report the host protocol version, role capability and available operations.",
            vec![],
        ),
        spec(
            "build",
            Operation::Build,
            "Build or refresh a corpus root from a recipe and local Markdown or JSONL sources.",
            build_fields(),
        ),
        {
            let mut refresh = spec(
                "refresh",
                Operation::Refresh,
                "Refresh a corpus root from changed local sources.",
                build_fields()
                    .into_iter()
                    .filter(|field| field.name != "refresh")
                    .collect(),
            );
            refresh.fixed.push(("refresh", json!(true)));
            refresh
        },
        spec(
            "rebuild",
            Operation::Rebuild,
            "Recreate the current index from its durable layers.",
            vec![required(
                "root",
                FieldKind::String,
                "Corpus root directory.",
            )],
        ),
        spec(
            "ask",
            Operation::Ask,
            "Ask a typed field query and return its pinned receipt.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("field", FieldKind::String, "Declared field name."),
                optional("subject", FieldKind::String, "Optional subject filter."),
                optional("value", FieldKind::String, "Optional exact value filter."),
            ],
        ),
        spec(
            "compare",
            Operation::Compare,
            "Compare a saved receipt with the current revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("receipt", FieldKind::String, "Saved receipt JSON path."),
            ],
        ),
        spec(
            "read",
            Operation::Read,
            "Reopen one exact pinned citation; all six selector fields are required.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required(
                    "citation",
                    FieldKind::Citation,
                    "Exact selector object or path to a citation JSON file.",
                ),
            ],
        ),
        spec(
            "check",
            Operation::Check,
            "Check a row's fact against its original reading.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("row", FieldKind::String, "Row JSON path."),
                defaulted(
                    "citation_only",
                    FieldKind::Bool,
                    json!(false),
                    "Reopen the citation without assessing support.",
                ),
            ],
        ),
        spec(
            "pack",
            Operation::Pack,
            "Write a new local package for the current revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("directory", FieldKind::String, "New package directory."),
            ],
        ),
        spec(
            "install",
            Operation::Install,
            "Install a package against an explicit trusted reference.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("directory", FieldKind::String, "Package directory."),
                required("reference", FieldKind::String, "Reference JSON path."),
            ],
        ),
        spec(
            "research",
            Operation::Research,
            "Run a typed local research plan, optionally pausing after one round.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("plan", FieldKind::String, "Plan JSON path."),
                required("run", FieldKind::String, "New run directory."),
                defaulted(
                    "step",
                    FieldKind::Bool,
                    json!(false),
                    "Pause after one committed round.",
                ),
            ],
        ),
        spec(
            "resume",
            Operation::Resume,
            "Resume a saved research run.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("run", FieldKind::String, "Run directory."),
                optional(
                    "plan",
                    FieldKind::String,
                    "Optional matching plan JSON path.",
                ),
            ],
        ),
        spec(
            "reuse",
            Operation::Reuse,
            "Build a new local corpus from a finished run's admitted originals.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("run", FieldKind::String, "Finished run directory."),
                required(
                    "destination",
                    FieldKind::String,
                    "New destination corpus root.",
                ),
            ],
        ),
        spec(
            "select",
            Operation::Select,
            "Select candidate document ids from the current pinned revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                defaulted(
                    "fields",
                    FieldKind::StringMap,
                    json!({}),
                    "Exact metadata matches as an object of strings.",
                ),
                optional(
                    "contains",
                    FieldKind::String,
                    "Case-sensitive literal required in the document text.",
                ),
                required(
                    "limit",
                    FieldKind::UInt,
                    "Maximum ordered ids returned after counting all matches.",
                ),
            ],
        ),
        spec(
            "verify-package",
            Operation::VerifyPackage,
            "Verify a package read-only against an explicit reference.",
            vec![
                required("package", FieldKind::String, "Package directory."),
                required("reference", FieldKind::String, "Reference JSON path."),
            ],
        ),
        spec(
            "verify-run",
            Operation::VerifyRun,
            "Verify a finished research report against a separate plan at its pin.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("report", FieldKind::String, "Report JSON path."),
                required("plan", FieldKind::String, "Plan JSON path."),
            ],
        ),
        spec(
            "groups",
            Operation::Groups,
            "Count metadata groups over every match in the current pinned revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                defaulted(
                    "fields",
                    FieldKind::StringMap,
                    json!({}),
                    "Exact metadata matches as an object of strings.",
                ),
                optional(
                    "contains",
                    FieldKind::String,
                    "Case-sensitive literal required in the document text.",
                ),
                required("by", FieldKind::String, "Metadata key to group by."),
                defaulted(
                    "offset",
                    FieldKind::UInt,
                    json!(0),
                    "Number of groups to skip in key order.",
                ),
                required("limit", FieldKind::UInt, "Maximum ordered groups returned."),
            ],
        ),
        spec(
            "render-verified",
            Operation::RenderVerified,
            "Render a finished, replay-verified report as Markdown at its pin.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("report", FieldKind::String, "Report JSON path."),
                required("plan", FieldKind::String, "Plan JSON path."),
            ],
        ),
        spec(
            "keep-query",
            Operation::KeepQuery,
            "Keep a named query in the correction journal at the current revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("journal", FieldKind::String, "Journal JSON path."),
                required("name", FieldKind::String, "Name of the kept query."),
                required("query", FieldKind::Object, "Typed query object."),
            ],
        ),
        spec(
            "update-journal",
            Operation::UpdateJournal,
            "Rerun kept queries and update the journal at the current revision.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("journal", FieldKind::String, "Journal JSON path."),
            ],
        ),
        spec(
            "inspect-archive",
            Operation::InspectArchive,
            "Inspect archived findings, verifying each receipt against its pin.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("journal", FieldKind::String, "Journal JSON path."),
            ],
        ),
        spec(
            "recipe-test",
            Operation::RecipeTest,
            "Dry-run a recipe over local sources without installing it.",
            vec![
                required("recipe", FieldKind::String, "Recipe JSON path."),
                required(
                    "source",
                    FieldKind::String,
                    "Markdown directory or JSONL file.",
                ),
            ],
        ),
        spec(
            "progress",
            Operation::Progress,
            "Report the current revision and document coverage progress.",
            vec![required(
                "root",
                FieldKind::String,
                "Corpus root directory.",
            )],
        ),
        spec(
            "search",
            Operation::Search,
            "Run a pinned word or meaning search from a request JSON file.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("input", FieldKind::String, "Search request JSON path."),
            ],
        ),
        spec(
            "rulings",
            Operation::Rulings,
            "Report recorded relation rulings, decisions, kinds and coverage.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
            ],
        ),
        spec(
            "join",
            Operation::Join,
            "Join documents from two pinned corpora on a shared field.",
            vec![
                required("left_root", FieldKind::String, "Left corpus root."),
                required("right_root", FieldKind::String, "Right corpus root."),
                optional("left_at", FieldKind::Object, "Optional left CorpusRef pin."),
                optional(
                    "right_at",
                    FieldKind::Object,
                    "Optional right CorpusRef pin.",
                ),
                required("left_field", FieldKind::String, "Left join field."),
                required("right_field", FieldKind::String, "Right join field."),
                defaulted(
                    "offset",
                    FieldKind::UInt,
                    json!(0),
                    "Number of pairs to skip.",
                ),
                required("limit", FieldKind::UInt, "Maximum pairs returned."),
            ],
        ),
        spec(
            "align",
            Operation::Align,
            "Align two pinned corpora from an explicit alignment request.",
            vec![
                required("left_root", FieldKind::String, "Left corpus root."),
                required("right_root", FieldKind::String, "Right corpus root."),
                optional("left_at", FieldKind::Object, "Optional left CorpusRef pin."),
                optional(
                    "right_at",
                    FieldKind::Object,
                    "Optional right CorpusRef pin.",
                ),
                required("input", FieldKind::String, "Alignment input JSON path."),
            ],
        ),
        spec(
            "publish",
            Operation::Publish,
            "Publish a portable package under a named license and custody grant.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("directory", FieldKind::String, "New package directory."),
                required("license", FieldKind::String, "Named license."),
                required(
                    "grant",
                    FieldKind::Grant,
                    "Custody grant: Public or Personal.",
                ),
                optional(
                    "embeddings",
                    FieldKind::String,
                    "Optional embeddings JSON path.",
                ),
            ],
        ),
        spec(
            "verify",
            Operation::Verify,
            "Assess statements against pinned witnesses.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Statements JSON path."),
            ],
        ),
        spec(
            "prove",
            Operation::Prove,
            "Check one holder, speaker or relation ruling.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Ruling query JSON path."),
            ],
        ),
        spec(
            "falsify",
            Operation::Falsify,
            "Derive falsification records for statements without mutating evidence.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Statements JSON path."),
            ],
        ),
        spec(
            "correction",
            Operation::Correction,
            "Record a correction in the atomic correction journal.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("journal", FieldKind::String, "Journal JSON path."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Correction input JSON path."),
            ],
        ),
        spec(
            "corrections",
            Operation::Corrections,
            "Read correction history from the journal.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("journal", FieldKind::String, "Journal JSON path."),
            ],
        ),
        spec(
            "questions",
            Operation::Questions,
            "Plan bounded searches and name rejected targets from a typed question input.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Question input JSON path."),
            ],
        ),
        spec(
            "survey",
            Operation::Survey,
            "Survey explicitly pinned corpora and retain per-corpus failures.",
            vec![
                required(
                    "roots",
                    FieldKind::StringList,
                    "Corpus root directories, aligned with pins.",
                ),
                defaulted(
                    "pins",
                    FieldKind::PinList,
                    json!([]),
                    "CorpusRef pins aligned with roots, with null for an unpinned entry.",
                ),
                required("query", FieldKind::Object, "Typed query to run per corpus."),
            ],
        ),
        spec(
            "investigate",
            Operation::Investigate,
            "Start a local investigation with recorded model and judge inputs.",
            vec![
                required("roots", FieldKind::StringList, "Corpus root directories."),
                defaulted(
                    "pins",
                    FieldKind::PinList,
                    json!([]),
                    "CorpusRef pins aligned with roots, with null for an unpinned entry.",
                ),
                required("run", FieldKind::String, "New run directory."),
                required("input", FieldKind::String, "Investigation start JSON path."),
                defaulted(
                    "step",
                    FieldKind::Bool,
                    json!(false),
                    "Pause after one committed step.",
                ),
            ],
        ),
        spec(
            "resume-investigation",
            Operation::ResumeInvestigation,
            "Resume a saved local investigation from its checkpoint.",
            vec![
                required("roots", FieldKind::StringList, "Corpus root directories."),
                defaulted(
                    "pins",
                    FieldKind::PinList,
                    json!([]),
                    "CorpusRef pins aligned with roots, with null for an unpinned entry.",
                ),
                required("run", FieldKind::String, "Run directory."),
                required(
                    "input",
                    FieldKind::String,
                    "Investigation resume JSON path.",
                ),
                defaulted(
                    "step",
                    FieldKind::Bool,
                    json!(false),
                    "Pause after one committed step.",
                ),
            ],
        ),
        spec(
            "consult",
            Operation::Consult,
            "Consult grounded passages for a stretch of text and name coverage.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Consult input JSON path."),
            ],
        ),
        spec(
            "citation-chain",
            Operation::CitationChain,
            "Walk a bounded citation chain from one exact pinned citation.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required(
                    "input",
                    FieldKind::String,
                    "Citation chain input JSON path.",
                ),
            ],
        ),
        spec(
            "challenge",
            Operation::Challenge,
            "Challenge a typed claim against witnesses and name supporting and contradicting evidence.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                required("input", FieldKind::String, "Challenge input JSON path."),
            ],
        ),
        spec(
            "render-investigation",
            Operation::RenderInvestigation,
            "Render a finished investigation report after verification.",
            vec![
                required("roots", FieldKind::StringList, "Corpus root directories."),
                defaulted(
                    "pins",
                    FieldKind::PinList,
                    json!([]),
                    "CorpusRef pins aligned with roots, with null for an unpinned entry.",
                ),
                required("run", FieldKind::String, "Run directory."),
            ],
        ),
        spec(
            "map",
            Operation::Map,
            "Project pinned documents and groups with stable ids and an optional revision delta.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                optional(
                    "since",
                    FieldKind::Object,
                    "Optional earlier CorpusRef for a revision delta.",
                ),
                optional(
                    "group_by",
                    FieldKind::String,
                    "Optional metadata key used to group documents.",
                ),
                optional(
                    "time_by",
                    FieldKind::String,
                    "Optional metadata key used to order documents by time.",
                ),
            ],
        ),
        spec(
            "explore",
            Operation::Explore,
            "Explore matching pinned documents, fields and groups with stable ids and a revision delta.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                optional(
                    "since",
                    FieldKind::Object,
                    "Optional earlier CorpusRef for a revision delta.",
                ),
                defaulted(
                    "fields",
                    FieldKind::StringMap,
                    json!({}),
                    "Exact metadata matches as an object of strings.",
                ),
                optional(
                    "contains",
                    FieldKind::String,
                    "Case-sensitive literal required in the document text.",
                ),
                optional(
                    "by",
                    FieldKind::String,
                    "Optional metadata key used to group documents.",
                ),
                required("limit", FieldKind::UInt, "Maximum ordered groups returned."),
            ],
        ),
        spec(
            "claims",
            Operation::Claims,
            "Project pinned claims with stable ids and an optional revision delta.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                optional("at", FieldKind::Object, "Optional pinned CorpusRef."),
                optional(
                    "since",
                    FieldKind::Object,
                    "Optional earlier CorpusRef for a revision delta.",
                ),
            ],
        ),
        spec(
            "describe",
            Operation::Describe,
            "Describe a root's corpus, scope, current pin, held revisions and named absent media.",
            vec![required(
                "root",
                FieldKind::String,
                "Corpus root directory.",
            )],
        ),
        spec(
            "open-document",
            Operation::OpenDocument,
            "Open one exact pinned document by at, document and record_hash, refusing a mismatched hash.",
            vec![
                required("root", FieldKind::String, "Corpus root directory."),
                required("at", FieldKind::Object, "Exact pinned CorpusRef."),
                required("document", FieldKind::String, "Exact document id."),
                required(
                    "record_hash",
                    FieldKind::String,
                    "Exact held record hash; a mismatch is refused.",
                ),
            ],
        ),
    ]
}

fn schema_for_kind(kind: FieldKind) -> Value {
    match kind {
        FieldKind::String => json!({ "type": "string" }),
        FieldKind::StringList => json!({ "type": "array", "items": { "type": "string" } }),
        FieldKind::Bool => json!({ "type": "boolean" }),
        FieldKind::UInt => json!({ "type": "integer", "minimum": 0 }),
        FieldKind::StringMap => {
            json!({ "type": "object", "additionalProperties": { "type": "string" } })
        }
        FieldKind::Object => json!({ "type": "object" }),
        FieldKind::PinList => json!({
            "type": "array",
            "items": {
                "anyOf": [
                    {
                        "type": "object",
                        "properties": {
                            "version": { "type": "integer", "minimum": 0 },
                            "corpus": { "type": "string" },
                            "revision": { "type": "string" }
                        },
                        "required": ["version", "corpus", "revision"],
                        "additionalProperties": false
                    },
                    { "type": "null" }
                ]
            }
        }),
        FieldKind::Grant => json!({ "type": "string", "enum": ["Public", "Personal"] }),
        FieldKind::Citation => json!({
            "type": ["object", "string"],
            "properties": {
                "at": {
                    "type": "object",
                    "properties": {
                        "version": { "type": "integer", "minimum": 0 },
                        "corpus": { "type": "string" },
                        "revision": { "type": "string" }
                    },
                    "required": ["version", "corpus", "revision"],
                    "additionalProperties": false
                },
                "document": { "type": "string" },
                "record_hash": { "type": "string" },
                "start": { "type": "integer", "minimum": 0 },
                "end": { "type": "integer", "minimum": 0 },
                "quote_hash": { "type": "string" }
            },
            "additionalProperties": false
        }),
    }
}

fn schema_for(spec: &ToolSpec) -> Value {
    let mut properties = Map::new();
    let mut required_fields = Vec::new();
    for field in &spec.fields {
        let mut schema = schema_for_kind(field.kind);
        if let Value::Object(map) = &mut schema {
            map.insert("description".into(), json!(field.description));
        }
        properties.insert(field.name.into(), schema);
        if field.required {
            required_fields.push(Value::String(field.name.into()));
        }
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required_fields,
        "additionalProperties": false,
    })
}

fn prepare_arguments(spec: &ToolSpec, arguments: Value) -> Result<Request, StructuredError> {
    let mut map = match arguments {
        Value::Null => Map::new(),
        Value::Object(map) => map,
        _ => {
            return Err(invalid(
                spec.name,
                None,
                "type",
                "arguments must be an object",
            ));
        }
    };
    for key in map.keys() {
        if !spec.fields.iter().any(|field| field.name == key) {
            return Err(invalid(
                spec.name,
                Some(key),
                "unknown",
                format!("unknown argument `{key}` for {}", spec.name),
            ));
        }
    }
    for field in &spec.fields {
        let value = map.get(field.name).filter(|value| !value.is_null());
        match value {
            None if field.required => {
                return Err(invalid(
                    spec.name,
                    Some(field.name),
                    "missing",
                    format!(
                        "missing required argument `{}` for {}",
                        field.name, spec.name
                    ),
                ));
            }
            None => {}
            Some(value) => {
                if let Err(expected) = validate_kind(field.kind, value) {
                    return Err(invalid(
                        spec.name,
                        Some(field.name),
                        "type",
                        format!(
                            "argument `{}` for {} must be {expected}",
                            field.name, spec.name
                        ),
                    ));
                }
            }
        }
    }
    map.retain(|_, value| !value.is_null());
    for field in &spec.fields {
        if !map.contains_key(field.name)
            && let Some(default) = &field.default
        {
            map.insert(field.name.into(), default.clone());
        }
    }
    for (key, value) in &spec.fixed {
        map.insert((*key).into(), value.clone());
    }
    let tag = if spec.name == "refresh" {
        "build".to_string()
    } else {
        spec.name.replace('-', "_")
    };
    map.insert("operation".into(), Value::String(tag));
    serde_json::from_value::<Request>(Value::Object(map)).map_err(|error| {
        invalid(
            spec.name,
            None,
            "invalid",
            format!("invalid arguments for {}: {error}", spec.name),
        )
    })
}

fn validate_kind(kind: FieldKind, value: &Value) -> Result<(), &'static str> {
    match kind {
        FieldKind::String | FieldKind::Grant => value.is_string().then_some(()).ok_or("a string"),
        FieldKind::StringList => {
            let list = value.as_array().ok_or("an array of strings")?;
            if list.iter().all(Value::is_string) {
                Ok(())
            } else {
                Err("an array of strings")
            }
        }
        FieldKind::Bool => value.is_boolean().then_some(()).ok_or("a boolean"),
        FieldKind::UInt => value.as_u64().map(|_| ()).ok_or("a non-negative integer"),
        FieldKind::StringMap => {
            let map = value
                .as_object()
                .ok_or("an object mapping strings to strings")?;
            if map.values().all(Value::is_string) {
                Ok(())
            } else {
                Err("an object mapping strings to strings")
            }
        }
        FieldKind::Object => value.is_object().then_some(()).ok_or("an object"),
        FieldKind::PinList => {
            let list = value
                .as_array()
                .ok_or("an array of pinned CorpusRef objects or nulls")?;
            if list.iter().all(|item| item.is_null() || item.is_object()) {
                Ok(())
            } else {
                Err("an array of pinned CorpusRef objects or nulls")
            }
        }
        FieldKind::Citation => {
            if value.is_string() {
                return Ok(());
            }
            let Some(object) = value.as_object() else {
                return Err("an exact selector object or a citation file path string");
            };
            for (key, entry) in object {
                match key.as_str() {
                    "at" if !entry.is_object() && !entry.is_null() => {
                        return Err("an object for `at`");
                    }
                    "document" | "record_hash" | "quote_hash"
                        if !entry.is_string() && !entry.is_null() =>
                    {
                        return Err("a string selector field");
                    }
                    "start" | "end" if entry.as_u64().is_none() && !entry.is_null() => {
                        return Err("a non-negative integer selector field");
                    }
                    // Unknown nested fields are left for serde to name.
                    _ => {}
                }
            }
            Ok(())
        }
    }
}
