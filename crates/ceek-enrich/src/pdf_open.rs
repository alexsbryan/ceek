// SPDX-License-Identifier: AGPL-3.0-or-later
//! Opening the PDFs lopdf 0.34 (under pdf-extract 0.7) cannot (fourth batch,
//! 2026-11-07; quality/evidence-studies/RECIPES.md). Two kinds, each found in
//! FinanceBench's filings:
//!
//! - **AES-256 with an empty user password** (V 5, R 6, `AESV3`): Workiva
//!   wrote Adobe's four filings so. lopdf decrypts RC4 and refuses this
//!   ("unsupported key length"), and drops each encrypted object stream at
//!   load, so the fonts and page tree inside them are lost before any decrypt.
//!   Here the file key is derived as ISO 32000-2 Algorithm 2.B gives it for
//!   the empty password and checked against `U`, and the file is loaded again
//!   through lopdf's per-object filter, which decrypts each top-level string
//!   and stream before lopdf reads the object streams. An object inside an
//!   object stream is not encrypted on its own and is left alone.
//! - **A file cut inside its cross-reference table** (no trailer, no
//!   `%%EOF`): Intel's two 8-Ks end so in the source itself. Every object is
//!   in the file before the cut, so the table is rebuilt from the objects'
//!   own `N G obj` lines, with a trailer naming the catalog, and the file
//!   read from that. The caller says so when it is used.
//!
//! A newer lopdf decrypts AES-256, but pdf-extract 0.7 is built on 0.34, and
//! moving pdf-extract moves sovereign-core's fetch path with it.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, RwLock};

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use pdf_extract::{Document, Object, ObjectId};
use sha2::Digest;

/// How a file was opened, for the extractor to say.
pub enum Opened {
    /// As lopdf reads it (and decrypts it, for RC4).
    Plain,
    /// AES-256 decrypted here, with the empty user password.
    Aes256,
    /// Its cross-reference table rebuilt from `objects` objects.
    Rebuilt { objects: usize },
}

/// Open `path`, decrypting it if lopdf would and AES-256 if it would not,
/// and rebuilding a cross-reference table cut short.
pub fn open(path: &Path) -> Result<(Document, Opened), String> {
    let mut doc = match Document::load(path) {
        Ok(doc) => doc,
        Err(load) => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let Some((repaired, objects)) = rebuild_xref(&bytes) else {
                return Err(load.to_string());
            };
            let doc = Document::load_mem(&repaired).map_err(|e| {
                format!(
                    "{load}; with its cross-reference table rebuilt from {objects} objects: {e}"
                )
            })?;
            return Ok((doc, Opened::Rebuilt { objects }));
        }
    };
    if !doc.is_encrypted() {
        return Ok((doc, Opened::Plain));
    }
    match aes256_state(&doc)? {
        None => {
            doc.decrypt("").map_err(|e| e.to_string())?;
            Ok((doc, Opened::Plain))
        }
        Some(state) => Ok((load_decrypted(path, state)?, Opened::Aes256)),
    }
}

// ── AES-256 ───────────────────────────────────────────────────────────────

/// What the load filter needs: lopdf's filter is a plain `fn`, so it reads
/// this from [`STATE`], set for one load at a time under [`LOAD`].
struct State {
    key: [u8; 32],
    /// Objects inside object streams: not encrypted on their own.
    compressed: HashSet<u32>,
    encrypt_id: ObjectId,
    metadata_encrypted: bool,
}

static LOAD: Mutex<()> = Mutex::new(());
static STATE: RwLock<Option<State>> = RwLock::new(None);

