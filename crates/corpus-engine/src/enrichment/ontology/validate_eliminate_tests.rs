// SPDX-License-Identifier: AGPL-3.0-or-later
//! `recipe validate` over an elimination fold: the declaration as written
//! passes and prints its side of RESOLVE, and each refusal names what is
//! wrong, one red input each. Parcels and couriers: no domain is the code's.

use crate::enrichment::ontology::{validate_block, OntologyValidation};
use crate::recipe_ontology::OntologyBlock;

/// Parcels declared in three lists, couriers in one; a statement that a
/// courier carries, lacks or is one of a leg's carriers of a parcel; a
/// statement of how many parcels (of a list, or in all) a courier carries.
pub(crate) const WORLD: &str = r#"
[[types]]
name = "parcel"
kind = "entity"
identity_criterion = "The same parcel in the same run."
identity = ["name"]
attributes = [
  { name = "name", type = "text" },
  { name = "list", type = "text" },
  { name = "carrier", type = "ref", of = "courier", derived = "parcel_carrier" },
]
source = { metadata = ["crates", "tubes", "sacks"], attributes = { name = "value", list = "field" } }

[[types]]
name = "courier"
kind = "entity"
identity_criterion = "The same courier in the same run."
identity = ["name"]
attributes = [{ name = "name", type = "text" }]
source = { metadata = ["couriers"], attributes = { name = "value" } }

[[types]]
name = "carrying"
kind = "claim"
force = "assertive"
subject = "parcel"
attributes = [
  { name = "courier", type = "ref", of = "courier" },
  { name = "said", type = "text", values = ["carries", "lacks", "one of"] },
  { name = "leg", type = "text" },
]

[[types]]
name = "load"
kind = "claim"
force = "assertive"
subject = "courier"
attributes = [
  { name = "parcels", type = "quantity" },
  { name = "of_list", type = "text" },
]

[[folds]]
id = "parcel_carrier"
by = "eliminate"
from = ["^subject"]

[folds.eliminate]
claim_kind = "carrying"
value = "courier"
values = "courier"
polarity = { field = "said", is = "carries", is_not = "lacks", one_of = "one of" }
group = "leg"
exactly = 1
count = { claim_kind = "load", n = "parcels", among = "of_list", subject_field = "list", whole = "parcel" }
"#;

fn validate(declaration: &str) -> OntologyValidation {
    let block = OntologyBlock {
        version: 1,
        body: toml::from_str(declaration).unwrap_or_else(|e| panic!("{e}\n{declaration}")),
    };
    validate_block(&block)
}

/// `WORLD` with `from` replaced by `to`, which must be in it.
fn with(from: &str, to: &str) -> String {
    assert!(WORLD.contains(from), "{from:?} is not in the world");
    WORLD.replacen(from, to, 1)
}

fn refused(declaration: &str, says: &str) {
    let v = validate(declaration);
    assert!(
        v.errors.iter().any(|e| e.contains(says)),
        "{says:?} not in {:?}",
        v.errors
    );
}

#[test]
fn an_elimination_fold_validates_and_runs_after_resolve() {
    let v = validate(WORLD);
    assert!(v.errors.is_empty(), "{:?}", v.errors);
    let notes = v.notes.join("\n");
    assert!(
        notes.contains(
            "derived: parcel.carrier ← fold `parcel_carrier` by `eliminate`, after RESOLVE: the claims about it"
        ),
        "{notes}"
    );
}

#[test]
fn an_unknown_key_in_the_declaration_is_refused_at_load() {
    for (from, to) in [
        ("exactly = 1\n", "exactly = 1\nclosure = \"load\"\n"),
        (
            "one_of = \"one of\" }",
            "one_of = \"one of\", maybe = \"x\" }",
        ),
        ("whole = \"parcel\" }", "whole = \"parcel\", per = \"x\" }"),
    ] {
        let declaration = with(from, to);
        assert!(
            toml::from_str::<crate::enrichment::ontology::OntologyV1>(&declaration).is_err(),
            "{to:?} loaded"
        );
    }
}

