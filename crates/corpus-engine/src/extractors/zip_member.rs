// SPDX-License-Identifier: AGPL-3.0-or-later
//! A zip with one member, read by the extractor of its member (recipe
//! hardening, 2026-11-07). A downloaded `.zip` had reached `jsonl` and `csv`
//! as bytes: one read error, counted as "1 documents", exit 0 (ConvoKit,
//! FiNER). The member is unpacked once beside the archive, as `xml.rs`
//! unpacks a `.7z`, and the extractor reads it. A zip of several members is
//! refused by name, its members listed, unless `[acquire] member` names one
//! (operator Addition, 2026-11-07, second batch): then that member is
//! unpacked and read, and an unknown member is refused naming those present.

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::recipe::{AcquirerConfig, ExtractorConfig};

/// The `[acquire] member` a recipe names, on the two acquirers that leave a
/// file: `local_file` and `bulk_download`.
pub(crate) fn member_of(acquire: &AcquirerConfig) -> Option<&str> {
    match acquire {
        AcquirerConfig::LocalFile { member, .. } | AcquirerConfig::BulkDownload { member, .. } => {
            member.as_deref()
        }
        _ => None,
    }
}

/// `[acquire] members` (operator Addition, 2026-11-07, third batch): several
/// members read together as one folder.
pub(crate) fn members_of(acquire: &AcquirerConfig) -> Option<&[String]> {
    match acquire {
        AcquirerConfig::LocalFile { members, .. }
        | AcquirerConfig::BulkDownload { members, .. } => members.as_deref(),
        _ => None,
    }
}

/// The refusal of a recipe naming both `member` and `members`, or an empty
/// `members`.
pub(crate) fn check_selection(acquire: &AcquirerConfig) -> Result<()> {
    match (member_of(acquire), members_of(acquire)) {
        (Some(_), Some(_)) => Err(Error::Recipe(
            "[acquire] sets member and members: name one member, or several in members".into(),
        )),
        (None, Some([])) => Err(Error::Recipe(
            "[acquire] members is empty: name the members to read".into(),
        )),
        _ => Ok(()),
    }
}

/// Whether the ingest reads a zip through for `extract`: every extractor but
/// `wikipedia_jsonl`, which reads its zip itself, and a custom one, which
/// gets the bytes it registered for. Those two refuse a `member`.
pub(crate) fn reads_through(extract: &ExtractorConfig, member: Option<&str>) -> Result<bool> {
    let own = matches!(
        extract,
        ExtractorConfig::WikipediaJsonl { .. } | ExtractorConfig::Custom { .. }
    );
    match (own, member) {
        (true, Some(m)) => Err(Error::Recipe(format!(
            "[acquire] member = \"{m}\": this extractor reads the archive itself, so no \
             member is chosen for it"
        ))),
        (own, _) => Ok(!own),
    }
}

/// `path` itself unless it is a `.zip` file; the unpacked member `member`
/// names, or with none the zip's one file; an error naming the members
/// otherwise.
pub(crate) fn read_through(path: &Path, member: Option<&str>) -> Result<PathBuf> {
    let zip;
    let path = match member {
        Some(m) if path.is_dir() => {
            zip = zip_holding(path, m)?;
            zip.as_path()
        }
        _ => path,
    };
    let Some((archive, chosen)) = chosen_member(path, member)? else {
        return Ok(path.to_path_buf());
    };
    let dir = unzipped_dir(path);
    let dest = unpack(path, archive, chosen, &dir)?;
    let which = if member.is_some() {
        "the named member"
    } else {
        "its one member"
    };
    tracing::info!(archive = %path.display(), member = %dest.display(), "zip: read through {which}");
    eprintln!(
        "  zip: {} read through {which}, {}",
        path.display(),
        dest.display()
    );
    Ok(dest)
}

/// `<zip>.unzipped`, where a zip's members are unpacked.
fn unzipped_dir(path: &Path) -> PathBuf {
    path.with_file_name(format!(
        "{}.unzipped",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("archive")
    ))
}

/// The zip in the folder `dir` (a download of several files) holding
/// `member`: one zip, or the one zip of several that holds it.
fn zip_holding(dir: &Path, member: &str) -> Result<PathBuf> {
    let mut zips: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(Error::Io)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        })
        .collect();
    zips.sort();
    let holding: Vec<&PathBuf> = zips
        .iter()
        .filter(|z| chosen_member(z, Some(member)).is_ok())
        .collect();
    match (zips.as_slice(), holding.as_slice()) {
        ([], _) => Err(Error::Extraction(format!(
            "[acquire] member = \"{member}\" names a member of a zip, and {} holds no zip",
            dir.display()
        ))),
        ([only], []) => chosen_member(only, Some(member)).map(|_| only.clone()),
        (_, [one]) => Ok((*one).clone()),
        (_, []) => Err(Error::Extraction(format!(
            "[acquire] member = \"{member}\" is in none of the zips in {}",
            dir.display()
        ))),
        (_, several) => Err(Error::Extraction(format!(
            "[acquire] member = \"{member}\" is in {} zips in {}; one zip must hold it",
            several.len(),
            dir.display()
        ))),
    }
}