/// The state to decrypt an AES-256 file with the empty user password, or
/// `None` for an encryption lopdf decrypts itself (V 1 or 2). Refused: an
/// AES-256 file the empty password does not open.
fn aes256_state(doc: &Document) -> Result<Option<State>, String> {
    let encrypt_id = doc
        .trailer
        .get(b"Encrypt")
        .and_then(Object::as_reference)
        .map_err(|e| format!("its /Encrypt is not a reference: {e}"))?;
    let dict = doc
        .get_dictionary(encrypt_id)
        .map_err(|e| format!("its encryption dictionary: {e}"))?;
    let int = |k: &[u8]| dict.get(k).and_then(Object::as_i64).ok();
    let v = int(b"V").unwrap_or(0);
    if v < 5 {
        return Ok(None);
    }
    let r = int(b"R").unwrap_or(0);
    let bytes = |k: &[u8]| -> Result<Vec<u8>, String> {
        dict.get(k)
            .and_then(Object::as_str)
            .map(<[u8]>::to_vec)
            .map_err(|_| {
                format!(
                    "its encryption dictionary has no /{}",
                    String::from_utf8_lossy(k)
                )
            })
    };
    let u = bytes(b"U")?;
    let ue = bytes(b"UE")?;
    if u.len() < 48 || ue.len() < 32 {
        return Err(format!(
            "its /U ({} bytes) or /UE ({} bytes) is short",
            u.len(),
            ue.len()
        ));
    }
    let hash = |salt: &[u8]| match r {
        5 => Ok(sha2::Sha256::digest(salt).into()),
        6 => Ok(hash_2b(b"", salt, b"")),
        other => Err(format!("V 5 with R {other}, which is neither 5 nor 6")),
    };
    if hash(&u[32..40])?[..] != u[..32] {
        return Err("it is AES-256 and the empty user password does not open it".into());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&cbc_decrypt_no_pad(
        &hash(&u[40..48])?,
        &[0u8; 16],
        &ue[..32],
    ));
    let compressed = doc
        .reference_table
        .entries
        .iter()
        .filter(|(_, e)| matches!(e, pdf_extract::xref::XrefEntry::Compressed { .. }))
        .map(|(id, _)| *id)
        .collect();
    let metadata_encrypted = dict
        .get(b"EncryptMetadata")
        .and_then(Object::as_bool)
        .unwrap_or(true);
    Ok(Some(State {
        key,
        compressed,
        encrypt_id,
        metadata_encrypted,
    }))
}

/// ISO 32000-2 Algorithm 2.B, the R6 hash of `password` with `salt` and
/// `udata` (empty for the user password).
fn hash_2b(password: &[u8], salt: &[u8], udata: &[u8]) -> [u8; 32] {
    let mut k: Vec<u8> = sha2::Sha256::digest([password, salt, udata].concat()).to_vec();
    let mut round = 0u32;
    loop {
        let one = [password, &k, udata].concat();
        let k1 = one.repeat(64);
        let e = cbc_encrypt_128(&k[..16], &k[16..32], &k1);
        let modulo = e[..16].iter().map(|b| *b as u32).sum::<u32>() % 3;
        k = match modulo {
            0 => sha2::Sha256::digest(&e).to_vec(),
            1 => sha2::Sha384::digest(&e).to_vec(),
            _ => sha2::Sha512::digest(&e).to_vec(),
        };
        round += 1;
        if round >= 64 && u32::from(*e.last().unwrap_or(&0)) <= round - 32 {
            let mut out = [0u8; 32];
            out.copy_from_slice(&k[..32]);
            return out;
        }
    }
}

fn cbc_encrypt_128(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let cipher = aes::Aes128::new(GenericArray::from_slice(key));
    let mut prev = [0u8; 16];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut block = [0u8; 16];
        for (i, b) in chunk.iter().enumerate() {
            block[i] = b ^ prev[i];
        }
        let mut ga = GenericArray::from(block);
        cipher.encrypt_block(&mut ga);
        prev.copy_from_slice(&ga);
        out.extend_from_slice(&ga);
    }
    out
}

fn cbc_decrypt_no_pad(key: &[u8; 32], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let cipher = aes::Aes256::new(GenericArray::from_slice(key));
    let mut prev = [0u8; 16];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(16) {
        let mut ga = GenericArray::clone_from_slice(chunk);
        cipher.decrypt_block(&mut ga);
        for i in 0..16 {
            out.push(ga[i] ^ prev[i]);
        }
        prev.copy_from_slice(chunk);
    }
    out
}

/// An AESV3 string or stream: a 16-byte IV, then AES-256-CBC with PKCS#7
/// padding. One too short to hold an IV and a block is empty.
fn aesv3_decrypt(key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    if data.len() < 32 || data.len() % 16 != 0 {
        return Vec::new();
    }
    let mut out = cbc_decrypt_no_pad(key, &data[..16], &data[16..]);
    if let Some(&pad) = out.last() {
        let pad = pad as usize;
        if (1..=16).contains(&pad)
            && out.len() >= pad
            && out[out.len() - pad..].iter().all(|b| *b as usize == pad)
        {
            out.truncate(out.len() - pad);
        }
    }
    out
}

