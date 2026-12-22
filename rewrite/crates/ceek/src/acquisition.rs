//! Consent-bound external acquisition.
//!
//! A [`Grant`] names one explicitly granted provider, its scope, the release
//! class it permits and the destination hosts it allows. [`Acquirer`] enforces
//! all four, checks cancellation and debits the request budget before every
//! search or fetch. The default is [`LocalOnly`] (no external acquisition).
//! [`HttpTransport`] is the working HTTP adapter; tests use fake transports.
//! Redirects are never followed, response bytes are bounded, and admitted
//! originals carry their provenance and exact-byte digest.
use ceek_research::{Acquisition as ResearchAcquisition, ChildPlan};
use corpus_protocol::{Custody, Document, Query, Refusal, Row};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt,
    io::Read as _,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// The release class of material sent to a provider. Ordered from the least
/// restrictive public-web class to personal; `Unknown` never releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReleaseClass {
    PublicWeb,
    Peer,
    Personal,
    Unknown,
}

impl ReleaseClass {
    /// The exact wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PublicWeb => "public-web",
            Self::Peer => "peer",
            Self::Personal => "personal",
            Self::Unknown => "unknown",
        }
    }

    /// Whether a grant floor releases this class. `Unknown` never releases.
    pub fn released_by(self, floor: Self) -> bool {
        !matches!(self, Self::Unknown) && !matches!(floor, Self::Unknown) && self <= floor
    }

    /// The corpus custody class of an admitted original.
    pub fn custody(self) -> Option<Custody> {
        match self {
            Self::PublicWeb => Some(Custody::Public),
            Self::Peer | Self::Personal => Some(Custody::Personal),
            Self::Unknown => None,
        }
    }
}

/// Search and fetch debits. Each request is debited before it is sent, so a
/// failed request still spends its unit and a refused request spends nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub searches: usize,
    pub fetches: usize,
}

/// An explicit operator grant for one provider, scope and release floor.
/// It carries no credentials and no private payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub id: String,
    pub provider: String,
    pub scope: String,
    pub release_floor: ReleaseClass,
    pub destinations: Vec<String>,
}

impl Grant {
    /// Validate the grant's required fields and destination patterns.
    pub fn validate(&self) -> Result<(), AcquisitionError> {
        if self.id.trim().is_empty() {
            return Err(AcquisitionError::InvalidGrant(
                "grant id is required".into(),
            ));
        }
        if self.provider.trim().is_empty() {
            return Err(AcquisitionError::InvalidGrant(
                "grant provider is required".into(),
            ));
        }
        if self.scope.trim().is_empty() {
            return Err(AcquisitionError::InvalidGrant(
                "grant scope is required".into(),
            ));
        }
        if matches!(self.release_floor, ReleaseClass::Unknown) {
            return Err(AcquisitionError::InvalidGrant(
                "unknown release class never releases".into(),
            ));
        }
        if self.destinations.is_empty() {
            return Err(AcquisitionError::InvalidGrant(
                "at least one destination is required".into(),
            ));
        }
        for pattern in &self.destinations {
            validate_destination_pattern(pattern)?;
        }
        Ok(())
    }

    /// Whether a parsed destination host is allowed by this grant.
    pub fn allows_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        self.destinations.iter().any(|pattern| {
            let pattern = pattern.to_ascii_lowercase();
            if let Some(suffix) = pattern.strip_prefix("*.") {
                host.len() > suffix.len()
                    && host.ends_with(suffix)
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            } else {
                host == pattern
            }
        })
    }
}

fn validate_destination_pattern(pattern: &str) -> Result<(), AcquisitionError> {
    let raw = pattern;
    if raw.trim() != raw || raw.is_empty() {
        return Err(AcquisitionError::InvalidGrant(
            "destination pattern is empty or padded".into(),
        ));
    }
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '@' | '?' | '#'))
    {
        return Err(AcquisitionError::InvalidGrant(
            "destination pattern must be a host or *.suffix".into(),
        ));
    }
    let host = raw.strip_prefix("*.").unwrap_or(raw);
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || host.contains('*')
    {
        return Err(AcquisitionError::InvalidGrant(
            "invalid destination pattern".into(),
        ));
    }
    Ok(())
}

/// A provider credential. It is never printed, displayed or serialized.
#[derive(Clone, PartialEq, Eq)]
struct Secret(String);

