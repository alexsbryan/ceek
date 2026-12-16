// SPDX-License-Identifier: AGPL-3.0-or-later
//! The written forms and the forced choice's readings.

use super::*;

#[test]
fn a_date_is_written_as_what_is_stated_and_read_back() {
    let all = [None, Some(5)];
    for year in [None, Some(1897)] {
        for month in all {
            for day in all {
                let written = written_date(year, month, day);
                assert_eq!(parse_date(&written), Some((year, month, day)), "{written}");
            }
        }
    }
    assert_eq!(written_date(None, Some(5), Some(5)), "--05-05");
    assert_eq!(written_date(Some(1897), Some(5), None), "1897-05");
    assert_eq!(parse_date("1897-5-05"), None);
    assert_eq!(parse_date("May"), None);
}

#[test]
fn a_forced_choice_reads_each_option_at_the_floor_best_first_else_its_best() {
    assert_eq!(chosen(&[0.3, 0.7], 0.2), vec![1, 0]);
    assert_eq!(chosen(&[0.9, 0.1], 0.2), vec![0]);
    assert_eq!(chosen(&[0.1, 0.1, 0.15], 0.2), vec![2]);
    assert_eq!(chosen(&[0.5, 0.5], 0.2), vec![0, 1]);
    assert!(chosen(&[], 0.2).is_empty());
}

#[test]
fn an_exact_number_is_the_float_python_held() {
    assert_eq!(exact_f64(&Exact::new("1/5").unwrap()), Some(0.2));
    assert_eq!(exact_f64(&Exact::new("0.2").unwrap()), Some(0.2));
    assert_eq!(exact_f64(&Exact::new("-3").unwrap()), Some(-3.0));
}
