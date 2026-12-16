// SPDX-License-Identifier: AGPL-3.0-or-later
//! Query vectors, kept (zoracite c11-fundamentals). The platform's embedder
//! gives a query a vector that moves from one call to the next: asked twice,
//! every one of 29 consult queries moved its hits' scores (by up to 2e-3),
//! 18 changed their hits' order and 4 their hits. A sentence search asked
//! with one vector answers the same hits in the same order every time. So a
//! consult, replayed from its answer store, read its candidates in another
//! order, its screen's batches changed, and their asks missed the store.
//!
//! With `CEEK_QUERY_VECTORS` naming a file, each query is embedded once per
//! embedder, its vector recorded there, and every later search of it is
//! asked with that vector. Unset, every query is embedded afresh, as before.

use std::collections::HashMap;
use std::future::Future;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

/// The file the vectors are kept in, one JSON line per (embedder, query).
pub const VECTORS_ENV: &str = "CEEK_QUERY_VECTORS";

#[derive(Serialize, Deserialize)]
struct Kept {
    embedder: String,
    query: String,
    vector: Vec<f32>,
}

/// The kept vectors, and the file they are appended to.
pub struct Store {
    path: PathBuf,
    kept: HashMap<(String, String), Vec<f32>>,
}

impl Store {
    /// The vectors a file holds; a line that does not read is passed over.
    pub fn open(path: PathBuf) -> Self {
        let kept = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Kept>(line).ok())
            .map(|k| ((k.embedder, k.query), k.vector))
            .collect();
        Self { path, kept }
    }

    pub fn get(&self, embedder: &str, query: &str) -> Option<Vec<f32>> {
        self.kept
            .get(&(embedder.to_string(), query.to_string()))
            .cloned()
    }

    /// Keeps a vector unless one is kept already, and returns the kept one:
    /// two searches of one query that both embedded it read the first.
    pub fn keep(
        &mut self,
        embedder: &str,
        query: &str,
        vector: Vec<f32>,
    ) -> Result<Vec<f32>, String> {
        if let Some(v) = self.get(embedder, query) {
            return Ok(v);
        }
        let line = serde_json::to_string(&Kept {
            embedder: embedder.to_string(),
            query: query.to_string(),
            vector: vector.clone(),
        })
        .map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        writeln!(file, "{line}").map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.kept
            .insert((embedder.to_string(), query.to_string()), vector.clone());
        Ok(vector)
    }
}

static STORE: LazyLock<Option<Mutex<Store>>> = LazyLock::new(|| {
    std::env::var(VECTORS_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|p| Mutex::new(Store::open(PathBuf::from(p))))
});

/// Whether this host keeps query vectors.
pub fn kept() -> bool {
    STORE.is_some()
}

/// The vector `query` is searched with under `embedder`: the kept one, or
/// `embed`'s, kept; `None` when this host keeps none.
pub async fn vector<F, Fut>(
    embedder: &str,
    query: &str,
    embed: F,
) -> Result<Option<Vec<f32>>, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<f32>, String>>,
{
    let Some(store) = STORE.as_ref() else {
        return Ok(None);
    };
    let held = store
        .lock()
        .map_err(|_| "the query vectors' lock is poisoned".to_string())?
        .get(embedder, query);
    if let Some(v) = held {
        return Ok(Some(v));
    }
    let v = embed().await?;
    store
        .lock()
        .map_err(|_| "the query vectors' lock is poisoned".to_string())?
        .keep(embedder, query, v)
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::Store;

    #[test]
    fn a_kept_vector_is_read_back_and_the_first_kept_wins() {
        let dir = std::env::temp_dir().join(format!("cec-query-vectors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vectors.jsonl");
        let _ = std::fs::remove_file(&path);
        let mut store = Store::open(path.clone());
        assert_eq!(
            store.keep("e", "q", vec![0.25, -1.5]).unwrap(),
            vec![0.25, -1.5]
        );
        assert_eq!(
            store.keep("e", "q", vec![9.0, 9.0]).unwrap(),
            vec![0.25, -1.5]
        );
        assert_eq!(store.get("other", "q"), None);
        let again = Store::open(path);
        assert_eq!(again.get("e", "q"), Some(vec![0.25, -1.5]));
    }
}