impl Secret {
    fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// The explicitly granted provider adapter's configuration. The credential is
/// sent only to the search endpoint, never to an arbitrary fetched URL.
#[derive(Clone)]
pub struct Provider {
    id: String,
    search_endpoint: String,
    credential: Option<Secret>,
    max_response_bytes: usize,
}

impl Provider {
    /// Create a provider adapter with a stable id and a valid HTTP(S) search
    /// endpoint. The response bound defaults to one mebibyte.
    pub fn new(
        id: impl Into<String>,
        search_endpoint: impl Into<String>,
    ) -> Result<Self, AcquisitionError> {
        let id = id.into();
        let search_endpoint = search_endpoint.into();
        if id.trim().is_empty() {
            return Err(AcquisitionError::InvalidGrant(
                "provider id is required".into(),
            ));
        }
        parse_url(&search_endpoint)?;
        Ok(Self {
            id,
            search_endpoint,
            credential: None,
            max_response_bytes: 1024 * 1024,
        })
    }

    /// Set the exact `Authorization` header value for search requests.
    pub fn with_credential(mut self, value: impl Into<String>) -> Self {
        self.credential = Some(Secret(value.into()));
        self
    }

    /// Bound response bodies to this many bytes; larger or truncated bodies
    /// are refused, never silently cut.
    pub fn with_max_response_bytes(mut self, limit: usize) -> Self {
        self.max_response_bytes = limit;
        self
    }

    /// The provider's stable id, matched against the grant.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The configured search endpoint.
    pub fn search_endpoint(&self) -> &str {
        &self.search_endpoint
    }

    /// The response byte bound.
    pub fn max_response_bytes(&self) -> usize {
        self.max_response_bytes
    }
}

impl fmt::Debug for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let destination = parse_url(&self.search_endpoint)
            .map(|parsed| parsed.host)
            .unwrap_or_else(|_| "<invalid>".into());
        f.debug_struct("Provider")
            .field("id", &self.id)
            .field("destination", &destination)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "Secret(<redacted>)"),
            )
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

/// One request handed to a transport. Its debug form shows only the method,
/// destination host, header names and body length.
#[derive(Clone)]
pub struct TransportRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub max_response_bytes: usize,
}

impl fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let header_names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        let destination = parse_url(&self.url)
            .map(|parsed| parsed.host)
            .unwrap_or_else(|_| "<invalid>".into());
        f.debug_struct("TransportRequest")
            .field("method", &self.method)
            .field("destination", &destination)
            .field("header_names", &header_names)
            .field("body_bytes", &self.body.as_ref().map_or(0, Vec::len))
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

/// One transport response, including redirects and failure statuses so the
/// adapter can refuse them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl TransportResponse {
    pub fn new(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }

    /// Case-insensitive first header value.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// A transport-level failure, surfaced without request payload or credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportError {
    pub reason: String,
}

impl TransportError {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for TransportError {}

/// The HTTP seam below a provider adapter. Implementations must not follow
/// redirects and must return the response status rather than mapping it to a
/// transport error.
pub trait Transport {
    fn send(&mut self, request: &TransportRequest) -> Result<TransportResponse, TransportError>;
}

/// The working HTTP transport. Proxies from the environment and redirects are
/// disabled, timeouts are bounded, and response reads stop one byte past the
/// requested bound so a truncated response can be refused.
pub struct HttpTransport {
    agent: ureq::Agent,
}

impl HttpTransport {
    pub fn new(timeout: Duration) -> Self {
        let agent = ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout(timeout)
            .build();
        Self { agent }
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new(Duration::from_secs(15))
    }
}

impl Transport for HttpTransport {
    fn send(&mut self, request: &TransportRequest) -> Result<TransportResponse, TransportError> {
        let mut call = match request.method.as_str() {
            "GET" => self.agent.get(&request.url),
            "POST" => self.agent.post(&request.url),
            other => {
                return Err(TransportError::new(format!(
                    "unsupported transport method {other}"
                )));
            }
        };
        for (name, value) in &request.headers {
            call = call.set(name, value);
        }
        let result = match &request.body {
            Some(body) => call.send_bytes(body),
            None => call.call(),
        };
        let response = match result {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(ureq::Error::Transport(error)) => {
                return Err(TransportError::new(format!(
                    "transport failed: {}",
                    error.kind()
                )));
            }
        };
        let status = response.status();
        let mut headers = Vec::new();
        for name in response.headers_names() {
            if let Some(value) = response.header(&name) {
                headers.push((name, value.to_string()));
            }
        }
        let mut body = Vec::new();
        let limit = request.max_response_bytes.saturating_add(1) as u64;
        let mut reader = response.into_reader().take(limit);
        reader
            .read_to_end(&mut body)
            .map_err(|error| TransportError::new(format!("read failed: {error}")))?;
        Ok(TransportResponse {
            status,
            headers,
            body,
        })
    }
}

/// A search request. `query` is sent only to the granted provider endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub scope: String,
    pub query: String,
    pub release: ReleaseClass,
    pub limit: usize,
}

