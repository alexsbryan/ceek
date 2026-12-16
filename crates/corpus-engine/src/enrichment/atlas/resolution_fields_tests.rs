// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

#[test]
fn company_names_match_across_short_names_initials_and_renames_but_not_suffixes() {
    assert!(same_company("3M", "3M Company and Subsidiaries"));
    assert!(same_company("AMD", "Advanced Micro Devices, Inc."));
    assert!(same_company(
        "Coca-Cola",
        "THE COCA-COLA COMPANY AND SUBSIDIARIES"
    ));
    assert!(same_company("Walmart", "Wal-Mart Stores, Inc."));
    assert!(!same_company(
        "PG&E Corporation",
        "PACIFIC GAS AND ELECTRIC COMPANY"
    ));
    assert!(same_company("PG&E Corporation", "PG&E CORPORATION"));
    assert!(!same_company("Amcor", "Bemis Company, Inc."));
}

#[test]
fn amounts_carry_their_rounding() {
    let (a, h) = amount("2,199.7", 1e6).unwrap();
    assert!((a - 2_199_700_000.0).abs() < 1.0 && (h - 50_000.0).abs() < 1e-6);
    let (b, hb) = amount("2,199,728", 1e3).unwrap();
    assert!(hb < h && (a - b).abs() <= h);
    assert_eq!(amount("-31", 1e6).unwrap().0, -31e6);
}

#[test]
fn a_figure_is_spelt_as_its_quote_prints_it() {
    assert_eq!(
        as_printed(".01", "Common stock, $0.01 par value").as_deref(),
        Some("0.01")
    );
    assert_eq!(
        as_printed("0.01", "Common stock, $.01 par value").as_deref(),
        Some(".01")
    );
    assert_eq!(as_printed("1,285", "Provision 612 1,285"), None);
}

#[test]
fn the_attributable_row_is_kept_when_two_rows_disagree() {
    let re = regex::Regex::new("(?i)attributable").unwrap();
    let labels = vec![
        "Net income ".to_string(),
        "Net income attributable to 3M ".to_string(),
    ];
    assert_eq!(
        preferred(&labels, &[(5_791e6, 5e5), (5_777e6, 5e5)], &re),
        Some(vec![false, true])
    );
    // Agreeing figures, or no label to prefer: nothing decided.
    assert_eq!(
        preferred(&labels, &[(5_777e6, 5e5), (5_777e6, 5e5)], &re),
        None
    );
    let plain = vec!["Net income ".to_string(), "Net earnings ".to_string()];
    assert_eq!(preferred(&plain, &[(1.0, 0.5), (3.0, 0.5)], &re), None);
}

fn sec_scales() -> ScalesDecl {
    ScalesDecl {
        field: "scale".into(),
        value: "value".into(),
        by: "unit".into(),
        headers: vec![
            crate::enrichment::ontology::ScaleHeaderDecl {
                pattern: r"(?i)\bshares\s+in\s+thousands\b".into(),
                value: "thousands".into(),
                units: vec!["shares".into()],
            },
            crate::enrichment::ontology::ScaleHeaderDecl {
                pattern: r"(?i)\bin\s+millions\b|\(\s*(?:dollars\s+)?millions\b".into(),
                value: "millions".into(),
                units: vec![],
            },
        ],
        within: Some("filing_id".into()),
        ..ScalesDecl::default()
    }
}

#[test]
fn a_page_s_first_header_for_a_unit_is_its_scale() {
    let decl = sec_scales();
    let s = Scales {
        decl: &decl,
        headers: decl
            .headers
            .iter()
            .map(|h| {
                (
                    Regex::new(&h.pattern).unwrap(),
                    h.value.as_str(),
                    h.units.as_slice(),
                )
            })
            .collect(),
    };
    let page = "Consolidated Statements of Operations\n(Dollars in millions, except per share data; shares in thousands)\n";
    assert_eq!(page_scale(&s, page, "USD"), Some("millions"));
    assert_eq!(page_scale(&s, page, "shares"), Some("thousands"));
    assert_eq!(
        page_scale(
            &s,
            "Note 2 – Goodwill\nBalance at January 1, 2015 $5,119\n",
            "USD"
        ),
        None
    );
}

