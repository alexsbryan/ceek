// SPDX-License-Identifier: AGPL-3.0-or-later
//! A mail's people and date as fields a filter can hold: `from_name`,
//! `from_address`, `to_names`, `to_addresses`, `cc_names`, `cc_addresses`,
//! `bcc_names`, `bcc_addresses` (lists), `recipient_count` (the people in
//! To, Cc and Bcc, so a filter can set a broadcast apart from a note to one
//! person) and `sent` (ISO 8601 in the sender's own offset), beside the
//! header text kept as written.
//!
//! Why: the door's `documents` filters and groups a record's documents by
//! their fields (`ceek-enrich` gather.rs). Over one mailbox (work-mail,
//! Causholli, 601 documents, 2026-12-11) the header text answered neither
//! "what came in during October" (`Mon, 1 Oct 2001 08:57:59 -0800` orders
//! as text, so a date range kept none of 601) nor "who do I write to most"
//! (`to` was one string per message: 221 "distinct" recipients, the owner
//! under two values, 225 and 36, as a header and as a quoted copy's name).
//! Names stay as written ("Causholli, Monika"): which written names are one
//! person is the owner's ruling, not this parser's guess.

use serde_json::{json, Value};

/// The names and addresses one address field writes, in order, each once.
pub fn parties(field: &str) -> (Vec<String>, Vec<String>) {
    let mut names: Vec<String> = Vec::new();
    let mut addresses: Vec<String> = Vec::new();
    let field = field.trim();
    if field.is_empty() || field == "null" {
        return (names, addresses);
    }
    // Outlook's quoted headers separate people with `;` and keep a comma
    // inside a name ("Perez, Eugenio; Allan, David").
    let groups: Vec<&str> = if field.contains(';') {
        field.split(';').collect()
    } else {
        vec![field]
    };
    for g in groups {
        let g = g.trim();
        let entries: Vec<String> = if g.contains('<') {
            // Each person is closed by its `<...>`; a name may hold a comma.
            g.split_inclusive('>').map(str::to_string).collect()
        } else if g.contains('@') {
            g.split(',').map(str::to_string).collect()
        } else {
            // A name alone, its comma the family-given order's.
            vec![g.to_string()]
        };
        for e in entries {
            let e = e.trim().trim_start_matches(',').trim();
            if e.is_empty() {
                continue;
            }
            let (name, address) = match (e.find('<'), e.rfind('>')) {
                (Some(o), Some(c)) if o < c => (&e[..o], Some(&e[o + 1..c])),
                _ if e.contains('@') && !e.contains(' ') => ("", Some(e)),
                _ => (e, None),
            };
            let name = name
                .trim()
                .trim_matches('"')
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            // The name beside an MTA placeholder is what the export left of
            // the real one: Kim Ward's sent mail reads `houston
            // <.ward@enron.com>` for "Ward, Kim S (Houston)" (1,171 files in
            // the desk's 16 mailboxes, 634 of them ward-k), so it names no one
            // and the resolved header (X-From) stands in.
            let placeholder = address.is_some_and(|a| a.trim().starts_with('.'));
            if !placeholder
                && !name.is_empty()
                && name != "null"
                && name != "e-mail"
                && !names.contains(&name)
            {
                names.push(name);
            }
            // An MTA placeholder (`<.addison@enron.com>`) or an X.500 path
            // (`</O=ENRON/OU=NA/...>`) is no address.
            if let Some(a) = address.map(|a| a.trim().to_lowercase()) {
                if a.contains('@') && !a.starts_with('.') && !addresses.contains(&a) {
                    addresses.push(a);
                }
            }
        }
    }
    (names, addresses)
}