/// A fetch request for one URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchRequest {
    pub scope: String,
    pub url: String,
    pub release: ReleaseClass,
}

/// One search hit returned by the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchHit {
    pub url: String,
    pub title: String,
    pub snippet: String,
}

/// Search results carry no copy of the request's query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchResponse {
    pub provider: String,
    pub scope: String,
    pub hits: Vec<SearchHit>,
}

/// Provenance bound to an admitted original's exact bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub provider: String,
    pub scope: String,
    pub origin: String,
    pub release: ReleaseClass,
    pub custody: Custody,
    pub content_type: Option<String>,
    pub sha256: String,
    pub length: usize,
}

/// Exact original bytes together with the provenance that admitted them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Original {
    pub provenance: Provenance,
    pub bytes: Vec<u8>,
}

impl Original {
    /// Verify the exact bytes against their recorded length and SHA-256.
    pub fn verify(&self) -> Result<(), AcquisitionError> {
        if self.provenance.length != self.bytes.len()
            || self.provenance.sha256 != hex_digest(&self.bytes)
        {
            return Err(AcquisitionError::DigestMismatch);
        }
        Ok(())
    }

    /// The admitted bytes as UTF-8 text.
    pub fn text(&self) -> Result<&str, AcquisitionError> {
        std::str::from_utf8(&self.bytes)
            .map_err(|_| AcquisitionError::InvalidResponse("original is not UTF-8".into()))
    }

    /// Bind the admitted original as a corpus document under an explicit id.
    pub fn document(&self, id: &str) -> Result<Document, AcquisitionError> {
        if id.trim().is_empty() {
            return Err(AcquisitionError::InvalidRequest(
                "document id is required".into(),
            ));
        }
        let text = self.text()?;
        if text.is_empty() {
            return Err(AcquisitionError::InvalidResponse(
                "empty document text".into(),
            ));
        }
        Ok(Document {
            id: id.into(),
            origin: self.provenance.origin.clone(),
            custody: self.provenance.custody.clone(),
            metadata: BTreeMap::new(),
            text: text.into(),
        })
    }
}

/// A typed acquisition refusal or failure. Messages never contain credentials,
/// request payloads or redirect locations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcquisitionError {
    NoGrant,
    Cancelled,
    InvalidGrant(String),
    ProviderDenied {
        provider: String,
    },
    ScopeMismatch {
        expected: String,
        got: String,
    },
    ReleaseDenied {
        requested: ReleaseClass,
        floor: ReleaseClass,
    },
    InvalidDestination(String),
    DestinationDenied {
        host: String,
    },
    BudgetExhausted {
        kind: String,
    },
    Transport(String),
    HttpStatus(u16),
    RedirectDenied {
        destination: Option<String>,
    },
    Truncated {
        limit: usize,
    },
    InvalidResponse(String),
    InvalidRequest(String),
    DigestMismatch,
}

