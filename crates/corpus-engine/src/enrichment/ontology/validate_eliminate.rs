// SPDX-License-Identifier: AGPL-3.0-or-later
//! `recipe validate` for an elimination fold (`by = "eliminate"`,
//! `ontology::derived::EliminateFoldDecl`). The world is a document's
//! declared records, so the subjects' type (the derived attribute's) and the
//! values' type each have a metadata source; the derived attribute is a `ref`
//! to the values; every field the fold reads is a source field of the kind
//! that declares it, in the family the fold reads it as; and every `from`
//! path ends at the statements about a record (`^subject`). Each refusal names
//! what is wrong.

use std::collections::BTreeSet;

use super::super::derived::{EliminateFoldDecl, FoldDecl};
use super::super::{AttrDecl, AttrFamily, OntologyPolicies, SourceDecl, TypeIndex, TypeKind};
use super::ends_at_assigned_claim;

/// Every refusal of `fold`, which derives `target_type.target_attribute`.
pub(super) fn validate(
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    target_type: &str,
    target_attribute: &str,
    fold: &FoldDecl,
    errors: &mut Vec<String>,
) {
    let mut fail = |message: String| errors.push(format!("derived fold `{}`: {message}", fold.id));
    let Some(world) = fold.eliminate.as_ref() else {
        fail("uses `by = \"eliminate\"` but has no `eliminate` declaration".into());
        return;
    };
    if world.exactly != 1 {
        fail(format!(
            "`eliminate.exactly` is {}; only 1 is built: each subject holds exactly one value",
            world.exactly
        ));
    }
    for (role, ty) in [("subjects", target_type), ("values", world.values.as_str())] {
        match index.get(ty) {
            None => fail(format!("`values` names `{ty}`, which is no declared type")),
            Some(t) if !matches!(t.source, Some(SourceDecl::Metadata(_))) => fail(format!(
                "the world's {role} are the records a document declares, and `{ty}` has no \
                 metadata `source`"
            )),
            Some(_) => {}
        }
    }
    let refers_to_values = |a: &AttrDecl| matches!(&a.family, AttrFamily::Ref { of } if of == &world.values || index.is_a(&world.values, of));
    if let Some(attr) = index
        .effective_attributes(target_type)
        .into_iter()
        .find(|a| a.name == target_attribute)
    {
        if !refers_to_values(attr) {
            fail(format!(
                "the derived attribute `{target_type}.{target_attribute}` must be a `ref` to \
                 `{}`, the values",
                world.values
            ));
        }
    }
    claim_fields(policies, index, target_type, world, &mut fail);
    if let Some(count) = &world.count {
        let fields = [
            (count.n.as_str(), "count.n", "quantity"),
            (count.among.as_str(), "count.among", "text"),
        ];
        if let Some(kind) = claim_kind(
            policies,
            index,
            &count.claim_kind,
            &world.values,
            "count.claim_kind",
            &mut fail,
        ) {
            for (field, key, family) in fields {
                source_field(index, kind, field, key, family, &mut fail);
            }
        }
        match index
            .effective_attributes(target_type)
            .into_iter()
            .find(|a| a.name == count.subject_field)
        {
            None => fail(format!(
                "`count.subject_field` reads `{}`, which `{target_type}` does not declare",
                count.subject_field
            )),
            Some(a) if !matches!(a.family, AttrFamily::Text { .. }) => fail(format!(
                "`count.subject_field` `{}` must be `text`, not `{}`",
                count.subject_field,
                a.family.key()
            )),
            Some(_) => {}
        }
    }
    let declared = &policies.derivation.derived;
    match declared.exprs(&fold.id) {
        Ok(exprs)
            if !exprs.is_empty()
                && exprs
                    .iter()
                    .all(|e| ends_at_assigned_claim(declared, e, &mut Vec::new())) => {}
        Ok(_) => fail(
            "every eliminate `from` path must end at the statements about a record (`^subject`)"
                .into(),
        ),
        Err(error) => fail(error),
    }
}

