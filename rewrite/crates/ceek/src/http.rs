//! Loopback-only HTTP adapter over the typed host boundary.
//!
//! The adapter maps a small, named set of application routes onto
//! [`Host::dispatch`] requests and renders typed [`Reply`] values as JSON. It
//! never exposes arbitrary path or request execution: every route has a fixed
//! method and path, request bodies are bounded, and static page assets come
//! only from an explicit embedded or allowlisted [`Assets`] table. A request
//! must carry a loopback `Host` header; a supplied `Origin` must also be a
//! loopback `http` origin. A non-loopback bind address is refused before a
//! socket is created.
//!
//! The adapter is transport-thin on purpose. The integration owner supplies
//! the page assets and composes it with the release binary; tests use
//! in-process [`handle`] calls and, for the wire itself, a private ephemeral
//! loopback listener.
//!
//! # Routes
//!
//! [`API_ROUTES`] is the complete list. `GET` routes take only the named query
//! parameters:
//!
//! - `GET /v1/capabilities` returns the host capability manifest.
//! - `GET /v1/corpus/progress?root=DIR` returns the pinned progress.
//! - `GET /v1/corpus/corrections?root=DIR&journal=FILE` returns the verified
//!   correction journal.
//!
//! `POST` routes require `Content-Type: application/json`, reject unknown
//! fields, and take the named paths in JSON strings:
//!
//! - `POST /v1/recipe/test` `{recipe, source}`
//! - `POST /v1/corpus/install` `{root, directory, reference}`
//! - `POST /v1/corpus/search` `{root, input}`
//! - `POST /v1/corpus/select` `{root, fields?, contains?, limit}`
//! - `POST /v1/corpus/groups` `{root, fields?, contains?, by, offset?, limit}`
//! - `POST /v1/corpus/ask` `{root, field, subject?, value?}`
//! - `POST /v1/corpus/read` `{root, citation}` where `citation` is an exact
//!   selector object or a JSON citation file path
//! - `POST /v1/corpus/align` `{left_root, right_root, left_at?, right_at?, input}`
//! - `POST /v1/corpus/verify`, `/prove`, `/falsify` `{root, at?, input}`
//! - `POST /v1/corpus/correction` `{root, journal, at?, input}`
//! - `POST /v1/corpus/questions` `{root, at?, input}`
//! - `POST /v1/corpus/survey` `{roots, pins?, query}`
//! - `POST /v1/corpus/investigate` and `/resume-investigation`
//!   `{roots, pins?, run, input, step?}`
//! - `POST /v1/corpus/consult`, `/citation-chain`, `/challenge`
//!   `{root, at?, input}`
//! - `POST /v1/corpus/render-investigation` `{roots, pins?, run}`
//! - `POST /v1/corpus/map` `{root, at?, since?, group_by?, time_by?}`
//! - `POST /v1/corpus/explore`
//!   `{root, at?, since?, fields?, contains?, by?, limit}`
//! - `POST /v1/corpus/claims` `{root, at?, since?}`
//!
//! Every route may carry `x-ceek-version` to negotiate a host version; an
//! absent header uses [`PROTOCOL_VERSION`]. A wrong version, denied
//! capability, denied path, missing exact selector, stale pin and operation
//! refusal keep their typed host error fields in the JSON error body.

#![forbid(unsafe_code)]

use ceek::api::{
    Capability, CitationInput, Host, HostError, Operation, PROTOCOL_VERSION, Reply, Request,
};
use corpus_protocol::{CorpusRef, Query};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    thread::{self, JoinHandle},
    time::Duration,
};