#[test]
fn the_world_s_types_and_target_are_refused_by_name() {
    refused(
        &with("values = \"courier\"", "values = \"van\""),
        "`values` names `van`, which is no declared type",
    );
    refused(
        &with(
            "source = { metadata = [\"couriers\"], attributes = { name = \"value\" } }\n",
            "",
        ),
        "the world's values are the records a document declares, and `courier` has no metadata `source`",
    );
    refused(
        &with(
            "source = { metadata = [\"crates\", \"tubes\", \"sacks\"], attributes = { name = \"value\", list = \"field\" } }\n",
            "",
        ),
        "the world's subjects are the records a document declares, and `parcel` has no metadata `source`",
    );
    refused(
        &with(
            "{ name = \"carrier\", type = \"ref\", of = \"courier\", derived",
            "{ name = \"carrier\", type = \"text\", derived",
        ),
        "the derived attribute `parcel.carrier` must be a `ref` to `courier`",
    );
    refused(
        &with("exactly = 1", "exactly = 2"),
        "`eliminate.exactly` is 2; only 1 is built",
    );
    refused(
        &with("by = \"eliminate\"\n", "by = \"agree\"\n"),
        "has `eliminate` data but `by` is `agree`",
    );
    refused(
        &with("from = [\"^subject\"]", "from = [\"document\"]"),
        "every eliminate `from` path must end at the statements about a record",
    );
}

#[test]
fn the_statements_kind_and_fields_are_refused_by_name() {
    refused(
        &with("claim_kind = \"carrying\"", "claim_kind = \"hauling\""),
        "`claim_kind` names `hauling`, which is no declared type",
    );
    refused(
        &with("claim_kind = \"carrying\"", "claim_kind = \"load\""),
        "`claim_kind` `load` is about `courier`, not `parcel`",
    );
    refused(
        &with("claim_kind = \"carrying\"", "claim_kind = \"courier\""),
        "`claim_kind` names `courier`, which is not a claim type",
    );
    refused(
        &with("value = \"courier\"", "value = \"vehicle\""),
        "`value` reads `vehicle`, which `carrying` does not declare",
    );
    refused(
        &with("value = \"courier\"", "value = \"leg\""),
        "`value` `leg` must be `ref`, not `text`",
    );
}

#[test]
fn the_polarity_must_be_a_closed_field_holding_its_words() {
    refused(
        &with("field = \"said\"", "field = \"leg\""),
        "`polarity.field` `leg` must be closed `text` with declared values",
    );
    refused(
        &with("field = \"said\"", "field = \"courier\""),
        "`polarity.field` `courier` must be `text`, not `ref`",
    );
    refused(
        &with("is_not = \"lacks\"", "is_not = \"never\""),
        "`polarity.is_not` `never` is none of `said`'s values",
    );
    refused(
        &with("is_not = \"lacks\"", "is_not = \"carries\""),
        "`polarity.is_not` `carries` is another fact kind's word too",
    );
}

#[test]
fn a_group_goes_with_one_of_and_is_a_field_of_the_statements() {
    refused(
        &with("group = \"leg\"\n", ""),
        "`polarity.one_of` needs `group`",
    );
    refused(
        &with(", one_of = \"one of\" }", " }"),
        "`group` `leg` groups one-of statements, and `polarity.one_of` names no word for them",
    );
    refused(
        &with("group = \"leg\"", "group = \"turn\""),
        "`group` reads `turn`, which `carrying` does not declare",
    );
    refused(
        &with("group = \"leg\"", "group = \"courier\""),
        "`group` `courier` must be a text, quantity or time field, not `ref`",
    );
}

#[test]
fn count_fields_of_the_wrong_kind_or_family_are_refused() {
    refused(
        &with(
            "count = { claim_kind = \"load\"",
            "count = { claim_kind = \"carrying\"",
        ),
        "`count.claim_kind` `carrying` is about `parcel`, not `courier`",
    );
    refused(
        &with("n = \"parcels\"", "n = \"of_list\""),
        "`count.n` `of_list` must be `quantity`, not `text`",
    );
    refused(
        &with("among = \"of_list\"", "among = \"parcels\""),
        "`count.among` `parcels` must be `text`, not `quantity`",
    );
    refused(
        &with("subject_field = \"list\"", "subject_field = \"shelf\""),
        "`count.subject_field` reads `shelf`, which `parcel` does not declare",
    );
    refused(
        &with("subject_field = \"list\"", "subject_field = \"carrier\""),
        "`count.subject_field` `carrier` must be `text`, not `ref`",
    );
}
