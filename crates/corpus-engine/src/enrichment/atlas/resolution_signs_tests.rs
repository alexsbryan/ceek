// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

fn tax() -> PolarityDecl {
    PolarityDecl {
        concepts: vec!["IncomeTaxExpenseBenefit".into()],
        positive: vec!["expense".into(), "provision".into()],
        negative: vec!["benefit".into()],
        subtracted: true,
    }
}

fn cash() -> PolarityDecl {
    PolarityDecl {
        concepts: vec!["NetCash".into()],
        positive: vec!["provided".into()],
        negative: vec!["used".into()],
        subtracted: false,
    }
}

fn signed(quote: &str, value: &str, entry: &PolarityDecl) -> Result<i8, String> {
    let (label, negative) = label_of(quote, value).ok_or("no label")?;
    sign_of(&label, negative, entry).map(|(s, _)| s)
}

#[test]
fn the_label_is_the_words_before_the_figures_holding_the_value() {
    let q = "Income tax (expense)/benefit (31) 743 2,535";
    assert_eq!(
        label_of(q, "743").unwrap(),
        ("Income tax (expense)/benefit".to_string(), false)
    );
    let block = "Current assets $ 23,239 $ 25,023 Noncurrent assets 66,731 66,578";
    assert_eq!(
        label_of(block, "66,731").unwrap(),
        ("Noncurrent assets".to_string(), false)
    );
    assert!(label_of(q, "9,999").is_none());
}

#[test]
fn a_parenthesized_term_says_what_a_parenthesized_figure_is() {
    // Boeing 2022: "(expense)/benefit": (31) an expense, 743 a benefit.
    let q = "Income tax (expense)/benefit (31) 743 2,535";
    assert_eq!(signed(q, "(31)", &tax()), Ok(1));
    assert_eq!(signed(q, "743", &tax()), Ok(-1));
    // Verizon 2018 and MGM 2020, either order.
    let q = "(Provision) benefit for income taxes (3,584 ) 9,956 (7,378 )";
    assert_eq!(signed(q, "(3,584)", &tax()), Ok(1));
    assert_eq!(signed(q, "9,956", &tax()), Ok(-1));
    let q = "Benefit (provision) for income taxes 191,572 (632,345)";
    assert_eq!(signed(q, "191,572", &tax()), Ok(-1));
    assert_eq!(signed(q, "(632,345)", &tax()), Ok(1));
    let q = "Net cash provided by (used in) investing activities (1,046) 1,317";
    assert_eq!(signed(q, "(1,046)", &cash()), Ok(-1));
    assert_eq!(signed(q, "1,317", &cash()), Ok(1));
}

#[test]
fn one_direction_named_signs_the_figure_by_it() {
    // Netflix: a deducted provision in parentheses is an expense.
    assert_eq!(
        signed(
            "Provision for income taxes (191,722) (182,103)",
            "(191,722)",
            &tax()
        ),
        Ok(1)
    );
    assert_eq!(
        signed("Provision for income taxes 612 1,285", "612", &tax()),
        Ok(1)
    );
    assert_eq!(
        signed(
            "Net cash used in investing activities (2,932)",
            "(2,932)",
            &cash()
        ),
        Ok(-1)
    );
    assert_eq!(
        signed(
            "Net cash used in investing activities 2,932",
            "2,932",
            &cash()
        ),
        Ok(-1)
    );
    // Not subtracted: the printed sign stands.
    assert_eq!(
        signed(
            "Net cash provided by operating activities (12)",
            "(12)",
            &cash()
        ),
        Ok(-1)
    );
}

#[test]
fn an_unlabelled_or_conflicting_line_is_refused_where_it_is_ambiguous() {
    assert!(signed("Income taxes (12) 40", "(12)", &tax()).is_err());
    assert_eq!(signed("Income taxes (12) 40", "40", &tax()), Ok(1));
    assert_eq!(
        signed("Deferred taxes (663) (166)", "(663)", &cash()),
        Ok(-1)
    );
    assert!(signed("Income tax expense benefit 12", "12", &tax()).is_err());
}

#[test]
fn the_quote_s_parentheses_sign_the_figure_whatever_the_reader_copied() {
    // The reader wrote Boeing's "(31)" as "31": the quote prints it negative.
    let q = "Income tax (expense)/benefit (31) 743 2,535";
    assert_eq!(label_of(q, "31").unwrap().1, true);
    assert_eq!(signed(q, "31", &tax()), Ok(1));
    assert_eq!(label_of("Taxes (3,584 ) 9,956", "3,584").unwrap().1, true);
}

#[test]
fn a_parenthesized_term_alone_signs_both_kinds_of_figure() {
    let aoci = PolarityDecl {
        concepts: vec!["Aoci".into()],
        positive: vec!["income".into()],
        negative: vec!["loss".into()],
        subtracted: false,
    };
    // Only "(loss)" names a direction: a parenthesized figure is a loss, a bare one not.
    let q = "Accumulated other comprehensive (loss) (165) 30";
    assert_eq!(signed(q, "(165)", &aoci), Ok(-1));
    assert_eq!(signed(q, "30", &aoci), Ok(1));
}