#[test]
fn a_page_stating_no_scale_takes_its_filing_s_and_says_so() {
    let decl = sec_scales();
    let s = Scales {
        decl: &decl,
        headers: decl
            .headers
            .iter()
            .map(|h| {
                (
                    Regex::new(&h.pattern).unwrap(),
                    h.value.as_str(),
                    h.units.as_slice(),
                )
            })
            .collect(),
    };
    let content = "Balance at January 1, 2015 $2,131 $961 $1,566 $461 $5,119".to_string();
    let mut claim = ClaimSketch {
        attributes: serde_json::Map::new(),
        claim_kind: Some("reported_value".into()),
        subject: None,
        scope: None,
        content: content.clone(),
        discourse_act: crate::enrichment::pipeline::atlas::DiscourseAct::Assert,
        epistemic_status: crate::enrichment::pipeline::atlas::EpistemicStatus::Attributed,
        attributed_to: None,
        anchor: content.clone(),
        quotable_excerpt: Some(content),
    };
    claim
        .attributes
        .insert("value".into(), Value::String("5,119".into()));
    claim
        .attributes
        .insert("unit".into(), Value::String("USD".into()));
    let page = "Note 2 – Goodwill\nBalance at January 1, 2015 $2,131 $961 $1,566 $461 $5,119\n";
    assert!(
        read_scale(&s, &claim, page, None).is_err(),
        "no filing scale: refused, as before"
    );
    let filing = ("millions".to_string(), 40, 41);
    let (v, how) = read_scale(&s, &claim, page, Some(&filing)).unwrap();
    assert_eq!(v, "millions");
    assert!(how["by"].as_str().unwrap().contains("40 of the 41 pages"));
}

#[test]
fn a_header_naming_two_scales_binds_each_to_its_own_unit() {
    // Costco's statements: "(amounts in millions, except per share data; shares in 000's)".
    let decl = ScalesDecl {
        field: "scale".into(),
        value: "value".into(),
        by: "unit".into(),
        headers: vec![
            crate::enrichment::ontology::ScaleHeaderDecl {
                pattern: r"(?i)\bshares\s+in\s+(?:thousands\b|000.?s\b)".into(),
                value: "thousands".into(),
                units: vec!["shares".into()],
            },
            crate::enrichment::ontology::ScaleHeaderDecl {
                pattern: r"(?i)\bin\s+thousands\b|\bin\s+000.?s\b".into(),
                value: "thousands".into(),
                units: vec![],
            },
            crate::enrichment::ontology::ScaleHeaderDecl {
                pattern: r"(?i)\bin\s+millions\b".into(),
                value: "millions".into(),
                units: vec![],
            },
        ],
        ..ScalesDecl::default()
    };
    let s = Scales {
        decl: &decl,
        headers: decl
            .headers
            .iter()
            .map(|h| {
                (
                    Regex::new(&h.pattern).unwrap(),
                    h.value.as_str(),
                    h.units.as_slice(),
                )
            })
            .collect(),
    };
    let page = "CONSOLIDATED STATEMENTS OF INCOME\n(amounts in millions, except per share data; shares in 000's)\nNet income attributable to Costco $ 3,659 $ 3,134\nBasic 439,755 438,515\n";
    assert_eq!(page_scale(&s, page, "USD"), Some("millions"));
    assert_eq!(page_scale(&s, page, "shares"), Some("thousands"));
    let content = "Net income attributable to Costco $ 3,659 $ 3,134".to_string();
    let mut claim = ClaimSketch {
        attributes: serde_json::Map::new(),
        claim_kind: Some("reported_value".into()),
        subject: None,
        scope: None,
        content: content.clone(),
        discourse_act: crate::enrichment::pipeline::atlas::DiscourseAct::Assert,
        epistemic_status: crate::enrichment::pipeline::atlas::EpistemicStatus::Attributed,
        attributed_to: None,
        anchor: content.clone(),
        quotable_excerpt: Some(content),
    };
    claim
        .attributes
        .insert("value".into(), Value::String("3,659".into()));
    claim
        .attributes
        .insert("unit".into(), Value::String("USD".into()));
    assert_eq!(read_scale(&s, &claim, page, None).unwrap().0, "millions");
    claim
        .attributes
        .insert("unit".into(), Value::String("shares".into()));
    claim
        .attributes
        .insert("value".into(), Value::String("439,755".into()));
    claim.content = "Basic 439,755 438,515".into();
    assert_eq!(read_scale(&s, &claim, page, None).unwrap().0, "thousands");
}
