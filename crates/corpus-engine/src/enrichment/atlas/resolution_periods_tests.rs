// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::BTreeMap;

use super::*;

fn ends(dates: &[&str]) -> BTreeMap<i64, usize> {
    let mut m = BTreeMap::new();
    for d in dates {
        *m.entry(day_number(d).unwrap()).or_default() += 1;
    }
    m
}

#[test]
fn day_numbers_round_trip_across_leap_years_and_eras() {
    for d in [
        "1970-01-01",
        "2000-02-29",
        "2019-12-29",
        "2021-12-26",
        "2024-02-29",
        "1899-03-01",
    ] {
        assert_eq!(date_of(day_number(d).unwrap()), d);
    }
    assert_eq!(
        day_number("2021-12-26").unwrap() - day_number("2021-12-25").unwrap(),
        1
    );
    assert!(day_number("2023-02-29").is_none());
    assert!(day_number("December 31, 2022").is_none());
}

#[test]
fn spans_parse_from_their_declared_spelling() {
    assert_eq!(parse_span("instant"), Some(Span::Instant));
    assert_eq!(parse_span("12 months"), Some(Span::Months(12)));
    assert_eq!(parse_span("13 Weeks"), Some(Span::Weeks(13)));
    assert_eq!(parse_span("1 month"), Some(Span::Months(1)));
    assert_eq!(parse_span("year"), None);
    assert_eq!(parse_span("0 weeks"), None);
}

#[test]
fn a_53_week_year_starts_the_day_after_the_stated_end_before_it() {
    // AMD's 2022 10-K: years ended December 31, 2022, December 25, 2021, December 26, 2020.
    let stated = ends(&["2022-12-31", "2021-12-25", "2020-12-26"]);
    let (start, how) = derive_start("2022-12-31", Span::Months(12), &stated, false).unwrap();
    assert_eq!(start, "2021-12-26");
    assert!(how.contains("2021-12-25"), "{how}");
    let (start, _) = derive_start("2021-12-25", Span::Months(12), &stated, false).unwrap();
    assert_eq!(start, "2020-12-27");
}

#[test]
fn a_calendar_year_starts_on_january_first() {
    let stated = ends(&["2022-12-31", "2021-12-31"]);
    assert_eq!(
        derive_start("2022-12-31", Span::Months(12), &stated, true)
            .unwrap()
            .0,
        "2022-01-01"
    );
}

#[test]
fn a_quarter_with_no_stated_end_before_it_counts_months_only_on_a_month_end_calendar() {
    // A 10-Q prints June 30 and the fiscal year's December 31, not March 31.
    let stated = ends(&["2023-06-30", "2022-12-31", "2022-06-30"]);
    let (start, how) = derive_start("2023-06-30", Span::Months(3), &stated, true).unwrap();
    assert_eq!(start, "2023-04-01");
    assert!(how.contains("calendar"), "{how}");
    // Six months back is the stated year end's next day.
    assert_eq!(
        derive_start("2023-06-30", Span::Months(6), &stated, true)
            .unwrap()
            .0,
        "2023-01-01"
    );
    // On a calendar of weeks no month count is guessed: refused, named.
    let why = derive_start(
        "2023-06-02",
        Span::Months(3),
        &ends(&["2023-06-02", "2022-12-02"]),
        false,
    )
    .unwrap_err();
    assert!(why.contains("not derived"), "{why}");
}

#[test]
fn a_span_in_weeks_counts_whole_weeks_when_no_end_is_stated() {
    // Adobe: thirteen weeks ended June 2, 2023 began March 4, 2023.
    let (start, how) =
        derive_start("2023-06-02", Span::Weeks(13), &ends(&["2023-06-02"]), false).unwrap();
    assert_eq!(start, "2023-03-04");
    assert!(how.contains("weeks back"), "{how}");
}