impl fmt::Display for AcquisitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoGrant => write!(
                f,
                "external acquisition requires an explicit consent grant (local-only default)"
            ),
            Self::Cancelled => write!(f, "acquisition cancelled"),
            Self::InvalidGrant(reason) => write!(f, "invalid consent grant: {reason}"),
            Self::ProviderDenied { provider } => {
                write!(f, "provider {provider} is not the granted provider")
            }
            Self::ScopeMismatch { expected, got } => write!(
                f,
                "request scope {got:?} does not match grant scope {expected:?}"
            ),
            Self::ReleaseDenied { requested, floor } => write!(
                f,
                "release class {} exceeds grant floor {}",
                requested.as_str(),
                floor.as_str()
            ),
            Self::InvalidDestination(reason) => write!(f, "invalid destination: {reason}"),
            Self::DestinationDenied { host } => {
                write!(f, "destination {host} is not allowed by the grant")
            }
            Self::BudgetExhausted { kind } => write!(f, "{kind} budget exhausted"),
            Self::Transport(reason) => write!(f, "transport failed: {reason}"),
            Self::HttpStatus(status) => write!(f, "provider returned HTTP status {status}"),
            Self::RedirectDenied { destination } => match destination {
                Some(host) => write!(f, "redirect to {host} refused"),
                None => write!(f, "redirect refused"),
            },
            Self::Truncated { limit } => {
                write!(f, "response exceeds the {limit}-byte bound or is truncated")
            }
            Self::InvalidResponse(reason) => write!(f, "invalid provider response: {reason}"),
            Self::InvalidRequest(reason) => write!(f, "invalid acquisition request: {reason}"),
            Self::DigestMismatch => {
                write!(
                    f,
                    "admitted original bytes do not match their provenance digest"
                )
            }
        }
    }
}

impl std::error::Error for AcquisitionError {}

/// A cancellation handle checked before each request.
#[derive(Clone, Debug, Default)]
pub struct Cancellation {
    flag: Arc<AtomicBool>,
}

impl Cancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// The search port.
pub trait SearchPort {
    fn search(&mut self, request: &SearchRequest) -> Result<SearchResponse, AcquisitionError>;
}

/// The fetch port.
pub trait FetchPort {
    fn fetch(&mut self, request: &FetchRequest) -> Result<Original, AcquisitionError>;
}

/// A port exposing both search and fetch.
pub trait AcquisitionPort: SearchPort + FetchPort {}

impl<T: SearchPort + FetchPort + ?Sized> AcquisitionPort for T {}

/// The default local-only port: every external request is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalOnly;

impl SearchPort for LocalOnly {
    fn search(&mut self, _request: &SearchRequest) -> Result<SearchResponse, AcquisitionError> {
        Err(AcquisitionError::NoGrant)
    }
}

impl FetchPort for LocalOnly {
    fn fetch(&mut self, _request: &FetchRequest) -> Result<Original, AcquisitionError> {
        Err(AcquisitionError::NoGrant)
    }
}

/// The consent-bound acquisition port. Without a grant it is local-only.
pub struct Acquirer {
    provider: Option<Provider>,
    transport: Option<Box<dyn Transport>>,
    grant: Option<Grant>,
    remaining: Budget,
    spent: Budget,
    cancel: Cancellation,
}

impl Default for Acquirer {
    fn default() -> Self {
        Self::local_only()
    }
}

impl fmt::Debug for Acquirer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Acquirer")
            .field("provider", &self.provider.as_ref().map(Provider::id))
            .field("grant", &self.grant.as_ref().map(|grant| grant.id.as_str()))
            .field("remaining", &self.remaining)
            .field("spent", &self.spent)
            .field("cancelled", &self.cancel.is_cancelled())
            .finish()
    }
}

impl Acquirer {
    /// The local-only default: no provider, no grant and no debits.
    pub fn local_only() -> Self {
        Self {
            provider: None,
            transport: None,
            grant: None,
            remaining: Budget::default(),
            spent: Budget::default(),
            cancel: Cancellation::new(),
        }
    }

    /// Bind an explicitly granted provider and transport. A grant must name
    /// this provider; without a grant the acquirer stays local-only.
    pub fn new(
        provider: Provider,
        transport: Box<dyn Transport>,
        grant: Option<Grant>,
        budget: Budget,
    ) -> Result<Self, AcquisitionError> {
        if let Some(grant) = &grant {
            grant.validate()?;
            if grant.provider != provider.id {
                return Err(AcquisitionError::ProviderDenied {
                    provider: provider.id.clone(),
                });
            }
        }
        Ok(Self {
            provider: Some(provider),
            transport: Some(transport),
            grant,
            remaining: budget,
            spent: Budget::default(),
            cancel: Cancellation::new(),
        })
    }

    /// Build the working HTTP adapter for an explicitly granted provider.
    pub fn http(
        provider: Provider,
        grant: Option<Grant>,
        budget: Budget,
    ) -> Result<Self, AcquisitionError> {
        Self::new(provider, Box::new(HttpTransport::default()), grant, budget)
    }

    /// Use an externally held cancellation handle.
    pub fn with_cancellation(mut self, cancellation: Cancellation) -> Self {
        self.cancel = cancellation;
        self
    }