/// Default maximum request body accepted by the adapter.
pub const DEFAULT_MAX_BODY: usize = 8 * 1024 * 1024;
/// Default maximum request header block accepted by the adapter.
pub const DEFAULT_MAX_HEADER: usize = 64 * 1024;
/// Default timeout for reading one request and writing one response.
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Every named API route the adapter serves, as `(method, path)`.
pub const API_ROUTES: &[(&str, &str)] = &[
    ("GET", "/v1/capabilities"),
    ("GET", "/v1/corpus/progress"),
    ("GET", "/v1/corpus/corrections"),
    ("GET", "/v1/corpus/describe"),
    ("POST", "/v1/recipe/test"),
    ("POST", "/v1/corpus/build"),
    ("POST", "/v1/corpus/refresh"),
    ("POST", "/v1/corpus/rebuild"),
    ("POST", "/v1/corpus/install"),
    ("POST", "/v1/corpus/pack"),
    ("POST", "/v1/corpus/publish"),
    ("POST", "/v1/corpus/compare"),
    ("POST", "/v1/corpus/check"),
    ("POST", "/v1/corpus/ask"),
    ("POST", "/v1/corpus/read"),
    ("POST", "/v1/corpus/select"),
    ("POST", "/v1/corpus/groups"),
    ("POST", "/v1/corpus/search"),
    ("POST", "/v1/corpus/rulings"),
    ("POST", "/v1/corpus/join"),
    ("POST", "/v1/corpus/align"),
    ("POST", "/v1/corpus/verify"),
    ("POST", "/v1/corpus/prove"),
    ("POST", "/v1/corpus/falsify"),
    ("POST", "/v1/corpus/correction"),
    ("POST", "/v1/corpus/keep-query"),
    ("POST", "/v1/corpus/update-journal"),
    ("POST", "/v1/corpus/inspect-archive"),
    ("POST", "/v1/corpus/verify-package"),
    ("POST", "/v1/corpus/verify-run"),
    ("POST", "/v1/corpus/render-verified"),
    ("POST", "/v1/corpus/research"),
    ("POST", "/v1/corpus/resume"),
    ("POST", "/v1/corpus/reuse"),
    ("POST", "/v1/corpus/questions"),
    ("POST", "/v1/corpus/survey"),
    ("POST", "/v1/corpus/investigate"),
    ("POST", "/v1/corpus/resume-investigation"),
    ("POST", "/v1/corpus/consult"),
    ("POST", "/v1/corpus/citation-chain"),
    ("POST", "/v1/corpus/challenge"),
    ("POST", "/v1/corpus/render-investigation"),
    ("POST", "/v1/corpus/map"),
    ("POST", "/v1/corpus/explore"),
    ("POST", "/v1/corpus/claims"),
    ("POST", "/v1/corpus/open-document"),
];

/// Bounds for one HTTP exchange. Mutable state is per server instance.
#[derive(Clone, Debug)]
pub struct Limits {
    pub max_body: usize,
    pub max_header: usize,
    pub read_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_body: DEFAULT_MAX_BODY,
            max_header: DEFAULT_MAX_HEADER,
            read_timeout: DEFAULT_READ_TIMEOUT,
        }
    }
}

/// One embedded or allowlisted static asset served at an exact path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub content_type: String,
    pub body: Vec<u8>,
}

/// An explicit asset table. There is no filesystem fallback and no path
/// normalization beyond exact lookup, so only registered paths are served.
#[derive(Clone, Debug, Default)]
pub struct Assets {
    entries: BTreeMap<String, Asset>,
}

impl Assets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allow one exact path. The path must start with `/`.
    pub fn allow(
        &mut self,
        path: impl Into<String>,
        content_type: impl Into<String>,
        body: impl Into<Vec<u8>>,
    ) -> &mut Self {
        let path = path.into();
        debug_assert!(path.starts_with('/'), "asset path must start with /");
        self.entries.insert(
            path,
            Asset {
                content_type: content_type.into(),
                body: body.into(),
            },
        );
        self
    }

    /// Builder form of [`Assets::allow`].
    pub fn allowing(
        mut self,
        path: impl Into<String>,
        content_type: impl Into<String>,
        body: impl Into<Vec<u8>>,
    ) -> Self {
        self.allow(path, content_type, body);
        self
    }

    /// Look up one exact asset path.
    pub fn get(&self, path: &str) -> Option<&Asset> {
        self.entries.get(path)
    }
}

/// Server configuration: body and header bounds plus explicit assets.
#[derive(Clone, Debug, Default)]
pub struct ServerOptions {
    pub limits: Limits,
    pub assets: Assets,
}

/// A shared cancellation flag, reusing the host acquisition handle so the
/// adapter can pass the same flag through [`Host::dispatch_with_cancel`].
/// Cancelling refuses new in-process work, cancels a dispatched operation and
/// stops a running [`LoopbackServer`] accept loop promptly.
pub use ceek::acquisition::Cancellation;

/// A parsed HTTP request, also usable directly for in-process doubles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    /// Header lookup with lowercase names.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// A typed HTTP response. Errors carry the same structured detail as the
/// host boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// A JSON response with status 200.
    pub fn json<T: Serialize>(status: u16, value: &T) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| {
            br#"{"error":{"kind":"internal","message":"response serialization failed"}}"#.to_vec()
        });
        Self {
            status,
            content_type: "application/json".into(),
            body,
        }
    }
}

/// Structured error detail rendered in `{"error": {...}}`.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorDetail {
    pub kind: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability: Option<Capability>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<Operation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<CorpusRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<CorpusRef>,
}

impl ErrorDetail {
    fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            capability: None,
            operation: None,
            selector: None,
            side: None,
            detail: None,
            path: None,
            expected: None,
            current: None,
        }
    }
}

#[derive(Serialize)]
struct ErrorReply {
    error: ErrorDetail,
}

fn error_response(status: u16, detail: ErrorDetail) -> HttpResponse {
    HttpResponse::json(status, &ErrorReply { error: detail })
}