#[test]
fn the_closest_stated_end_to_the_span_wins() {
    // Two ends near a year back: the one nearer 365 days is the preceding period's.
    let stated = ends(&["2021-12-25", "2022-01-08"]);
    assert_eq!(
        derive_start("2022-12-31", Span::Months(12), &stated, false)
            .unwrap()
            .0,
        "2021-12-26"
    );
}

#[test]
fn an_instant_and_an_undated_end_have_no_start() {
    assert!(derive_start("2022-12-31", Span::Instant, &BTreeMap::new(), true).is_err());
    assert!(derive_start("Dec 31", Span::Months(12), &BTreeMap::new(), true).is_err());
}

#[test]
fn the_end_the_group_states_most_often_wins_over_a_nearer_stray_one() {
    // Johnson & Johnson's 2020 10-K: the 53-week year ended January 3, 2021 followed
    // the year ended December 29, 2019, stated by every column; a note's December
    // 31, 2019 is nearer 365 days but stated once.
    let stated = ends(&["2019-12-29", "2019-12-29", "2019-12-29", "2019-12-31"]);
    let (start, how) = derive_start("2021-01-03", Span::Months(12), &stated, false).unwrap();
    assert_eq!(start, "2019-12-30");
    assert!(how.contains("2019-12-29"), "{how}");
}

#[test]
fn the_oldest_year_on_a_52_53_week_calendar_follows_the_calendar_its_ends_show() {
    // AMD's 2020 10-K: years ended December 26, 2020, December 28, 2019 and
    // December 29, 2018, each the last Saturday of December; the year before
    // 2018's ended December 30, 2017 (364 days back), not December 23.
    let stated = ends(&["2020-12-26", "2019-12-28", "2018-12-29"]);
    let (start, how) = derive_start("2018-12-29", Span::Months(12), &stated, false).unwrap();
    assert_eq!(start, "2017-12-31");
    assert!(how.contains("52/53-week"), "{how}");
    // Adobe: the Friday nearest November 30 (2014-11-28, 2015-11-27): 2013-11-29.
    let stated = ends(&["2015-11-27", "2014-11-28"]);
    assert_eq!(
        derive_start("2014-11-28", Span::Months(12), &stated, false)
            .unwrap()
            .0,
        "2013-11-30"
    );
    // A lone end shows no calendar: refused.
    assert!(derive_start(
        "2018-12-29",
        Span::Months(12),
        &ends(&["2018-12-29"]),
        false
    )
    .is_err());
}

#[test]
fn a_shown_52_53_week_calendar_outranks_a_stray_stated_end() {
    // Best Buy's 2021 10-K: years ended 2021-01-30, 2020-02-01, 2019-02-02 (the
    // Saturday nearest January 31); a stray 2018-02-02 is stated, the calendar's
    // 2018-02-03 is not.
    let stated = ends(&["2021-01-30", "2020-02-01", "2019-02-02", "2018-02-02"]);
    let (start, how) = derive_start("2019-02-02", Span::Months(12), &stated, false).unwrap();
    assert_eq!(start, "2018-02-04");
    assert!(how.contains("52/53-week"), "{how}");
}

#[test]
fn on_a_calendar_of_month_ends_a_stray_mid_month_end_is_not_a_preceding_end() {
    let stated = ends(&["2022-09-30", "2021-12-31", "2022-07-01"]);
    let (start, _) = derive_start("2022-09-30", Span::Months(3), &stated, true).unwrap();
    assert_eq!(start, "2022-07-01");
}

#[test]
fn a_calendar_runs_back_from_the_cover_by_its_own_rule() {
    // Johnson & Johnson: the Sunday nearest December 31.
    let c = calendar_ends(day_number("2023-01-01").unwrap(), 2);
    let d: Vec<String> = c.iter().map(|x| date_of(*x)).collect();
    assert_eq!(d, ["2023-01-01", "2022-01-02", "2021-01-03"]);
    // A month-end calendar, February's last day included.
    let c = calendar_ends(day_number("2024-02-29").unwrap(), 1);
    assert_eq!(date_of(c[1]), "2023-02-28");
}