    /// A clone of the cancellation handle for this acquirer.
    pub fn cancellation(&self) -> Cancellation {
        self.cancel.clone()
    }

    /// The active grant, if any.
    pub fn grant(&self) -> Option<&Grant> {
        self.grant.as_ref()
    }

    /// Unspent debits.
    pub fn remaining(&self) -> Budget {
        self.remaining
    }

    /// Spent debits, including requests whose transport failed.
    pub fn spent(&self) -> Budget {
        self.spent
    }

    fn check_common(
        &self,
        grant: &Grant,
        scope: &str,
        release: ReleaseClass,
        host: &str,
    ) -> Result<(), AcquisitionError> {
        if scope != grant.scope {
            return Err(AcquisitionError::ScopeMismatch {
                expected: grant.scope.clone(),
                got: scope.to_string(),
            });
        }
        if !release.released_by(grant.release_floor) {
            return Err(AcquisitionError::ReleaseDenied {
                requested: release,
                floor: grant.release_floor,
            });
        }
        if !grant.allows_host(host) {
            return Err(AcquisitionError::DestinationDenied {
                host: host.to_string(),
            });
        }
        Ok(())
    }
}

impl SearchPort for Acquirer {
    fn search(&mut self, request: &SearchRequest) -> Result<SearchResponse, AcquisitionError> {
        let grant = self.grant.clone().ok_or(AcquisitionError::NoGrant)?;
        if self.cancel.is_cancelled() {
            return Err(AcquisitionError::Cancelled);
        }
        let provider = self.provider.clone().ok_or(AcquisitionError::NoGrant)?;
        if request.query.trim().is_empty() {
            return Err(AcquisitionError::InvalidRequest(
                "search query is required".into(),
            ));
        }
        if request.limit == 0 {
            return Err(AcquisitionError::InvalidRequest(
                "search limit must be positive".into(),
            ));
        }
        let endpoint = parse_url(&provider.search_endpoint)?;
        self.check_common(&grant, &request.scope, request.release, &endpoint.host)?;
        if self.remaining.searches == 0 {
            return Err(AcquisitionError::BudgetExhausted {
                kind: "search".into(),
            });
        }
        self.remaining.searches -= 1;
        self.spent.searches += 1;
        let body = serde_json::to_vec(&serde_json::json!({
            "query": request.query,
            "limit": request.limit,
        }))
        .map_err(|_| AcquisitionError::InvalidRequest("cannot encode search query".into()))?;
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(credential) = &provider.credential {
            headers.push(("Authorization".into(), credential.expose().into()));
        }
        let transport_request = TransportRequest {
            method: "POST".into(),
            url: provider.search_endpoint.clone(),
            headers,
            body: Some(body),
            max_response_bytes: provider.max_response_bytes,
        };
        let transport = self.transport.as_mut().ok_or(AcquisitionError::NoGrant)?;
        let response = transport
            .send(&transport_request)
            .map_err(|error| AcquisitionError::Transport(error.reason))?;
        let body = checked_body(
            &response,
            &provider.search_endpoint,
            provider.max_response_bytes,
        )?;
        let wire: WireSearch = serde_json::from_slice(&body)
            .map_err(|_| AcquisitionError::InvalidResponse("invalid search JSON".into()))?;
        if wire.results.len() > request.limit {
            return Err(AcquisitionError::InvalidResponse(
                "provider returned more results than requested".into(),
            ));
        }
        let mut hits = Vec::with_capacity(wire.results.len());
        for hit in wire.results {
            if hit.url.trim().is_empty() {
                return Err(AcquisitionError::InvalidResponse(
                    "search result has no URL".into(),
                ));
            }
            parse_url(&hit.url)?;
            hits.push(SearchHit {
                url: hit.url,
                title: hit.title,
                snippet: hit.snippet,
            });
        }
        Ok(SearchResponse {
            provider: provider.id,
            scope: request.scope.clone(),
            hits,
        })
    }
}