/// Write the queryable fields into a mail document's `metadata` from its
/// `from`, `to`, `cc`, `bcc` and `date` as already written there. `resolved`
/// gives a field's resolved header (X-From, X-To, ...) whose names stand in
/// when the field itself names nobody.
pub fn queryable(metadata: &mut Value, resolved: &[(&str, Option<&str>)]) {
    let mut recipients = 0;
    for key in ["from", "to", "cc", "bcc"] {
        let written = metadata[key].as_str().unwrap_or_default().to_string();
        let (mut names, addresses) = parties(&written);
        if names.is_empty() {
            if let Some((_, Some(r))) = resolved.iter().find(|(k, _)| *k == key) {
                names = parties(r).0;
            }
        }
        if key == "from" {
            if let Some(n) = names.first() {
                metadata["from_name"] = json!(n);
            }
            if let Some(a) = addresses.first() {
                metadata["from_address"] = json!(a);
            }
        } else {
            // A person written by name, by address or both counts once.
            recipients += names.len().max(addresses.len());
            metadata[format!("{key}_names")] = json!(names);
            metadata[format!("{key}_addresses")] = json!(addresses);
        }
    }
    metadata["recipient_count"] = json!(recipients);
    if let Some(d) = super::email_embedded::rfc2822(metadata["date"].as_str()) {
        metadata["sent"] = json!(d.format("%Y-%m-%dT%H:%M:%S%:z").to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> (Vec<String>, Vec<String>) {
        parties(s)
    }

    #[test]
    fn a_header_list_keeps_each_name_with_its_comma_and_address() {
        assert_eq!(
            p(
                r#""Causholli, Monika" <Monika.Causholli@enron.com>, "Allan, David" <david.allan@enron.com>"#
            ),
            (
                vec!["Causholli, Monika".into(), "Allan, David".into()],
                vec![
                    "monika.causholli@enron.com".into(),
                    "david.allan@enron.com".into()
                ]
            )
        );
    }

    #[test]
    fn a_quoted_copys_names_split_at_semicolons_and_a_lone_name_is_one_person() {
        assert_eq!(
            p("Perez, Eugenio; Allan, David").0,
            vec!["Perez, Eugenio".to_string(), "Allan, David".to_string()]
        );
        assert_eq!(
            p("Causholli, Monika"),
            (vec!["Causholli, Monika".into()], vec![])
        );
    }

    #[test]
    fn bare_addresses_split_at_commas_and_placeholders_are_no_address() {
        assert_eq!(
            p("a@x.com, B@y.com").1,
            vec!["a@x.com".to_string(), "b@y.com".to_string()]
        );
        assert_eq!(p("e-mail <.addison@enron.com>"), (vec![], vec![]));
        assert_eq!(
            p("Causholli, Monika </O=ENRON/OU=NA/CN=RECIPIENTS/CN=MCAUSHO>"),
            (vec!["Causholli, Monika".into()], vec![])
        );
        assert_eq!(p("null"), (vec![], vec![]));
    }

    #[test]
    fn queryable_fields_are_written_with_the_sent_date_in_iso() {
        let mut m = json!({
            "from": "monika.causholli@enron.com",
            "to": r#""Perez, Eugenio" <eugenio.perez@enron.com>"#,
            "cc": null,
            "date": "Mon, 15 Oct 2001 11:02:03 -0700 (PDT)",
        });
        queryable(
            &mut m,
            &[(
                "from",
                Some("Causholli, Monika </O=ENRON/OU=NA/CN=RECIPIENTS/CN=MCAUSHO>"),
            )],
        );
        assert_eq!(m["from_name"], "Causholli, Monika");
        assert_eq!(m["from_address"], "monika.causholli@enron.com");
        assert_eq!(m["to_names"], json!(["Perez, Eugenio"]));
        assert_eq!(m["cc_names"], json!([]));
        assert_eq!(m["sent"], "2001-10-15T11:02:03-07:00");
    }

    #[test]
    fn a_name_beside_a_placeholder_address_gives_way_to_the_resolved_header() {
        // ward-k/sent_items/762.: the From line the export wrote, and X-From.
        assert_eq!(p("houston <.ward@enron.com>"), (vec![], vec![]));
        let mut m = json!({
            "from": "houston <.ward@enron.com>",
            "to": "e..dickson@enron.com, gerald.nemec@enron.com",
        });
        queryable(
            &mut m,
            &[(
                "from",
                Some("Ward, Kim S (Houston) </O=ENRON/OU=NA/CN=RECIPIENTS/CN=KWARD>"),
            )],
        );
        assert_eq!(m["from_name"], "Ward, Kim S (Houston)");
        assert!(m.get("from_address").is_none());
    }

    #[test]
    fn the_recipient_count_counts_each_person_once_across_to_cc_and_bcc() {
        let mut m = json!({
            "from": "a@x.com",
            "to": r#""Perez, Eugenio" <eugenio.perez@enron.com>, b@x.com"#,
            "cc": "Allan, David; Thakkar, Ami",
            "bcc": null,
        });
        queryable(&mut m, &[]);
        assert_eq!(m["recipient_count"], 4);
        let mut alone = json!({ "from": "a@x.com", "to": null });
        queryable(&mut alone, &[]);
        assert_eq!(alone["recipient_count"], 0);
    }
}