#[test]
fn a_month_end_cover_on_a_weekly_calendar_follows_the_ends_its_claims_state() {
    // Intel's 2022 10-K: the 53-week year ended 2022-12-31 after 2021-12-25 and 2020-12-26.
    let stated = ends(&["2021-12-25", "2021-12-25", "2020-12-26", "2020-12-26"]);
    let c = calendar_shown(day_number("2022-12-31").unwrap(), 2, &stated).unwrap();
    assert_eq!(date_of(c[1]), "2021-12-25");
    assert!(calendar_shown(day_number("2022-12-31").unwrap(), 2, &BTreeMap::new()).is_none());
}

#[test]
fn a_bare_year_header_dates_its_column_by_the_fiscal_calendar() {
    // Johnson & Johnson's 2022 10-K, its earnings statement's own page: columns
    // headed only "2022 2021 2020", the cover's year ended 2023-01-01, named 2022.
    let page = "CONSOLIDATED STATEMENTS OF EARNINGS\n(Dollars in Millions)\n2022 2021 2020\nSales to customers $ 94,943  93,775  82,584\nProvision for taxes on income (Note 8) 3,784  1,898  1,783\n";
    let cal = calendar_ends(day_number("2023-01-01").unwrap(), 3);
    let at = page.find("Provision").unwrap();
    let (e, how) = column_end(page, page[..at].chars().count(), "1,898", 2022, &cal).unwrap();
    assert_eq!(date_of(e), "2022-01-02", "{how}");
    let (e, _) = column_end(page, page[..at].chars().count(), "3,784", 2022, &cal).unwrap();
    assert_eq!(date_of(e), "2023-01-01");
    // A header dated per column dates each column, set on the calendar; one
    // month-day for every year dates them all; a figure twice in its row is skipped.
    let dated = "January 1, 2023 January 2, 2022\nTotal assets 187,378 182,018\n";
    assert!(column_end(dated, 32, "182,018", 2022, &cal).is_err());
    assert_eq!(
        header_columns("January 1, 2023 January 2, 2022").unwrap()[1],
        (2022, Some((1, 2)))
    );
    let one = "Year Ended December 31, 2022 2021\nNet earnings 17,941 20,878\n";
    assert!(column_end(
        one,
        35,
        "20,878",
        2022,
        &calendar_ends(day_number("2022-12-31").unwrap(), 2)
    )
    .is_err());
    assert_eq!(
        header_columns("Year Ended December 31, 2022 2021").unwrap()[1],
        (2021, Some((12, 31)))
    );
    let twice = "2022 2021\nShares 5 5\n";
    assert!(column_end(twice, 10, "5", 2022, &cal).is_err());
}

mod table_figures {
    use serde_json::json;

    use super::super::*;
    use crate::enrichment::atlas::resolution_totals::TABLE_ATTRIBUTE;
    use crate::enrichment::pipeline::atlas::{ClaimSketch, DiscourseAct, EpistemicStatus};
    use crate::index::EnrichmentChunkRow;
    use crate::recipe_ontology::OntologyBlock;

    fn policies() -> OntologyPolicies {
        let declaration = r#"
[[types]]
name = "reported_value"
kind = "claim"
force = "assertive"
attributes = [
  { name = "value", type = "text" },
  { name = "span", type = "text", values = ["instant", "12 months"] },
  { name = "start", type = "text" },
  { name = "end", type = "text" },
]
period = { span = "span", end = "end", start = "start", within = "filing_id", ends = ["period_end"], snap_days = 6, columns = { focus = "fiscal_year", value = "value" } }
"#;
        OntologyBlock {
            version: 1,
            body: toml::from_str(declaration).unwrap(),
        }
        .policies()
        .unwrap()
    }