impl FetchPort for Acquirer {
    fn fetch(&mut self, request: &FetchRequest) -> Result<Original, AcquisitionError> {
        let grant = self.grant.clone().ok_or(AcquisitionError::NoGrant)?;
        if self.cancel.is_cancelled() {
            return Err(AcquisitionError::Cancelled);
        }
        let provider = self.provider.clone().ok_or(AcquisitionError::NoGrant)?;
        let destination = parse_url(&request.url)?;
        self.check_common(&grant, &request.scope, request.release, &destination.host)?;
        if self.remaining.fetches == 0 {
            return Err(AcquisitionError::BudgetExhausted {
                kind: "fetch".into(),
            });
        }
        self.remaining.fetches -= 1;
        self.spent.fetches += 1;
        let transport_request = TransportRequest {
            method: "GET".into(),
            url: request.url.clone(),
            headers: Vec::new(),
            body: None,
            max_response_bytes: provider.max_response_bytes,
        };
        let transport = self.transport.as_mut().ok_or(AcquisitionError::NoGrant)?;
        let response = transport
            .send(&transport_request)
            .map_err(|error| AcquisitionError::Transport(error.reason))?;
        let body = checked_body(&response, &request.url, provider.max_response_bytes)?;
        if body.is_empty() {
            return Err(AcquisitionError::InvalidResponse(
                "empty fetch response".into(),
            ));
        }
        let custody = request
            .release
            .custody()
            .ok_or(AcquisitionError::ReleaseDenied {
                requested: request.release,
                floor: grant.release_floor,
            })?;
        let content_type = response.header("content-type").map(str::to_string);
        let provenance = Provenance {
            provider: provider.id,
            scope: request.scope.clone(),
            origin: request.url.clone(),
            release: request.release,
            custody,
            content_type,
            sha256: hex_digest(&body),
            length: body.len(),
        };
        let original = Original {
            provenance,
            bytes: body,
        };
        original.verify()?;
        Ok(original)
    }
}

#[derive(Deserialize)]
struct WireSearch {
    results: Vec<WireHit>,
}

#[derive(Deserialize)]
struct WireHit {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    snippet: String,
}

fn checked_body(
    response: &TransportResponse,
    request_url: &str,
    limit: usize,
) -> Result<Vec<u8>, AcquisitionError> {
    if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
        let destination = response.header("location").and_then(|location| {
            if location.starts_with("http://") || location.starts_with("https://") {
                parse_url(location).ok().map(|url| url.host)
            } else {
                parse_url(request_url).ok().map(|url| url.host)
            }
        });
        return Err(AcquisitionError::RedirectDenied { destination });
    }
    if !(200..300).contains(&response.status) {
        return Err(AcquisitionError::HttpStatus(response.status));
    }
    if let Some(value) = response.header("content-length") {
        let declared = value
            .parse::<u64>()
            .map_err(|_| AcquisitionError::InvalidResponse("invalid content-length".into()))?;
        if declared > limit as u64 || declared != response.body.len() as u64 {
            return Err(AcquisitionError::Truncated { limit });
        }
    }
    if response.body.len() > limit {
        return Err(AcquisitionError::Truncated { limit });
    }
    Ok(response.body.clone())
}

struct ParsedUrl {
    host: String,
}

fn parse_url(raw: &str) -> Result<ParsedUrl, AcquisitionError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AcquisitionError::InvalidDestination(
            "URL is empty or contains whitespace".into(),
        ));
    }
    // WHATWG parsers, ureq's included, read `\` as `/` in http(s) URLs, so the
    // host they connect to can differ from the authority checked below
    // (rewrite/audits/access.md B1).
    if raw.contains('\\') {
        return Err(AcquisitionError::InvalidDestination(
            "URL must not contain a backslash".into(),
        ));
    }
    let (scheme, rest) = raw.split_once("://").ok_or_else(|| {
        AcquisitionError::InvalidDestination("URL needs an http or https scheme".into())
    })?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(AcquisitionError::InvalidDestination(
            "unsupported URL scheme".into(),
        ));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(AcquisitionError::InvalidDestination(
            "URL has no host".into(),
        ));
    }
    if authority.contains('@') {
        return Err(AcquisitionError::InvalidDestination(
            "URL must not contain credentials".into(),
        ));
    }
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped
            .find(']')
            .ok_or_else(|| AcquisitionError::InvalidDestination("invalid IPv6 host".into()))?;
        let after = &stripped[end + 1..];
        if !after.is_empty() {
            let port = after.strip_prefix(':').ok_or_else(|| {
                AcquisitionError::InvalidDestination("invalid URL authority".into())
            })?;
            validate_port(port)?;
        }
        &stripped[..end]
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err(AcquisitionError::InvalidDestination(
                "invalid URL host".into(),
            ));
        }
        validate_port(port)?;
        host
    } else {
        authority
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AcquisitionError::InvalidDestination(
            "URL has no host".into(),
        ));
    }
    Ok(ParsedUrl { host })
}

