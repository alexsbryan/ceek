// SPDX-License-Identifier: AGPL-3.0-or-later
//! What `guide` offers before its numbered steps when there is no models
//! file: the sample that ships already read, in two commands that need no
//! model. A newcomer with nothing set up installs it from the layers inside
//! this program and asks it a typed question, and sees a real answer with
//! its quotes and citation tokens, before choosing any model.
//!
//! It only writes the commands; it installs nothing. Who read the sample and
//! when is said with it, from the program's own table of what it ships
//! (`corpus_engine::recipe_source::ShippedRead`), since that reader was not
//! the user's. With a models file the guide is as it was: its steps then
//! lead to a record the user's own models read.

use serde_json::{Value, json};

use crate::full_install::ModelsView;

/// The sample that ships already read. `wessex-hoard-doc` is the same sample
/// unread: the one the user's own reader reads (`guide::SAMPLE`).
pub(crate) const READ_SAMPLE: &str = "wessex-hoard-read";

/// The offer: a title, what it is, the commands, and what comes after them,
/// written with the development binary's name as the guide's steps are (the
/// guide respells them for the program running).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FirstLook {
    pub title: String,
    pub lines: Vec<String>,
    pub commands: Vec<String>,
    pub after: Vec<String>,
}

impl FirstLook {
    pub(crate) fn json(&self) -> Value {
        json!({
            "title": self.title,
            "detail": self.lines,
            "commands": self.commands,
            "after": self.after,
        })
    }

    /// Every text in it, for the guide to respell.
    pub(crate) fn texts_mut(&mut self) -> impl Iterator<Item = &mut String> {
        self.lines
            .iter_mut()
            .chain(self.commands.iter_mut())
            .chain(self.after.iter_mut())
    }
}

/// The offer for this machine: `None` when a models file exists, or when
/// this program ships no read sample. `records` are the installed records,
/// each with whether it holds a graph.
pub(crate) fn look(view: &ModelsView, records: &[(String, bool)]) -> Option<FirstLook> {
    if view.exists {
        return None;
    }
    let read = corpus_engine::recipe_source::default_source().shipped_read(READ_SAMPLE)?;
    let ask = format!("ceek-enrich ask {} --query '{}'", read.id, read.typed_query);
    let by = format!(
        "read by {} on {}, not by a model of yours",
        read.reader, read.read_on
    );
    let after = vec![
        "The answer is the record's own rows, each with the words it rests on and a citation \
         token. A question in plain words, a search by meaning and a record of your own \
         documents need models you name: the steps below."
            .to_string(),
    ];
    let installed = records.iter().any(|(id, graph)| id == read.id && *graph);
    Some(if installed {
        FirstLook {
            title: "Start here: ask the sample that is already read, with no model".to_string(),
            lines: vec![format!(
                "{} is installed: twenty short documents about one coin hoard, {by}. Ask it \
                 \"{}\", written as a typed query, which needs no model:",
                read.id, read.question
            )],
            commands: vec![ask],
            after,
        }
    } else {
        FirstLook {
            title: "Start here: an answer in under a minute, with no model".to_string(),
            lines: vec![format!(
                "A sample that is already read ships inside this program: twenty short \
                 documents about one coin hoard, {by}. Install it (no model is called), then \
                 ask it \"{}\", written as a typed query, which needs no model either:",
                read.question
            )],
            commands: vec![format!("ceek-enrich install {}", read.id), ask],
            after,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_models_file_offers_the_install_and_the_typed_question() {
        let first = look(&ModelsView::default(), &[]).expect("the read sample ships");
        assert_eq!(first.commands.len(), 2, "{first:?}");
        assert_eq!(first.commands[0], "ceek-enrich install wessex-hoard-read");
        let query = first.commands[1]
            .strip_prefix("ceek-enrich ask wessex-hoard-read --query '")
            .and_then(|q| q.strip_suffix('\''))
            .expect("the ask command, its query in single quotes");
        // The query pastes into a shell as one word and reads as JSON.
        assert!(!query.contains('\''), "{query}");
        let typed: Value = serde_json::from_str(query).expect("the typed query is JSON");
        assert_eq!(typed["target_type"], "coin");
        // Who read it is said, since it was not the user's model.
        let said = first.lines.join("\n");
        assert!(
            said.contains("read by qwen/qwen4-35b-a3b on 2026-12-20, not by a model of yours"),
            "{said}"
        );
    }

    #[test]
    fn once_installed_only_the_question_is_offered() {
        let records = [(READ_SAMPLE.to_string(), true)];
        let first = look(&ModelsView::default(), &records).expect("offered");
        assert_eq!(first.commands.len(), 1, "{first:?}");
        assert!(first.commands[0].starts_with("ceek-enrich ask wessex-hoard-read --query '"));
        // An index with no graph yet is not an installed read.
        let half = [(READ_SAMPLE.to_string(), false)];
        assert_eq!(
            look(&ModelsView::default(), &half).unwrap().commands.len(),
            2
        );
    }

    #[test]
    fn with_a_models_file_the_guide_is_as_it_was() {
        let view = ModelsView {
            exists: true,
            ..Default::default()
        };
        assert_eq!(look(&view, &[]), None);
    }
}
