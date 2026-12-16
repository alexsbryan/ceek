// SPDX-License-Identifier: AGPL-3.0-or-later
//! `recipe validate` for a table of terms (`[[enrichment.ontology.tenures]]`,
//! `ontology::tenure::TenureDecl`, spec/ONTOLOGY.md §4.3). The holders are a
//! declared entity type with an identity; the table is pinned by a sha256;
//! every title has forms; `stated` compiles and has its `date` group; and a
//! bench's kinds are claim kinds about its subject, each field the one it
//! reads: the member a `ref` to the holders, the side a closed text field
//! holding `gives`. Unknown keys are refused at parse (`deny_unknown_fields`).
//! The table itself is read and checked by the build, beside the recipe.

use super::{AttrFamily, OntologyPolicies, TypeIndex, TypeKind};
use understanding_vocab::ontology::tenure::{BenchDecl, TenureDecl};

/// Every refusal of every declared tenure table.
pub(super) fn check(policies: &OntologyPolicies, errors: &mut Vec<String>) {
    let index = TypeIndex::from_policies(policies);
    for (n, t) in policies.derivation.tenures.iter().enumerate() {
        let mut fail = |m: String| errors.push(format!("tenures[{n}] ({}): {m}", t.table.path));
        one(&index, t, &mut fail);
    }
}

fn one(index: &TypeIndex<'_>, t: &TenureDecl, fail: &mut dyn FnMut(String)) {
    let sha = &t.table.sha256;
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        fail(format!("`table.sha256` {sha:?} is not a sha256"));
    }
    match index.get(&t.holder) {
        Some(h) if h.kind == TypeKind::Entity => {
            if index.effective_identity(&t.holder).is_empty() {
                fail(format!(
                    "`holder` `{}` declares no `identity`: a row's `{}` cannot name a record",
                    t.holder, t.holder_key
                ));
            }
        }
        _ => fail(format!(
            "`holder` `{}` is no declared entity type",
            t.holder
        )),
    }
    for (key, column) in [
        ("holder_key", &t.holder_key),
        ("role", &t.role),
        ("from", &t.from),
        ("to", &t.to),
        ("date", &t.date),
    ] {
        if column.trim().is_empty() {
            fail(format!("`{key}` is blank"));
        }
    }
    for title in &t.titles {
        if title.role.trim().is_empty() || title.forms.iter().all(|f| f.trim().is_empty()) {
            fail(format!(
                "title `{}` needs a role and at least one form",
                title.role
            ));
        }
    }
    if let Some(stated) = &t.stated {
        match regex::Regex::new(stated) {
            Ok(re) if re.capture_names().flatten().any(|g| g == "date") => {}
            Ok(_) => fail("`stated` has no group `date`".into()),
            Err(e) => fail(format!("`stated` does not compile: {e}")),
        }
    }
    if let Some(b) = &t.bench {
        bench(index, t, b, fail);
    }
}

fn bench(index: &TypeIndex<'_>, t: &TenureDecl, b: &BenchDecl, fail: &mut dyn FnMut(String)) {
    if !index
        .get(&b.subject)
        .is_some_and(|s| s.kind == TypeKind::Entity)
    {
        fail(format!(
            "`bench.subject` `{}` is no declared entity type",
            b.subject
        ));
    }
    let mut claim_kind = |key: &str, kind: &str| -> bool {
        match index.get(kind) {
            Some(c)
                if c.kind == TypeKind::Claim
                    && c.subject.as_deref() == Some(b.subject.as_str()) =>
            {
                true
            }
            _ => {
                fail(format!(
                    "`{key}` `{kind}` is no declared claim kind about `{}`",
                    b.subject
                ));
                false
            }
        }
    };
    let kinds = [
        claim_kind("bench.claim_kind", &b.claim_kind),
        claim_kind("bench.court", &b.court),
        claim_kind("bench.absent.claim_kind", &b.absent.claim_kind),
    ];
    let field = |kind: &str, name: &str| {
        index
            .effective_attributes(kind)
            .into_iter()
            .find(|a| a.name == name)
            .map(|a| a.family.clone())
    };
    let is_member = |f: Option<AttrFamily>| matches!(f, Some(AttrFamily::Ref { of }) if of == t.holder || index.is_a(&t.holder, &of));
    if kinds[0] {
        if !is_member(field(&b.claim_kind, &b.member)) {
            fail(format!(
                "`bench.member` `{}` is no `ref` field of `{}` to `{}`",
                b.member, b.claim_kind, t.holder
            ));
        }
        match field(&b.claim_kind, &b.side) {
            Some(AttrFamily::Text { values }) if values.contains(&b.gives) => {}
            Some(AttrFamily::Text { values }) if !values.is_empty() => fail(format!(
                "`bench.gives` {:?} is none of `{}.{}`'s values {values:?}",
                b.gives, b.claim_kind, b.side
            )),
            _ => fail(format!(
                "`bench.side` `{}` is no closed text field of `{}`",
                b.side, b.claim_kind
            )),
        }
    }
    if kinds[2] && !is_member(field(&b.absent.claim_kind, &b.absent.member)) {
        fail(format!(
            "`bench.absent.member` `{}` is no `ref` field of `{}` to `{}`",
            b.absent.member, b.absent.claim_kind, t.holder
        ));
    }
}