fn validate_port(port: &str) -> Result<(), AcquisitionError> {
    if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
        return Err(AcquisitionError::InvalidDestination(
            "invalid URL port".into(),
        ));
    }
    let _: u16 = port
        .parse()
        .map_err(|_| AcquisitionError::InvalidDestination("invalid URL port".into()))?;
    Ok(())
}

fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Converts an admitted original into pinned rows for the host. The host
/// supplies the corpus/recipe admission step.
pub trait AdmitOriginal {
    fn admit(&mut self, original: &Original) -> Result<Vec<Row>, AcquisitionError>;
}

/// Bridges a child plan's local survey gaps to the consent-bound port.
///
/// The estate surveys each target once and consumes one plan search per
/// surveyed target. Only gaps for targets that were actually surveyed are
/// considered, and only the plan's remaining search budget can be spent
/// externally; a budget-exhausted gap for an unsurveyed target makes no call.
/// External fetches never exceed the plan's fetch debit.
pub struct GapAcquisition<A: AdmitOriginal> {
    acquirer: Acquirer,
    admit: A,
    scope: String,
    release: ReleaseClass,
    hits_per_search: usize,
    fetch_per_search: usize,
}

impl<A: AdmitOriginal> GapAcquisition<A> {
    pub fn new(
        acquirer: Acquirer,
        admit: A,
        scope: impl Into<String>,
        release: ReleaseClass,
    ) -> Self {
        Self {
            acquirer,
            admit,
            scope: scope.into(),
            release,
            hits_per_search: 5,
            fetch_per_search: 1,
        }
    }

    pub fn with_limits(mut self, hits_per_search: usize, fetch_per_search: usize) -> Self {
        self.hits_per_search = hits_per_search;
        self.fetch_per_search = fetch_per_search;
        self
    }

    pub fn acquirer(&self) -> &Acquirer {
        &self.acquirer
    }

    pub fn acquirer_mut(&mut self) -> &mut Acquirer {
        &mut self.acquirer
    }

    /// Search only surveyed, non-exhausted gaps within the child plan's
    /// remaining search budget, fetch admitted hits within the plan's fetch
    /// debit and return their rows.
    pub fn acquire_gaps(
        &mut self,
        child: &ChildPlan,
        gaps: &[String],
    ) -> Result<Vec<Row>, AcquisitionError> {
        let surveyed = child.plan.searches.min(child.plan.targets.len());
        let mut external_searches = child.plan.searches.saturating_sub(surveyed);
        // The local survey fetches nothing, so the child's whole fetch debit
        // is the external cap (rewrite/audits/access.md B2).
        let mut external_fetches = child.plan.fetches;
        let mut rows = Vec::new();
        for (index, target) in child.plan.targets.iter().enumerate() {
            let Some(gap) = gaps.get(index) else {
                continue;
            };
            if index >= surveyed || gap.contains("search budget exhausted") {
                continue;
            }
            if external_searches == 0 {
                break;
            }
            let response = self.acquirer.search(&SearchRequest {
                scope: self.scope.clone(),
                query: query_text(target),
                release: self.release,
                limit: self.hits_per_search,
            })?;
            external_searches -= 1;
            for (fetched, hit) in response.hits.into_iter().enumerate() {
                if fetched >= self.fetch_per_search
                    || external_fetches == 0
                    || self.acquirer.remaining().fetches == 0
                {
                    break;
                }
                let original = self.acquirer.fetch(&FetchRequest {
                    scope: self.scope.clone(),
                    url: hit.url,
                    release: self.release,
                })?;
                external_fetches -= 1;
                rows.extend(self.admit.admit(&original)?);
            }
        }
        Ok(rows)
    }
}

impl<A: AdmitOriginal> ResearchAcquisition for GapAcquisition<A> {
    fn acquire(&mut self, child: &ChildPlan, gaps: &[String]) -> Result<Vec<Row>, Refusal> {
        self.acquire_gaps(child, gaps)
            .map_err(|error| Refusal::Invalid(error.to_string()))
    }
}

fn query_text(target: &Query) -> String {
    let mut out = target.field.clone();
    if let Some(subject) = &target.subject {
        out.push_str(&format!(" subject {subject}"));
    }
    if let Some(value) = &target.value {
        out.push_str(&format!(" value {value}"));
    }
    out
}
