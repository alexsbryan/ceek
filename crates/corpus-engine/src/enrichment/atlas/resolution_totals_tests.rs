// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

const NOTE: &str = "Income taxes from continuing operations consisted of the following (in millions):\n2018 2017 2016\nCurrent:\nFederal $ 591 $ 5,438 $ 113\nState 145 121 98\nTotal current 736 5,559 211\nDeferred:\nFederal (386) (1,783) 20\nTotal deferred (450) (1,256) 17\nTotal $ 286 $ 4,303 $ 228\n";

#[test]
fn a_tax_note_s_table_is_found_with_its_rows_and_years() {
    let t = tables_of(NOTE);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].years, vec![2018, 2017, 2016]);
    let labels: Vec<&str> = t[0].rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Current: Federal",
            "Current: State",
            "Current: Total current",
            "Deferred: Federal",
            "Deferred: Total deferred",
            "Deferred: Total"
        ]
    );
    assert_eq!(t[0].rows[4].1, vec!["(450)", "(1,256)", "17"]);
}

#[test]
fn an_answer_names_a_row_or_none() {
    assert_eq!(answer_row("{\"total\": 5}", 6), Some(4));
    assert_eq!(answer_row("{\"total\": null}", 6), None);
    assert_eq!(answer_row("{\"total\": 9}", 6), None);
    assert_eq!(answer_row("```json\n{\"total\": 1}\n```", 6), Some(0));
}

#[test]
fn a_header_dated_once_for_all_its_years_heads_a_table() {
    let t = tables_of("December 31, 2022 2021\nTotal assets 10 20\nGoodwill 3 4\n");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].years, vec![2022, 2021]);
}

// American Water Works 2022's statement of changes in equity, its rows as the
// page prints them (rung 8-SEC development, devm5 p86).
const EQUITY: &str = "Common Stock Treasury Stock\nShares Par Value Paid-in Capital Accumulated Deficit Accumulated Other Comprehensive Loss Shares At Cost Total Stockholders' Equity\nBalance as of December 31, 2019 185.9 $ 2 $ 6,700 $ (207) $ (36) (5.1) $ (338) $ 6,121\nNet income attributable to common shareholders — — — 709 — — — 709\nBalance as of December 31, 2020 186.5 $ 2 $ 6,747 $ 102 $ (49) (5.2) $ (348) $ 6,454\nOther comprehensive income, net of tax — — — — 4 — — 4\nBalance as of December 31, 2021 187.2 $ 2 $ 6,781 $ 723 $ (45) (5.3) $ (356) $ 7,105\n";

#[test]
fn a_rollforward_s_balance_rows_are_dated_by_their_labels_not_their_digits() {
    let b = balances_of(EQUITY);
    assert_eq!(b.len(), 1);
    let rows = &b[0].rows;
    assert_eq!(rows.len(), 3, "the activity rows are no balances");
    assert_eq!(rows[0].0, "2019-12-31");
    assert_eq!(rows[0].1, "Balance as of December 31, 2019");
    // The day and year of the label are not figures of the row.
    assert_eq!(
        rows[0].2,
        ["185.9", "2", "6,700", "(207)", "(36)", "(5.1)", "(338)", "6,121"]
    );
    assert_eq!(rows[2].2[7], "7,105");
    assert!(b[0].heading.contains("Total Stockholders' Equity"));
}

#[test]
fn balance_rows_of_other_widths_or_undated_are_another_table_or_none() {
    let text = "Balance at December 31, 2021 $ 158\nAdditions 12\nBalance at December 31, 2022 $ 170\nBalance at beginning of year 1 2\nBalances, June 30, 2020 1 2\nBalances, June 30, 2021 3 4\n";
    let b = balances_of(text);
    assert_eq!(b.len(), 2);
    assert_eq!(
        b[0].rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["2021-12-31", "2022-12-31"]
    );
    assert_eq!(b[1].rows[1].0, "2021-06-30");
    assert_eq!(b[1].rows[1].2, ["3", "4"]);
    // One dated row alone is no rollforward.
    assert!(balances_of("Balance at December 31, 2021 $ 158\n").is_empty());
}

#[test]
fn an_answer_names_a_column_or_none() {
    assert_eq!(answer_column("{\"column\": 8}", 8), Some(7));
    assert_eq!(answer_column("{\"column\": null}", 8), None);
    assert_eq!(answer_column("{\"column\": 9}", 8), None);
    assert_eq!(answer_column("{\"total\": 1}", 8), None);
}

#[test]
fn a_row_dated_before_the_last_starts_the_next_rollforward() {
    // American Water Works 2022 p114: the unrecognized tax benefits, then the interest.
    let text = "Balance as of January 1, 2021 $ 122\nIncreases 18\nBalance as of December 31, 2021 $ 140\nBalance as of December 31, 2022 $ 158\nInterest and penalties\nBalance as of January 1, 2020 $ 21\nBalance as of December 31, 2020 $ 19\n";
    let b = balances_of(text);
    assert_eq!(b.len(), 2);
    assert_eq!(
        b[0].rows
            .iter()
            .map(|r| r.2[0].as_str())
            .collect::<Vec<_>>(),
        ["122", "140", "158"]
    );
    assert_eq!(
        b[1].rows
            .iter()
            .map(|r| r.2[0].as_str())
            .collect::<Vec<_>>(),
        ["21", "19"]
    );
    assert!(b[1].heading.contains("Interest and penalties"));
}

#[test]
fn a_row_label_ending_in_a_day_of_a_month_keeps_the_day() {
    // Boeing 2016's unrecognized tax benefits rollforward.
    let text = "2016 2015 2014\nUnrecognized tax benefits – January 1 $1,617   $1,312   $1,141\nGross increases – current-period tax positions 344   292   217\nUnrecognized tax benefits – December 31 $1,557   $1,617   $1,312\n";
    let t = tables_of(text);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].rows.len(), 3);
    assert_eq!(t[0].rows[0].0, "Unrecognized tax benefits – January 1");
    assert_eq!(t[0].rows[0].1, ["$1,617", "$1,312", "$1,141"]);
    assert_eq!(t[0].rows[2].1[0], "$1,557");
    // A word that only begins like a month is no month.
    let t = tables_of("2016 2015 2014\nDecreases 1 2 3 4\nTotal 5 6 7\nOther 8 9 10\n");
    assert_eq!(
        t[0].rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["Total", "Other"]
    );
}

#[test]
fn a_table_s_scope_is_its_own_heading_and_rows_not_its_page() {
    // 3M 2019's shape: accumulated other comprehensive income named far above an
    // unrecognized-tax-benefit table on the same page.
    let mut page =
        String::from("Accumulated other comprehensive income (loss) is described in Note 8.\n");
    for i in 0..10 {
        page.push_str(&format!("Paragraph {i} of the note.\n"));
    }
    page.push_str("Federal, State and Foreign Tax\nGross UTB Balance at January 1\n2019 2018 2017\nGross UTB Balance at January 1 $ 647 $ 530 $ 319\nGross UTB Balance at December 31 $ 600 $ 647 $ 530\n");
    let t = tables_of(&page);
    assert_eq!(t.len(), 1);
    let scope = t[0].scope();
    assert!(Regex::new(r"(?i)gross\s+utb").unwrap().is_match(&scope));
    assert!(!Regex::new(r"(?i)accumulated\s+other\s+comprehensive")
        .unwrap()
        .is_match(&scope));
}
