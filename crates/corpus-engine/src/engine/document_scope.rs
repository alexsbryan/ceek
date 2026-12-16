// SPDX-License-Identifier: AGPL-3.0-or-later
//! Install scope belongs to the checkpoint: a different selection cannot
//! resume an earlier subset and present it as a complete corpus.

use std::path::Path;

use super::DocumentScope;
use crate::{Error, Result};

const MARKER: &str = "document-scope.json";

fn normalized(scope: Option<&DocumentScope>) -> DocumentScope {
    let mut scope = scope.cloned().unwrap_or_default();
    scope.ids.sort();
    scope.ids.dedup();
    scope.labels.sort();
    scope.labels.dedup();
    if scope.labels.is_empty() {
        scope.label_column = None;
    }
    scope
}

pub(super) fn check(root: &Path, scope: Option<&DocumentScope>) -> Result<()> {
    let wanted = normalized(scope);
    let marker = root.join(MARKER);
    let previous = match std::fs::read(&marker) {
        Ok(bytes) => serde_json::from_slice::<DocumentScope>(&bytes)
            .map_err(|e| Error::InvalidInput(format!("cannot read {}: {e}", marker.display())))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !root.join("_corpus_meta.json").exists() {
                return Ok(());
            }
            DocumentScope::default()
        }
        Err(e) => return Err(e.into()),
    };
    if normalized(Some(&previous)) != wanted {
        return Err(Error::InvalidInput(format!(
            "document scope differs from the checkpoint at {}; use the same selectors to resume, or a fresh corpus id for a different selection",
            root.display()
        )));
    }
    Ok(())
}

pub(super) fn record(root: &Path, scope: Option<&DocumentScope>) -> Result<()> {
    let scope = normalized(scope);
    if !scope.is_empty() {
        std::fs::create_dir_all(root)?;
        let bytes = serde_json::to_vec(&scope).map_err(|e| Error::InvalidInput(e.to_string()))?;
        let temporary = root.join("document-scope.tmp");
        std::fs::write(&temporary, bytes)?;
        std::fs::rename(temporary, root.join(MARKER))?;
    }
    Ok(())
}