fn decrypt_in_place(key: &[u8; 32], obj: &mut Object, metadata_encrypted: bool) {
    match obj {
        Object::String(bytes, _) => *bytes = aesv3_decrypt(key, bytes),
        Object::Array(items) => {
            for item in items {
                decrypt_in_place(key, item, metadata_encrypted);
            }
        }
        Object::Dictionary(dict) => {
            for (_, v) in dict.iter_mut() {
                decrypt_in_place(key, v, metadata_encrypted);
            }
        }
        Object::Stream(stream) => {
            // A cross-reference stream is never encrypted; metadata is not
            // when the dictionary says so.
            if stream.dict.type_is(b"XRef") {
                return;
            }
            for (_, v) in stream.dict.iter_mut() {
                decrypt_in_place(key, v, metadata_encrypted);
            }
            if stream.dict.type_is(b"Metadata") && !metadata_encrypted {
                return;
            }
            let plain = aesv3_decrypt(key, &stream.content);
            stream.set_content(plain);
        }
        _ => {}
    }
}

/// lopdf's per-object load filter: decrypt each top-level object, and keep
/// every object.
fn decrypt_filter(id: ObjectId, obj: &mut Object) -> Option<(ObjectId, Object)> {
    if let Ok(guard) = STATE.read() {
        if let Some(state) = guard.as_ref() {
            if id != state.encrypt_id && !state.compressed.contains(&id.0) {
                decrypt_in_place(&state.key, obj, state.metadata_encrypted);
            }
        }
    }
    Some((id, obj.clone()))
}

fn load_decrypted(path: &Path, state: State) -> Result<Document, String> {
    let _one = LOAD.lock().unwrap_or_else(|p| p.into_inner());
    *STATE.write().unwrap_or_else(|p| p.into_inner()) = Some(state);
    let loaded = Document::load_filtered(path, decrypt_filter);
    *STATE.write().unwrap_or_else(|p| p.into_inner()) = None;
    let mut doc = loaded.map_err(|e| format!("loading it decrypted: {e}"))?;
    doc.trailer.remove(b"Encrypt");
    Ok(doc)
}

// ── A cross-reference table cut short ─────────────────────────────────────

/// The file with its cross-reference table rebuilt from its objects, and how
/// many: `None` unless the file is cut short (no `%%EOF` after its last
/// `xref`) and holds a catalog.
fn rebuild_xref(bytes: &[u8]) -> Option<(Vec<u8>, usize)> {
    let tail = &bytes[bytes.len().saturating_sub(1024)..];
    if find(tail, b"%%EOF").is_some() {
        return None;
    }
    let body_end = rfind(bytes, b"\nxref")
        .map(|i| i + 1)
        .unwrap_or(bytes.len());
    let body = &bytes[..body_end];
    // Every `N G obj` that starts a line; the last of an id wins, as an
    // update's would.
    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();
    let mut at = 0;
    while let Some(i) = find(&body[at..], b" obj") {
        let end = at + i;
        at = end + 4;
        let Some((start, n, g)) = object_head(body, end) else {
            continue;
        };
        offsets.insert(n, (start, g));
    }
    let root = offsets.iter().find_map(|(n, (start, g))| {
        let rest = &body[*start..];
        let stop = find(rest, b"endobj").unwrap_or(rest.len());
        let obj = &rest[..stop];
        let catalog =
            find(obj, b"/Type/Catalog").is_some() || find(obj, b"/Type /Catalog").is_some();
        catalog.then_some((*n, *g))
    })?;
    let size = offsets.keys().max().copied().unwrap_or(0) + 1;
    let mut out = body.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
    for n in 0..size {
        match offsets.get(&n) {
            Some((off, g)) => out.extend_from_slice(format!("{off:010} {g:05} n\r\n").as_bytes()),
            None => out.extend_from_slice(b"0000000000 65535 f\r\n"),
        }
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {size} /Root {} {} R >>\nstartxref\n{xref_at}\n%%EOF\n",
            root.0, root.1
        )
        .as_bytes(),
    );
    Some((out, offsets.len()))
}

/// The object number, generation and start of the `N G` before ` obj` at
/// `end`, when they begin a line.
fn object_head(body: &[u8], end: usize) -> Option<(usize, u32, u16)> {
    let digits_back = |to: usize| {
        let mut i = to;
        while i > 0 && body[i - 1].is_ascii_digit() {
            i -= 1;
        }
        (i < to).then_some(i)
    };
    let g_start = digits_back(end)?;
    if g_start == 0 || body[g_start - 1] != b' ' {
        return None;
    }
    let n_start = digits_back(g_start - 1)?;
    if n_start > 0 && !matches!(body[n_start - 1], b'\n' | b'\r') {
        return None;
    }
    let n = std::str::from_utf8(&body[n_start..g_start - 1])
        .ok()?
        .parse()
        .ok()?;
    let g = std::str::from_utf8(&body[g_start..end])
        .ok()?
        .parse()
        .ok()?;
    Some((n_start, n, g))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}
