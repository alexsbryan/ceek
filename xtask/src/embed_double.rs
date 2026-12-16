//! `cargo xtask embed-double [DIM]`: a stand-in for the model service's
//! `/v1/embeddings`, for a gate demo that needs a full build and no model
//! (demo/revisions.sh; oc-eaagai's ruling of 2026-11-22: the double supplies
//! embeddings only, and install, refresh, the files, align and the text read
//! stay real).
//!
//! Every input gets the same unit vector of DIM (default 1024) components, so
//! no vector can decide what a demo checks. Any other request is a 404 that
//! says so. It binds 127.0.0.1:0, prints `listening <addr>` once, and serves
//! until it is killed, one thread a connection (a client's pool may hold
//! several open at once).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

pub fn run(dim: usize) -> u8 {
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("embed-double: bind 127.0.0.1:0: {e}");
            return 1;
        }
    };
    match listener.local_addr() {
        Ok(addr) => println!("listening {addr}"),
        Err(e) => {
            eprintln!("embed-double: local address: {e}");
            return 1;
        }
    }
    if let Err(e) = std::io::stdout().flush() {
        eprintln!("embed-double: stdout: {e}");
        return 1;
    }
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                std::thread::spawn(move || {
                    if let Err(e) = serve(stream, dim) {
                        eprintln!("embed-double: connection: {e}");
                    }
                });
            }
            Err(e) => eprintln!("embed-double: accept: {e}"),
        }
    }
    0
}

/// Answer every request on one connection until the client closes it.
fn serve(stream: TcpStream, dim: usize) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut out = stream;
    loop {
        let mut request_line = String::new();
        if reader.read_line(&mut request_line)? == 0 {
            return Ok(());
        }
        let mut length = 0usize;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header)? == 0 {
                return Ok(());
            }
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body)?;
        let mut parts = request_line.split_whitespace();
        let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let (status, reply) = if method == "POST" && path.trim_end_matches('/') == "/v1/embeddings"
        {
            match embeddings(&body, dim) {
                Ok(reply) => ("200 OK", reply),
                Err(e) => (
                    "400 Bad Request",
                    format!("{{\"error\":{}}}", serde_json::json!(e)),
                ),
            }
        } else {
            (
                "404 Not Found",
                format!(
                    "{{\"error\":{}}}",
                    serde_json::json!(format!(
                        "the embed double serves POST /v1/embeddings only, not {method} {path}"
                    ))
                ),
            )
        };
        write!(
            out,
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{reply}",
            reply.len()
        )?;
        out.flush()?;
    }
}

/// One unit vector an input, in the OpenAI shape the engine's client reads.
fn embeddings(body: &[u8], dim: usize) -> Result<String, String> {
    let request: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("the request is not JSON: {e}"))?;
    let count = match request.get("input") {
        Some(serde_json::Value::String(_)) => 1,
        Some(serde_json::Value::Array(items)) => items.len(),
        _ => return Err("the request has no `input` string or list".into()),
    };
    let model = request.get("model").and_then(|m| m.as_str()).unwrap_or("");
    let component = 1.0 / (dim as f64).sqrt();
    let vector = vec![component; dim];
    let data: Vec<_> = (0..count)
        .map(
            |index| serde_json::json!({"object": "embedding", "embedding": vector, "index": index}),
        )
        .collect();
    Ok(serde_json::json!({
        "object": "list",
        "data": data,
        "model": model,
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
    })
    .to_string())
}