/// The members `members` names, unpacked together into a folder of their
/// own under `<zip>.unzipped` (one folder per set, so a set read before
/// never adds a file): the folder the extractor reads (third batch).
pub(crate) fn read_through_members(path: &Path, members: &[String]) -> Result<PathBuf> {
    use sha2::Digest;
    let mut sorted: Vec<&str> = members.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    let digest = sha2::Sha256::digest(sorted.join("\n").as_bytes());
    let tag: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    let dir = unzipped_dir(path).join(format!("members-{tag}"));
    for m in members {
        let (archive, chosen) = chosen_member(path, Some(m))?.ok_or_else(|| {
            Error::Extraction(format!(
                "[acquire] members names members of a zip, and {} is not a zip file",
                path.display()
            ))
        })?;
        unpack(path, archive, chosen, &dir)?;
    }
    eprintln!(
        "  zip: {} read through {} members, {}",
        path.display(),
        members.len(),
        dir.display()
    );
    Ok(dir)
}

/// The refusal [`read_through_members`] would make, without unpacking.
pub(crate) fn check_members(path: &Path, members: &[String]) -> Result<()> {
    for m in members {
        if chosen_member(path, Some(m))?.is_none() {
            return Err(Error::Extraction(format!(
                "[acquire] members names members of a zip, and {} is not a zip file",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Where a join's file `name` is found for records read from `source` (a
/// file or a folder), acquired as `acquired`: beside the records; else a
/// member of the acquired zip (or of a zip in the acquired folder), unpacked
/// beside them; else a file beside the zip or in the acquired folder, linked
/// beside them. The join reads it from beside the records (third batch).
pub(crate) fn place_sidecar(acquired: &Path, source: &Path, name: &str) -> Result<()> {
    let beside = if source.is_dir() {
        source.to_path_buf()
    } else {
        source.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let target = beside.join(name);
    if target.is_file() {
        return Ok(());
    }
    match sidecar(acquired, name)? {
        Sidecar::Member(zip) => {
            let (archive, chosen) = chosen_member(&zip, Some(name))?
                .ok_or_else(|| Error::Extraction(format!("{} is not a zip", zip.display())))?;
            unpack(&zip, archive, chosen, &beside)?;
        }
        Sidecar::File(file) => {
            std::fs::create_dir_all(&beside).map_err(Error::Io)?;
            if std::fs::hard_link(&file, &target).is_err() {
                std::fs::copy(&file, &target).map_err(Error::Io)?;
            }
        }
    }
    Ok(())
}

enum Sidecar {
    Member(PathBuf),
    File(PathBuf),
}

/// Where the join file `name` is, for a source acquired as `acquired`: a
/// member of the zip or of a zip in the folder, else a file in the folder or
/// beside the file. Refused by name when it is none of these.
pub(crate) fn check_sidecar(acquired: &Path, name: &str) -> Result<()> {
    sidecar(acquired, name).map(|_| ())
}

fn sidecar(acquired: &Path, name: &str) -> Result<Sidecar> {
    let folder = if acquired.is_dir() {
        acquired.to_path_buf()
    } else {
        acquired.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let zip = if acquired.is_dir() {
        zip_holding(acquired, name).ok()
    } else {
        chosen_member(acquired, Some(name))
            .ok()
            .flatten()
            .map(|_| acquired.to_path_buf())
    };
    if let Some(zip) = zip {
        return Ok(Sidecar::Member(zip));
    }
    let file = folder.join(name);
    if file.is_file() {
        return Ok(Sidecar::File(file));
    }
    Err(Error::Extraction(format!(
        "[[extract.join]] file = \"{name}\" is neither a member of the acquired zip nor a file \
         beside it in {}",
        folder.display()
    )))
}

/// Unpack `chosen` of `archive` (at `path`) into `dir`, once: a member
/// already there at its size is reused.
fn unpack(
    path: &Path,
    mut archive: zip::ZipArchive<std::fs::File>,
    (index, name, size): Member,
    dir: &Path,
) -> Result<PathBuf> {
    let base = Path::new(&name)
        .file_name()
        .ok_or_else(|| {
            Error::Extraction(format!(
                "{}: member `{name}` has no file name",
                path.display()
            ))
        })?
        .to_owned();
    let dest = dir.join(base);
    if std::fs::metadata(&dest).is_ok_and(|m| m.len() == size) {
        tracing::debug!(member = %dest.display(), "zip: member already unpacked");
        return Ok(dest);
    }
    std::fs::create_dir_all(dir).map_err(Error::Io)?;
    let part = dest.with_extension("part");
    {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| Error::Extraction(format!("{}: `{name}`: {e}", path.display())))?;
        let mut out = std::fs::File::create(&part).map_err(Error::Io)?;
        std::io::copy(&mut entry, &mut out).map_err(|e| {
            Error::Extraction(format!("{}: unpacking `{name}`: {e}", path.display()))
        })?;
    }
    std::fs::rename(&part, &dest).map_err(Error::Io)?;
    Ok(dest)
}

/// The refusal [`read_through`] would make of `path`, without unpacking:
/// `Ok(true)` for a zip it reads a member of, `Ok(false)` for a path that is
/// no zip and names no member.
pub(crate) fn check(path: &Path, member: Option<&str>) -> Result<bool> {
    if let Some(m) = member.filter(|_| path.is_dir()) {
        return zip_holding(path, m).map(|_| true);
    }
    chosen_member(path, member).map(|m| m.is_some())
}

type Member = (usize, String, u64);

/// `None` when `path` is not a `.zip` file and `member` is not set; else its
/// archive and the member to read, or an error naming why there is none.
fn chosen_member(
    path: &Path,
    member: Option<&str>,
) -> Result<Option<(zip::ZipArchive<std::fs::File>, Member)>> {
    let is_zip = path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return match member {
            None => Ok(None),
            Some(m) => Err(Error::Extraction(format!(
                "[acquire] member = \"{m}\" names a member of a zip, and {} is not a zip file",
                path.display()
            ))),
        };
    }
    let file = std::fs::File::open(path).map_err(Error::Io)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| Error::Extraction(format!("{} is not a readable zip: {e}", path.display())))?;
    let mut members = Vec::new();
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| Error::Extraction(format!("{}: member {i}: {e}", path.display())))?;
        let name = entry.name().to_string();
        // A directory entry and macOS's resource-fork shadow are not members.
        if entry.is_dir() || name.starts_with("__MACOSX/") {
            continue;
        }
        members.push((i, name, entry.size()));
    }
    if let Some(wanted) = member {
        return named(path, &members, wanted).map(|m| Some((archive, m)));
    }
    let member = match members.as_slice() {
        [one] => one.clone(),
        [] => {
            return Err(Error::Extraction(format!(
                "{} holds no file to read",
                path.display()
            )))
        }
        many => {
            let names: Vec<&str> = many.iter().take(5).map(|(_, n, _)| n.as_str()).collect();
            return Err(Error::Extraction(format!(
                "{} holds {} files ({}{}); name the one to read with [acquire] member",
                path.display(),
                many.len(),
                names.join(", "),
                if many.len() > 5 { ", ..." } else { "" }
            )));
        }
    };
    Ok(Some((archive, member)))
}

/// The member `wanted` names: by its path in the zip, else by a file name no
/// other member shares (ConvoKit's `supreme-corpus/utterances.jsonl` as
/// `utterances.jsonl`). Refused naming the members present when none or
/// several match.
fn named(path: &Path, members: &[Member], wanted: &str) -> Result<Member> {
    if let Some(m) = members.iter().find(|(_, n, _)| n == wanted) {
        return Ok(m.clone());
    }
    let by_name: Vec<&Member> = members
        .iter()
        .filter(|(_, n, _)| Path::new(n).file_name().and_then(|f| f.to_str()) == Some(wanted))
        .collect();
    let listed = |ms: &mut dyn Iterator<Item = &Member>| {
        let names: Vec<String> = ms.map(|(_, n, _)| n.clone()).collect();
        let shown = names
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if names.len() > 20 {
            format!("{shown}, and {} more", names.len() - 20)
        } else {
            shown
        }
    };
    match by_name.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(Error::Extraction(format!(
            "[acquire] member = \"{wanted}\" is not in {}; its members are: {}",
            path.display(),
            listed(&mut members.iter())
        ))),
        several => Err(Error::Extraction(format!(
            "[acquire] member = \"{wanted}\" matches {} members of {} ({}); name one by its path",
            several.len(),
            path.display(),
            listed(&mut several.iter().copied())
        ))),
    }
}

/// The member [`read_through`] would read of the zip at `path`, its name, and
/// for a csv member its header row, read from the archive without unpacking
/// (fourth batch: `validate` checks a records table's columns). `None` when
/// `path` is no zip.
pub(crate) fn member_header(
    path: &Path,
    member: Option<&str>,
) -> Result<Option<(String, Option<Vec<String>>)>> {
    let Some((mut archive, (i, name, _))) = chosen_member(path, member)? else {
        return Ok(None);
    };
    if !name.to_ascii_lowercase().ends_with(".csv") {
        return Ok(Some((name, None)));
    }
    let entry = archive
        .by_index(i)
        .map_err(|e| Error::Extraction(format!("{}: {name}: {e}", path.display())))?;
    let mut r = csv::Reader::from_reader(entry);
    let headers = r
        .headers()
        .map_err(|e| Error::Extraction(format!("{}: {name}: {e}", path.display())))?;
    Ok(Some((
        name,
        Some(headers.iter().map(String::from).collect()),
    )))
}
