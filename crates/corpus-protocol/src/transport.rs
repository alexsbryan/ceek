//! The transport seam. Loopback HTTP/JSON is the real transport
//! (`docs/PROTOCOL.md` §1); it belongs to the adapters — the U's service
//! serves it, the DR's corpus adapter sockets it. This trait is the seam
//! both sit on, and the conformance's fixture service implements it, so
//! the wire is pinned without a socket.

/// One call: a method, a route (with any query string) and an optional
/// JSON body; the response body as text. The transport does not interpret
/// the wire — encoding, decoding and the refusal mapping are the client's.
pub trait Transport {
    fn call(
        &self,
        method: &'static str,
        path: &str,
        body: Option<String>,
    ) -> Result<String, TransportError>;
}

/// Why a call did not produce a response body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The call could not be completed (connection refused, timeout, ...).
    /// Named, never retried silently here.
    Failed(String),
    /// The service answered a non-success status with a body, which is an
    /// error body in this protocol.
    Status { status: u16, body: String },
}