fn host_error_response(error: HostError) -> HttpResponse {
    let message = error.to_string();
    match error {
        HostError::UnsupportedVersion { .. } => {
            error_response(400, ErrorDetail::new("unsupported_version", message))
        }
        HostError::CapabilityDenied {
            capability,
            operation,
        } => {
            let mut detail = ErrorDetail::new("capability_denied", message);
            detail.capability = Some(capability);
            detail.operation = Some(operation);
            error_response(403, detail)
        }
        HostError::PathDenied { path } => {
            let mut detail = ErrorDetail::new("path_denied", message);
            detail.path = Some(path.to_string_lossy().into_owned());
            error_response(403, detail)
        }
        HostError::MissingSelector(field) => {
            let mut detail = ErrorDetail::new("missing_selector", message);
            detail.selector = Some(field);
            error_response(400, detail)
        }
        HostError::StalePin {
            side,
            expected,
            current,
        } => {
            let mut detail = ErrorDetail::new("stale_pin", message);
            detail.side = Some(side);
            detail.expected = Some(*expected);
            detail.current = Some(*current);
            error_response(409, detail)
        }
        HostError::Cancelled => error_response(503, ErrorDetail::new("cancelled", message)),
        HostError::Operation(error) => {
            let mut detail = ErrorDetail::new("operation", message);
            detail.detail = error
                .downcast_ref::<corpus_protocol::Refusal>()
                .map(|refusal| {
                    let kind = match refusal {
                        corpus_protocol::Refusal::Unknown(_) => "unknown_field",
                        corpus_protocol::Refusal::Citation(_) => "citation",
                        corpus_protocol::Refusal::Snapshot => "snapshot",
                        corpus_protocol::Refusal::Invalid(_) => "invalid",
                    };
                    serde_json::json!({ "kind": kind })
                });
            error_response(422, detail)
        }
    }
}

fn reply_response(reply: Reply) -> HttpResponse {
    match reply {
        Reply::Text(text) => HttpResponse {
            status: 200,
            content_type: "text/plain; charset=utf-8".into(),
            body: text.into_bytes(),
        },
        other => HttpResponse::json(200, &other),
    }
}

fn is_loopback_authority(authority: &str) -> bool {
    let authority = authority.trim();
    if authority.is_empty()
        || authority.bytes().any(|byte| {
            matches!(byte, b'/' | b'\\' | b'@' | b'?' | b'#' | 0)
                || byte.is_ascii_control()
                || byte == b' '
        })
    {
        return false;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let Some((host, after)) = rest.split_once(']') else {
            return false;
        };
        let port = match after {
            "" => None,
            value if value.starts_with(':') => Some(&value[1..]),
            _ => return false,
        };
        (host, port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            Some(_) => return false,
            None => (authority, None),
        }
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.len() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        }
    }
}

fn is_loopback_origin(origin: &str) -> bool {
    let origin = origin.trim();
    let rest = if origin.len() >= 7 && origin[..7].eq_ignore_ascii_case("http://") {
        &origin[7..]
    } else {
        return false;
    };
    is_loopback_authority(rest)
}

/// Handle one parsed request in process. This is the same path the loopback
/// listener uses, without opening a socket.
pub fn handle(
    host: &Host,
    request: &HttpRequest,
    options: &ServerOptions,
    cancel: &Cancellation,
) -> HttpResponse {
    if cancel.is_cancelled() {
        return error_response(503, ErrorDetail::new("cancelled", "request cancelled"));
    }
    let Some(host_header) = request.header("host") else {
        return error_response(400, ErrorDetail::new("missing_host", "missing Host header"));
    };
    if !is_loopback_authority(host_header) {
        return error_response(
            403,
            ErrorDetail::new("host_denied", format!("non-loopback Host: {host_header}")),
        );
    }
    if let Some(origin) = request.header("origin")
        && !is_loopback_origin(origin)
    {
        return error_response(
            403,
            ErrorDetail::new("origin_denied", format!("non-loopback Origin: {origin}")),
        );
    }
    if request.path.is_empty()
        || !request.path.starts_with('/')
        || request.path.contains("..")
        || request.path.contains('\\')
        || request.path.contains('\0')
    {
        return error_response(
            400,
            ErrorDetail::new("bad_path", format!("invalid path: {}", request.path)),
        );
    }
    let version = match request.header("x-ceek-version") {
        None => PROTOCOL_VERSION,
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(version) => version,
            Err(_) => {
                return error_response(
                    400,
                    ErrorDetail::new("bad_version", format!("invalid x-ceek-version: {raw}")),
                );
            }
        },
    };

    if request.method == "GET"
        && let Some(asset) = options.assets.get(&request.path)
    {
        return HttpResponse {
            status: 200,
            content_type: asset.content_type.clone(),
            body: asset.body.clone(),
        };
    }
    if request.method != "GET" && options.assets.get(&request.path).is_some() {
        return method_not_allowed(&request.method, &request.path);
    }

    let api_request = match route_api(request) {
        Ok(request) => request,
        Err(response) => return response,
    };
    match host.dispatch_with_cancel(version, api_request, cancel) {
        Ok(reply) => reply_response(reply),
        Err(error) => host_error_response(error),
    }
}