/// The statements' kind and the fields of it the fold reads.
fn claim_fields(
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    target_type: &str,
    world: &EliminateFoldDecl,
    fail: &mut impl FnMut(String),
) {
    let Some(kind) = claim_kind(
        policies,
        index,
        &world.claim_kind,
        target_type,
        "claim_kind",
        fail,
    ) else {
        return;
    };
    if let Some(attr) = source_field(index, kind, &world.value, "value", "ref", fail) {
        if !matches!(&attr.family, AttrFamily::Ref { of } if of == &world.values || index.is_a(&world.values, of))
        {
            fail(format!(
                "`value` `{}` must be a `ref` to `{}`, the values",
                world.value, world.values
            ));
        }
    }
    let polarity = &world.polarity;
    if let Some(attr) = source_field(index, kind, &polarity.field, "polarity.field", "text", fail) {
        let closed: BTreeSet<&str> = match &attr.family {
            AttrFamily::Text { values } => values.iter().map(String::as_str).collect(),
            AttrFamily::Quantity { .. } | AttrFamily::Time { .. } | AttrFamily::Ref { .. } => {
                BTreeSet::new()
            }
        };
        if closed.is_empty() {
            fail(format!(
                "`polarity.field` `{}` must be closed `text` with declared values",
                polarity.field
            ));
        } else {
            let words = [
                ("is", Some(&polarity.is)),
                ("is_not", Some(&polarity.is_not)),
                ("one_of", polarity.one_of.as_ref()),
            ];
            let mut seen = BTreeSet::new();
            for (key, word) in words {
                let Some(word) = word else { continue };
                if !closed.contains(word.as_str()) {
                    fail(format!(
                        "`polarity.{key}` `{word}` is none of `{}`'s values",
                        polarity.field
                    ));
                }
                if !seen.insert(word.as_str()) {
                    fail(format!(
                        "`polarity.{key}` `{word}` is another fact kind's word too"
                    ));
                }
            }
        }
    }
    match (&polarity.one_of, &world.group) {
        (Some(_), None) => fail(
            "`polarity.one_of` needs `group`: the field whose value, with the value, makes \
             statements one disjunction"
                .into(),
        ),
        (None, Some(group)) => fail(format!(
            "`group` `{group}` groups one-of statements, and `polarity.one_of` names no word for them"
        )),
        (Some(_), Some(group)) => {
            source_field(index, kind, group, "group", "scalar", fail);
        }
        (None, None) => {}
    }
}

/// The declared claim kind `name` names, when it is one about `subject`.
fn claim_kind<'a>(
    policies: &'a OntologyPolicies,
    index: &TypeIndex<'_>,
    name: &str,
    subject: &str,
    key: &str,
    fail: &mut impl FnMut(String),
) -> Option<&'a super::super::OntologyTypeDecl> {
    let Some(kind) = policies.type_decl(name) else {
        fail(format!("`{key}` names `{name}`, which is no declared type"));
        return None;
    };
    if kind.kind != TypeKind::Claim {
        fail(format!("`{key}` names `{name}`, which is not a claim type"));
        return None;
    }
    if !kind
        .subject
        .as_deref()
        .is_some_and(|s| s == subject || index.is_a(s, subject))
    {
        fail(format!(
            "`{key}` `{name}` is about `{}`, not `{subject}`",
            kind.subject.as_deref().unwrap_or("nothing")
        ));
        return None;
    }
    Some(kind)
}

/// The source field `field` of `kind`, refused when `kind` does not declare
/// it, when a fold derives it, or when it is not of `family` (`scalar`: any
/// family but `ref`).
fn source_field<'a>(
    index: &TypeIndex<'a>,
    kind: &super::super::OntologyTypeDecl,
    field: &str,
    key: &str,
    family: &str,
    fail: &mut impl FnMut(String),
) -> Option<&'a AttrDecl> {
    let Some(attr) = index
        .effective_attributes(&kind.name)
        .into_iter()
        .find(|a| a.name == field)
    else {
        fail(format!(
            "`{key}` reads `{field}`, which `{}` does not declare",
            kind.name
        ));
        return None;
    };
    if attr.derived.is_some() {
        fail(format!(
            "`{key}` reads `{field}`, which is derived; the fold reads what the source says"
        ));
    }
    let fits = match family {
        "scalar" => !matches!(attr.family, AttrFamily::Ref { .. }),
        f => attr.family.key() == f,
    };
    if !fits {
        fail(format!(
            "`{key}` `{field}` must be {}, not `{}`",
            if family == "scalar" {
                "a text, quantity or time field".to_string()
            } else {
                format!("`{family}`")
            },
            attr.family.key()
        ));
    }
    Some(attr)
}

#[cfg(test)]
#[path = "validate_eliminate_tests.rs"]
mod tests;
