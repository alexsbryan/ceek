// SPDX-License-Identifier: AGPL-3.0-or-later
//! The name this program was started as. The release ships it as `ceek`
//! (crates/ceek), a development build as `ceek-enrich`, and the messages in
//! this crate are written with the second: [`spell`] writes them with the
//! first where that is what the person typed, so a command a message prints
//! is one they can run.

/// The development binary's name, which every message is written with.
pub(crate) const DEV: &str = "ceek-enrich";

/// The name this program was started as (`ceek`, `ceek-enrich`).
pub(crate) fn name() -> String {
    std::env::args_os()
        .next()
        .and_then(|a| {
            std::path::Path::new(&a)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEV.to_string())
}

/// `text` with the program named as it was started.
pub(crate) fn spell(text: &str) -> String {
    spell_as(text, &name())
}

/// `text` with [`DEV`], where it stands as a word of its own, written as
/// `program`. Inside a path, a file name or a longer name it is left alone:
/// v0.1.0 replaced it everywhere, and so told everyone who ran `ceek` to
/// write `~/.config/ceek/models.toml` while it read
/// `~/.config/ceek-enrich/models.toml` (found 2026-12-20).
pub(crate) fn spell_as(text: &str, program: &str) -> String {
    let joins = |c: char| c.is_alphanumeric() || matches!(c, '/' | '\\' | '-' | '_' | '.');
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, _) in text.match_indices(DEV) {
        let end = at + DEV.len();
        let mut after = text[end..].chars();
        let joined_after = match after.next() {
            // A full stop ends a sentence, or starts a file's extension.
            Some('.') => after.next().is_some_and(char::is_alphanumeric),
            Some(c) => joins(c),
            None => false,
        };
        if joined_after || text[..at].chars().next_back().is_some_and(joins) {
            continue;
        }
        out.push_str(&text[from..at]);
        out.push_str(program);
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_spelt_as_started_and_a_path_is_left_as_it_is() {
        for (written, spelt) in [
            ("ceek-enrich install x", "ceek install x"),
            ("run `ceek-enrich guide`", "run `ceek guide`"),
            ("ceek-enrich: unknown verb", "ceek: unknown verb"),
            ("started by ceek-enrich.", "started by ceek."),
            (
                "Write /home/a/.config/ceek-enrich/models.toml, then `ceek-enrich guide`",
                "Write /home/a/.config/ceek-enrich/models.toml, then `ceek guide`",
            ),
            (
                "C:\\Users\\a\\ceek-enrich\\models.toml",
                "C:\\Users\\a\\ceek-enrich\\models.toml",
            ),
            ("ceek-enrich.toml", "ceek-enrich.toml"),
            ("/opt/ceek-enrich", "/opt/ceek-enrich"),
        ] {
            assert_eq!(spell_as(written, "ceek"), spelt);
            assert_eq!(spell_as(written, DEV), written);
        }
    }
}