    fn claim(content: &str, value: &str, table: Option<serde_json::Value>) -> ClaimSketch {
        let mut attributes = serde_json::Map::new();
        attributes.insert(SOURCE_DOCUMENT_ATTRIBUTE.into(), json!("d1"));
        attributes.insert("value".into(), json!(value));
        attributes.insert("span".into(), json!("instant"));
        attributes.insert("end".into(), json!("2023-01-28"));
        if let Some(t) = table {
            attributes.insert(TABLE_ATTRIBUTE.into(), t);
        }
        ClaimSketch {
            attributes,
            claim_kind: Some("reported_value".into()),
            subject: None,
            scope: None,
            content: content.into(),
            discourse_act: DiscourseAct::Assert,
            epistemic_status: EpistemicStatus::Attributed,
            attributed_to: None,
            anchor: content.into(),
            quotable_excerpt: None,
        }
    }

    #[test]
    fn a_table_figure_its_column_does_not_date_is_refused_not_left_at_the_cover() {
        let page = "Fiscal Years Ended January 28, 2023 January 29, 2022\nBalances at end of period $ 163 $ 235\n";
        let row = EnrichmentChunkRow {
            id: 1,
            content: page.into(),
            title: None,
            url: None,
            metadata_raw: Some(
                json!({ "filing_id": "F", "period_end": "2023-01-28", "fiscal_year": 2022 })
                    .to_string(),
            ),
            source_doc_id: Some("d1".into()),
        };
        let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64][..])], &[row]);
        let mut sections = vec![SectionExtraction {
            section_id: "s1".into(),
            claims: vec![
                // The reader's own claim: dated by its own end, kept.
                claim("Balances at end of period $ 163 $ 235", "163", None),
                // The table reader's, with no header of its own: its column
                // is not dated here (a dated header), so it is refused.
                claim(
                    "Balances at end of period $ 163 $ 235",
                    "235",
                    Some(json!({ "row": 1 })),
                ),
                // A balance dated by its own label is kept.
                claim(
                    "Balance at January 28, 2023 $ 163",
                    "163",
                    Some(json!({ "column": 1, "dated_by": "its row's label" })),
                ),
            ],
            ..Default::default()
        }];
        let mut failures = Vec::new();
        derive_period_starts(&mut sections, &docs, &policies(), &mut failures);
        let kept: Vec<&str> = sections[0]
            .claims
            .iter()
            .map(|c| c.attributes["value"].as_str().unwrap())
            .collect();
        assert_eq!(kept, ["163", "163"]);
        assert!(failures.iter().any(|f| f
            .reason
            .contains("a table reader's figure whose column is not dated")));
    }

    #[test]
    fn a_balance_at_a_date_no_column_of_its_filing_reports_is_recorded_not_claimed() {
        let page = "December 31, 2022 December 31, 2021\nTotal assets $ 10 $ 9\nBalance at December 31, 2019 $ 5\nBalance at December 31, 2021 $ 7\n";
        let row = EnrichmentChunkRow {
            id: 1,
            content: page.into(),
            title: None,
            url: None,
            metadata_raw: Some(
                json!({ "filing_id": "F", "period_end": "2022-12-31", "fiscal_year": 2022 })
                    .to_string(),
            ),
            source_doc_id: Some("d1".into()),
        };
        let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64][..])], &[row]);
        let label = json!({ "column": 1, "dated_by": "its row's label" });
        let mut early = claim("Balance at December 31, 2019 $ 5", "5", Some(label.clone()));
        early.attributes.insert("end".into(), json!("2019-12-31"));
        let mut reported = claim("Balance at December 31, 2021 $ 7", "7", Some(label));
        reported
            .attributes
            .insert("end".into(), json!("2021-12-31"));
        let mut sections = vec![SectionExtraction {
            section_id: "s1".into(),
            claims: vec![early, reported],
            ..Default::default()
        }];
        let mut failures = Vec::new();
        derive_period_starts(&mut sections, &docs, &policies(), &mut failures);
        let kept: Vec<&str> = sections[0]
            .claims
            .iter()
            .map(|c| c.attributes["value"].as_str().unwrap())
            .collect();
        assert_eq!(kept, ["7"]);
        assert!(
            failures
                .iter()
                .any(|f| f.reason.contains("recorded, not claimed")
                    && f.reason.contains("2019-12-31"))
        );
    }
}
