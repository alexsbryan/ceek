// SPDX-License-Identifier: AGPL-3.0-or-later
//! A file pinned by its SHA-256 (operator Addition, 2026-11-07, fourth
//! batch; docs/OPEN_LAYERS.md §10.1): `sha256` on `[acquire]` `local_file`
//! and `bulk_download`, and on a `[[records.table]]`. The file a recipe reads
//! is the one it names, or nothing reads it: a copy fetched once (SCDB's zip,
//! behind a bot check) or a mirror's file (the SEC facts) cannot change under
//! the recipe unseen.

use std::io::Read;
use std::path::Path;

use crate::error::{Error, Result};

/// The refusal of a pin that is not 64 hex digits.
pub(crate) fn check_form(pin: &str, at: &str) -> Result<()> {
    if pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(Error::Recipe(format!(
            "{at}: sha256 = {pin:?} is not a SHA-256 (64 hex digits)"
        )))
    }
}

/// The SHA-256 of the file at `path`, lower-case hex, read in 1 MiB steps.
pub(crate) fn sha256_of(path: &Path) -> Result<String> {
    use sha2::Digest;
    let mut file = std::fs::File::open(path).map_err(|e| {
        Error::Io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", path.display()),
        ))
    })?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(Error::Io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Refuse `path` unless its SHA-256 is `pin`, naming both.
pub(crate) fn verify(path: &Path, pin: &str, at: &str) -> Result<()> {
    check_form(pin, at)?;
    if path.is_dir() {
        return Err(Error::Recipe(format!(
            "{at}: sha256 pins one file, and {} is a folder",
            path.display()
        )));
    }
    let found = sha256_of(path)?;
    if found.eq_ignore_ascii_case(pin) {
        Ok(())
    } else {
        Err(Error::Recipe(format!(
            "{at}: {} is not the file the recipe pins: its sha256 is {found}, the recipe's \
             {pin}; nothing was read from it",
            path.display()
        )))
    }
}