fn method_not_allowed(method: &str, path: &str) -> HttpResponse {
    error_response(
        405,
        ErrorDetail::new(
            "method_not_allowed",
            format!("method {method} is not allowed for {path}"),
        ),
    )
}

fn not_found(path: &str) -> HttpResponse {
    error_response(
        404,
        ErrorDetail::new("not_found", format!("unknown path: {path}")),
    )
}

fn is_api_path(path: &str) -> bool {
    API_ROUTES.iter().any(|(_, route)| *route == path)
}

fn route_api(request: &HttpRequest) -> Result<Request, HttpResponse> {
    let method = request.method.as_str();
    let path = request.path.as_str();
    match (method, path) {
        ("GET", "/v1/capabilities") => Ok(Request::Capabilities),
        ("GET", "/v1/corpus/progress") => {
            let query = query_values(request, &["root"])?;
            Ok(Request::Progress {
                root: PathBuf::from(&query["root"]),
            })
        }
        ("GET", "/v1/corpus/corrections") => {
            let query = query_values(request, &["root", "journal"])?;
            Ok(Request::Corrections {
                root: PathBuf::from(&query["root"]),
                journal: PathBuf::from(&query["journal"]),
            })
        }
        ("GET", "/v1/corpus/describe") => {
            let query = query_values(request, &["root"])?;
            Ok(Request::Describe {
                root: PathBuf::from(&query["root"]),
            })
        }
        ("POST", "/v1/recipe/test") => {
            let body: RecipeTestBody = parse_json(request)?;
            Ok(Request::RecipeTest {
                recipe: body.recipe,
                source: body.source,
            })
        }
        ("POST", "/v1/corpus/install") => {
            let body: InstallBody = parse_json(request)?;
            Ok(Request::Install {
                root: body.root,
                directory: body.directory,
                reference: body.reference,
            })
        }
        ("POST", "/v1/corpus/search") => {
            let body: SearchBody = parse_json(request)?;
            Ok(Request::Search {
                root: body.root,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/select") => {
            let body: SelectBody = parse_json(request)?;
            Ok(Request::Select {
                root: body.root,
                fields: body.fields,
                contains: body.contains,
                limit: body.limit,
            })
        }
        ("POST", "/v1/corpus/groups") => {
            let body: GroupsBody = parse_json(request)?;
            Ok(Request::Groups {
                root: body.root,
                fields: body.fields,
                contains: body.contains,
                by: body.by,
                offset: body.offset,
                limit: body.limit,
            })
        }
        ("POST", "/v1/corpus/ask") => {
            let body: AskBody = parse_json(request)?;
            Ok(Request::Ask {
                root: body.root,
                field: body.field,
                subject: body.subject,
                value: body.value,
            })
        }
        ("POST", "/v1/corpus/read") => {
            let body: ReadBody = parse_json(request)?;
            Ok(Request::Read {
                root: body.root,
                citation: body.citation,
            })
        }
        ("POST", "/v1/corpus/align") => {
            let body: AlignBody = parse_json(request)?;
            Ok(Request::Align {
                left_root: body.left_root,
                right_root: body.right_root,
                left_at: body.left_at,
                right_at: body.right_at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/verify") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Verify {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/prove") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Prove {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/falsify") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Falsify {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/correction") => {
            let body: CorrectionBody = parse_json(request)?;
            Ok(Request::Correction {
                root: body.root,
                journal: body.journal,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/questions") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Questions {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/survey") => {
            let body: SurveyBody = parse_json(request)?;
            Ok(Request::Survey {
                roots: body.roots,
                pins: body.pins,
                query: body.query,
            })
        }
        ("POST", "/v1/corpus/investigate") => {
            let body: InvestigationBody = parse_json(request)?;
            Ok(Request::Investigate {
                roots: body.roots,
                pins: body.pins,
                run: body.run,
                input: body.input,
                step: body.step,
            })
        }
        ("POST", "/v1/corpus/resume-investigation") => {
            let body: InvestigationBody = parse_json(request)?;
            Ok(Request::ResumeInvestigation {
                roots: body.roots,
                pins: body.pins,
                run: body.run,
                input: body.input,
                step: body.step,
            })
        }
        ("POST", "/v1/corpus/consult") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Consult {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/citation-chain") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::CitationChain {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/challenge") => {
            let body: AtInputBody = parse_json(request)?;
            Ok(Request::Challenge {
                root: body.root,
                at: body.at,
                input: body.input,
            })
        }
        ("POST", "/v1/corpus/render-investigation") => {
            let body: RenderInvestigationBody = parse_json(request)?;
            Ok(Request::RenderInvestigation {
                roots: body.roots,
                pins: body.pins,
                run: body.run,
            })
        }
        ("POST", "/v1/corpus/map") => {
            let body: MapBody = parse_json(request)?;
            Ok(Request::Map {
                root: body.root,
                at: body.at,
                since: body.since,
                group_by: body.group_by,
                time_by: body.time_by,
            })
        }
        ("POST", "/v1/corpus/explore") => {
            let body: ExploreBody = parse_json(request)?;
            Ok(Request::Explore {
                root: body.root,
                at: body.at,
                since: body.since,
                fields: body.fields,
                contains: body.contains,
                by: body.by,
                limit: body.limit,
            })
        }
        ("POST", "/v1/corpus/claims") => {
            let body: ClaimsBody = parse_json(request)?;
            Ok(Request::Claims {
                root: body.root,
                at: body.at,
                since: body.since,
            })
        }
        ("POST", "/v1/corpus/build") => {
            let body: BuildBody = parse_json(request)?;
            Ok(Request::Build {
                root: body.root,
                recipe: body.recipe,
                source: body.source,
                metadata: body.metadata,
                refresh: body.refresh,
                reader_model: body.reader_model,
                local_reader_port: body.local_reader_port,
            })
        }
        ("POST", "/v1/corpus/refresh") => {
            let body: RefreshBody = parse_json(request)?;
            Ok(Request::Build {
                root: body.root,
                recipe: body.recipe,
                source: body.source,
                metadata: body.metadata,
                refresh: true,
                reader_model: body.reader_model,
                local_reader_port: body.local_reader_port,
            })
        }
        ("POST", "/v1/corpus/rebuild") => {
            let body: RootBody = parse_json(request)?;
            Ok(Request::Rebuild { root: body.root })
        }
        ("POST", "/v1/corpus/pack") => {
            let body: PackBody = parse_json(request)?;
            Ok(Request::Pack {
                root: body.root,
                directory: body.directory,
            })
        }
        ("POST", "/v1/corpus/publish") => {
            let body: PublishBody = parse_json(request)?;
            Ok(Request::Publish {
                root: body.root,
                at: body.at,
                directory: body.directory,
                license: body.license,
                grant: body.grant,
                embeddings: body.embeddings,
            })
        }
        ("POST", "/v1/corpus/compare") => {
            let body: CompareBody = parse_json(request)?;
            Ok(Request::Compare {
                root: body.root,
                receipt: body.receipt,
            })
        }
        ("POST", "/v1/corpus/check") => {
            let body: CheckBody = parse_json(request)?;
            Ok(Request::Check {
                root: body.root,
                row: body.row,
                citation_only: body.citation_only,
            })
        }
        ("POST", "/v1/corpus/rulings") => {
            let body: RulingsBody = parse_json(request)?;
            Ok(Request::Rulings {
                root: body.root,
                at: body.at,
            })
        }
        ("POST", "/v1/corpus/join") => {
            let body: JoinBody = parse_json(request)?;
            Ok(Request::Join {
                left_root: body.left_root,
                right_root: body.right_root,
                left_at: body.left_at,
                right_at: body.right_at,
                left_field: body.left_field,
                right_field: body.right_field,
                offset: body.offset,
                limit: body.limit,
            })
        }
        ("POST", "/v1/corpus/keep-query") => {
            let body: KeepQueryBody = parse_json(request)?;
            Ok(Request::KeepQuery {
                root: body.root,
                journal: body.journal,
                name: body.name,
                query: body.query,
            })
        }
        ("POST", "/v1/corpus/update-journal") => {
            let body: JournalBody = parse_json(request)?;
            Ok(Request::UpdateJournal {
                root: body.root,
                journal: body.journal,
            })
        }
        ("POST", "/v1/corpus/inspect-archive") => {
            let body: JournalBody = parse_json(request)?;
            Ok(Request::InspectArchive {
                root: body.root,
                journal: body.journal,
            })
        }
        ("POST", "/v1/corpus/verify-package") => {
            let body: VerifyPackageBody = parse_json(request)?;
            Ok(Request::VerifyPackage {
                package: body.package,
                reference: body.reference,
            })
        }
        ("POST", "/v1/corpus/verify-run") => {
            let body: ReportPlanBody = parse_json(request)?;
            Ok(Request::VerifyRun {
                root: body.root,
                report: body.report,
                plan: body.plan,
            })
        }
        ("POST", "/v1/corpus/render-verified") => {
            let body: ReportPlanBody = parse_json(request)?;
            Ok(Request::RenderVerified {
                root: body.root,
                report: body.report,
                plan: body.plan,
            })
        }
        ("POST", "/v1/corpus/research") => {
            let body: ResearchBody = parse_json(request)?;
            Ok(Request::Research {
                root: body.root,
                plan: body.plan,
                run: body.run,
                step: body.step,
            })
        }
        ("POST", "/v1/corpus/resume") => {
            let body: ResumeBody = parse_json(request)?;
            Ok(Request::Resume {
                root: body.root,
                run: body.run,
                plan: body.plan,
            })
        }
        ("POST", "/v1/corpus/reuse") => {
            let body: ReuseBody = parse_json(request)?;
            Ok(Request::Reuse {
                root: body.root,
                run: body.run,
                destination: body.destination,
            })
        }
        ("POST", "/v1/corpus/open-document") => {
            let body: OpenDocumentBody = parse_json(request)?;
            Ok(Request::OpenDocument {
                root: body.root,
                at: body.at,
                document: body.document,
                record_hash: body.record_hash,
            })
        }
        _ if is_api_path(path) => Err(method_not_allowed(method, path)),
        _ => Err(not_found(path)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeTestBody {
    recipe: PathBuf,
    source: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstallBody {
    root: PathBuf,
    directory: PathBuf,
    reference: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    root: PathBuf,
    input: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectBody {
    root: PathBuf,
    #[serde(default)]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    contains: Option<String>,
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupsBody {
    root: PathBuf,
    #[serde(default)]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    contains: Option<String>,
    by: String,
    #[serde(default)]
    offset: usize,
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskBody {
    root: PathBuf,
    field: String,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadBody {
    root: PathBuf,
    citation: CitationInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlignBody {
    left_root: PathBuf,
    right_root: PathBuf,
    #[serde(default)]
    left_at: Option<CorpusRef>,
    #[serde(default)]
    right_at: Option<CorpusRef>,
    input: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AtInputBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    input: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionBody {
    root: PathBuf,
    journal: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    input: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurveyBody {
    roots: Vec<PathBuf>,
    #[serde(default)]
    pins: Vec<Option<CorpusRef>>,
    query: Query,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvestigationBody {
    roots: Vec<PathBuf>,
    #[serde(default)]
    pins: Vec<Option<CorpusRef>>,
    run: PathBuf,
    input: PathBuf,
    #[serde(default)]
    step: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenderInvestigationBody {
    roots: Vec<PathBuf>,
    #[serde(default)]
    pins: Vec<Option<CorpusRef>>,
    run: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    #[serde(default)]
    since: Option<CorpusRef>,
    #[serde(default)]
    group_by: Option<String>,
    #[serde(default)]
    time_by: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExploreBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    #[serde(default)]
    since: Option<CorpusRef>,
    #[serde(default)]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    contains: Option<String>,
    #[serde(default)]
    by: Option<String>,
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimsBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    #[serde(default)]
    since: Option<CorpusRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildBody {
    root: PathBuf,
    recipe: PathBuf,
    source: PathBuf,
    #[serde(default)]
    metadata: Option<PathBuf>,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    reader_model: Option<String>,
    #[serde(default)]
    local_reader_port: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefreshBody {
    root: PathBuf,
    recipe: PathBuf,
    source: PathBuf,
    #[serde(default)]
    metadata: Option<PathBuf>,
    #[serde(default)]
    reader_model: Option<String>,
    #[serde(default)]
    local_reader_port: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RootBody {
    root: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackBody {
    root: PathBuf,
    directory: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    directory: PathBuf,
    license: String,
    grant: ceek::api::ExportGrant,
    #[serde(default)]
    embeddings: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareBody {
    root: PathBuf,
    receipt: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckBody {
    root: PathBuf,
    row: PathBuf,
    #[serde(default)]
    citation_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulingsBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JoinBody {
    left_root: PathBuf,
    right_root: PathBuf,
    #[serde(default)]
    left_at: Option<CorpusRef>,
    #[serde(default)]
    right_at: Option<CorpusRef>,
    left_field: String,
    right_field: String,
    #[serde(default)]
    offset: usize,
    limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeepQueryBody {
    root: PathBuf,
    journal: PathBuf,
    name: String,
    query: Query,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalBody {
    root: PathBuf,
    journal: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyPackageBody {
    package: PathBuf,
    reference: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportPlanBody {
    root: PathBuf,
    report: PathBuf,
    plan: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchBody {
    root: PathBuf,
    plan: PathBuf,
    run: PathBuf,
    #[serde(default)]
    step: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResumeBody {
    root: PathBuf,
    run: PathBuf,
    #[serde(default)]
    plan: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReuseBody {
    root: PathBuf,
    run: PathBuf,
    destination: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenDocumentBody {
    root: PathBuf,
    #[serde(default)]
    at: Option<CorpusRef>,
    #[serde(default)]
    document: Option<String>,
    #[serde(default)]
    record_hash: Option<String>,
}

fn parse_json<T: DeserializeOwned>(request: &HttpRequest) -> Result<T, HttpResponse> {
    let content_type = request.header("content-type").unwrap_or("");
    if !content_type
        .trim()
        .to_ascii_lowercase()
        .starts_with("application/json")
    {
        return Err(error_response(
            415,
            ErrorDetail::new(
                "unsupported_media_type",
                "POST requests require application/json",
            ),
        ));
    }
    serde_json::from_slice(&request.body).map_err(|error| {
        error_response(
            400,
            ErrorDetail::new("malformed_json", format!("invalid JSON body: {error}")),
        )
    })
}

fn query_values(
    request: &HttpRequest,
    expected: &[&str],
) -> Result<BTreeMap<String, String>, HttpResponse> {
    let values = parse_query(&request.query)?;
    for key in expected {
        if !values.contains_key(*key) {
            return Err(error_response(
                400,
                ErrorDetail::new("missing_query", format!("missing query parameter: {key}")),
            ));
        }
    }
    if let Some(extra) = values.keys().find(|key| !expected.contains(&key.as_str())) {
        return Err(error_response(
            400,
            ErrorDetail::new("bad_query", format!("unknown query parameter: {extra}")),
        ));
    }
    Ok(values)
}

fn parse_query(raw: &str) -> Result<BTreeMap<String, String>, HttpResponse> {
    let mut values = BTreeMap::new();
    if raw.is_empty() {
        return Ok(values);
    }
    for pair in raw.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_query", format!("malformed query parameter: {pair}")),
            ));
        };
        let key = decode_component(key)
            .map_err(|message| error_response(400, ErrorDetail::new("bad_query", message)))?;
        let value = decode_component(value)
            .map_err(|message| error_response(400, ErrorDetail::new("bad_query", message)))?;
        if key.is_empty() {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_query", "query parameter key must not be empty"),
            ));
        }
        if values.insert(key.clone(), value).is_some() {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_query", format!("duplicate query parameter: {key}")),
            ));
        }
    }
    Ok(values)
}

fn decode_component(raw: &str) -> Result<String, String> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(format!("truncated percent escape in {raw}"));
                }
                let high = hex_value(bytes[index + 1])
                    .ok_or_else(|| format!("invalid percent escape in {raw}"))?;
                let low = hex_value(bytes[index + 2])
                    .ok_or_else(|| format!("invalid percent escape in {raw}"))?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| format!("query component is not UTF-8: {raw}"))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A loopback-only HTTP/1.1 server. It accepts one request per connection,
/// closes the connection after the response, and stops when cancelled.
#[derive(Debug)]
pub struct LoopbackServer {
    listener: TcpListener,
    host: Host,
    options: ServerOptions,
}

impl LoopbackServer {
    /// Bind a loopback address. Any non-loopback address is refused before a
    /// socket is created.
    pub fn bind(addr: SocketAddr, host: Host, options: ServerOptions) -> io::Result<Self> {
        if !addr.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "HTTP adapter only binds loopback addresses",
            ));
        }
        let listener = TcpListener::bind(addr)?;
        let local = listener.local_addr()?;
        if !local.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "HTTP adapter bound a non-loopback address",
            ));
        }
        Ok(Self {
            listener,
            host,
            options,
        })
    }

    /// The bound loopback address, including an ephemeral port when 0 was used.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serve until the cancellation flag is set or accepting fails. Each
    /// connection runs on its own thread so a stalled client cannot block
    /// another reader or hide a stopped service from the next request.
    pub fn serve(self, cancel: &Cancellation) -> io::Result<()> {
        let cancel = cancel.clone();
        let host = self.host;
        let options = self.options;
        self.listener.set_nonblocking(true)?;
        loop {
            if cancel.is_cancelled() {
                return Ok(());
            }
            match self.listener.accept() {
                Ok((stream, _peer)) => {
                    let host = host.clone();
                    let options = options.clone();
                    let cancel = cancel.clone();
                    thread::spawn(move || {
                        let _ = serve_connection(stream, &host, &options, &cancel);
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }

    /// Serve on a background thread. Cancelling stops the loop; joining the
    /// returned handle releases the listener.
    pub fn spawn(self, cancel: &Cancellation) -> JoinHandle<io::Result<()>> {
        let cancel = cancel.clone();
        thread::spawn(move || self.serve(&cancel))
    }
}

fn serve_connection(
    mut stream: TcpStream,
    host: &Host,
    options: &ServerOptions,
    cancel: &Cancellation,
) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(options.limits.read_timeout))?;
    stream.set_write_timeout(Some(options.limits.read_timeout))?;
    let response = match read_request(&mut stream, &options.limits) {
        Ok(request) => handle(host, &request, options, cancel),
        Err(response) => response,
    };
    write_response(&mut stream, &response)?;
    stream.flush()?;
    let _ = stream.shutdown(Shutdown::Both);
    Ok(())
}

fn read_request(stream: &mut TcpStream, limits: &Limits) -> Result<HttpRequest, HttpResponse> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(position) = find_subslice(&buffer, b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > limits.max_header {
            return Err(error_response(
                431,
                ErrorDetail::new(
                    "headers_too_large",
                    "request headers exceed the configured limit",
                ),
            ));
        }
        let read = match stream.read(&mut chunk) {
            Ok(0) => {
                return Err(error_response(
                    400,
                    ErrorDetail::new("bad_request", "connection closed before request headers"),
                ));
            }
            Ok(read) => read,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(error_response(
                    408,
                    ErrorDetail::new("timeout", "request headers timed out"),
                ));
            }
            Err(_) => {
                return Err(error_response(
                    400,
                    ErrorDetail::new("bad_request", "failed to read request headers"),
                ));
            }
        };
        buffer.extend_from_slice(&chunk[..read]);
    };
    if header_end > limits.max_header {
        return Err(error_response(
            431,
            ErrorDetail::new(
                "headers_too_large",
                "request headers exceed the configured limit",
            ),
        ));
    }
    let head = std::str::from_utf8(&buffer[..header_end]).map_err(|_| {
        error_response(
            400,
            ErrorDetail::new("bad_request", "request headers are not UTF-8"),
        )
    })?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or_else(|| {
        error_response(400, ErrorDetail::new("bad_request", "missing request line"))
    })?;
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    if parts.next().is_some()
        || method.is_empty()
        || target.is_empty()
        || version != "HTTP/1.1"
        || !method.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        return Err(error_response(
            400,
            ErrorDetail::new("bad_request", "malformed request line"),
        ));
    }
    if !target.starts_with('/') || target.len() > 2048 {
        return Err(error_response(
            400,
            ErrorDetail::new("bad_request", "invalid request target"),
        ));
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target.to_owned(), String::new()),
    };
    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= 64 {
            return Err(error_response(
                431,
                ErrorDetail::new("headers_too_large", "too many request headers"),
            ));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_request", "malformed request header"),
            ));
        };
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_request", "invalid request header name"),
            ));
        }
        let value = value.trim();
        if value
            .bytes()
            .any(|byte| byte == 0 || byte == b'\r' || byte == b'\n')
        {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_request", "invalid request header value"),
            ));
        }
        if headers.insert(name.clone(), value.to_owned()).is_some() {
            return Err(error_response(
                400,
                ErrorDetail::new("bad_request", format!("duplicate request header: {name}")),
            ));
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Err(error_response(
            400,
            ErrorDetail::new("bad_request", "transfer-encoding is not supported"),
        ));
    }
    let content_length = match headers.get("content-length") {
        Some(raw) => Some(raw.parse::<usize>().map_err(|_| {
            error_response(
                400,
                ErrorDetail::new("bad_request", "invalid Content-Length header"),
            )
        })?),
        None => None,
    };
    if let Some(length) = content_length
        && length > limits.max_body
    {
        return Err(error_response(
            413,
            ErrorDetail::new(
                "body_too_large",
                format!("request body exceeds {} bytes", limits.max_body),
            ),
        ));
    }
    let body = match content_length {
        None => {
            if method == "POST" {
                return Err(error_response(
                    411,
                    ErrorDetail::new("length_required", "POST requires Content-Length"),
                ));
            }
            Vec::new()
        }
        Some(length) => {
            if method != "POST" && length > 0 {
                return Err(error_response(
                    400,
                    ErrorDetail::new("bad_request", "GET request must not carry a body"),
                ));
            }
            let already = &buffer[header_end + 4..];
            let mut body = Vec::with_capacity(length);
            if already.len() >= length {
                body.extend_from_slice(&already[..length]);
            } else {
                body.extend_from_slice(already);
                let mut remaining = length - body.len();
                let mut rest = [0u8; 4096];
                while remaining > 0 {
                    let want = remaining.min(rest.len());
                    let read = match stream.read(&mut rest[..want]) {
                        Ok(0) => {
                            return Err(error_response(
                                400,
                                ErrorDetail::new("bad_request", "request body ended early"),
                            ));
                        }
                        Ok(read) => read,
                        Err(error)
                            if matches!(
                                error.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                            ) =>
                        {
                            return Err(error_response(
                                408,
                                ErrorDetail::new("timeout", "request body timed out"),
                            ));
                        }
                        Err(_) => {
                            return Err(error_response(
                                400,
                                ErrorDetail::new("bad_request", "failed to read request body"),
                            ));
                        }
                    };
                    body.extend_from_slice(&rest[..read]);
                    remaining -= read;
                }
            }
            body
        }
    };
    Ok(HttpRequest {
        method: method.to_owned(),
        path,
        query,
        headers,
        body,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn write_response(stream: &mut TcpStream, response: &HttpResponse) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        response.status,
        reason_phrase(response.status),
        response.content_type,
        response.body.len(),
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}
