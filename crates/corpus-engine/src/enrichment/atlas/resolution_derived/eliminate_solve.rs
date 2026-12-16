// SPDX-License-Identifier: AGPL-3.0-or-later
//! The closed world's search (`eliminate.rs`): subjects that each hold
//! exactly one of a finite set of values, and facts about them, decided
//! exactly. Whether some assignment satisfies the facts, which values each
//! subject can still hold, and a minimal set of facts (by deletion) that keep a
//! value out, a subject's one value in, or the world unsatisfiable. Indices
//! only: no name, no model, no clock. The logic of zoracite's
//! `explorations/proof-distill/finite.py` (`judge`, `minimal_support`),
//! ported with no code shared.
//!
//! A question past its search budget is unanswered, never answered: a value
//! it could not rule out stays possible, and a fact it could not show
//! unneeded stays in a support, so a budget makes an outcome weaker or a
//! support larger, never wrong.

/// The most values a world holds: a subject's possible values are a bit set.
pub(super) const MAX_VALUES: usize = 128;

/// Search nodes one question may visit.
pub(super) const STEPS: u64 = 200_000;

/// A subject's possible values.
type Dom = u128;

/// One fact over the world's subjects and values, by index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fact {
    /// The subject holds the value.
    Is { subject: usize, value: usize },
    /// The subject does not hold the value.
    IsNot { subject: usize, value: usize },
    /// At least one of the subjects holds the value.
    OneOf { subjects: Vec<usize>, value: usize },
    /// Exactly `n` of the subjects `among` hold the value.
    Count {
        value: usize,
        n: usize,
        among: Vec<usize>,
    },
}

/// An answer to one question, or none within the budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Yes,
    No,
    Unknown,
}

/// What a world's facts decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Judged {
    /// No assignment satisfies them: `conflict` is a set of facts that cannot
    /// all hold, none of which can go (`exact`: every deletion was answered).
    Inconsistent { conflict: Vec<usize>, exact: bool },
    /// Each subject's judgement, in subject order.
    Consistent(Vec<Judgement>),
    /// Whether any assignment satisfies them is past the budget.
    Unknown,
}

/// One subject's values under consistent facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Judgement {
    /// The values some assignment gives it, ascending.
    pub possible: Vec<usize>,
    /// Each value no assignment gives it, with a minimal set of facts ruling it out.
    pub eliminated: Vec<(usize, Vec<usize>)>,
    /// For one possible value, a minimal set of facts forcing it; otherwise every
    /// fact some elimination rests on.
    pub support: Vec<usize>,
    /// Every question was answered within the budget.
    pub exact: bool,
}

/// `subjects` subjects, `values` values (at most [`MAX_VALUES`]) and the
/// facts over them.
pub(super) struct World<'a> {
    pub subjects: usize,
    pub values: usize,
    pub facts: &'a [Fact],
}

fn bit(value: usize) -> Dom {
    1 << value
}

impl World<'_> {
    fn full(&self) -> Dom {
        if self.values >= MAX_VALUES {
            Dom::MAX
        } else {
            bit(self.values) - 1
        }
    }

    /// Whether some assignment satisfies the facts at `keep`, with
    /// `restrict`'s subject held to its values.
    pub(super) fn satisfiable(&self, keep: &[usize], restrict: Option<(usize, Dom)>) -> Answer {
        let mut dom = vec![self.full(); self.subjects];
        if let Some((subject, allowed)) = restrict {
            dom[subject] &= allowed;
        }
        let mut rest = Vec::new();
        for &k in keep {
            match &self.facts[k] {
                Fact::Is { subject, value } => dom[*subject] &= bit(*value),
                Fact::IsNot { subject, value } => dom[*subject] &= !bit(*value),
                other @ (Fact::OneOf { .. } | Fact::Count { .. }) => rest.push(other),
            }
        }
        let groups = match counted(&rest) {
            Some(groups) => groups,
            None => return Answer::No,
        };
        // Per subject, the values a fact over several subjects names: the
        // only choices of it any fact can see.
        let mut seen = vec![0 as Dom; self.subjects];
        for fact in &rest {
            let (subjects, value) = match fact {
                Fact::OneOf { subjects, value } => (subjects, value),
                Fact::Count { among, value, .. } => (among, value),
                Fact::Is { .. } | Fact::IsNot { .. } => continue,
            };
            for &s in subjects {
                seen[s] |= bit(*value);
            }
        }
        let mut steps = STEPS;
        match search(&mut dom, &rest, &groups, &seen, &mut steps) {
            Some(true) => Answer::Yes,
            Some(false) => Answer::No,
            None => Answer::Unknown,
        }
    }

    /// The minimal facts of `all` under which `restrict` is still
    /// unsatisfiable, by deletion, and whether every deletion was answered
    /// (an unanswered one keeps its fact). Counts are tried first, then
    /// one-of groups, then exclusions, then holdings, each kind in index
    /// order: a support keeps the most direct statements that suffice, a
    /// holding over a count that implies it. Ascending.
    fn minimal(&self, all: &[usize], restrict: Option<(usize, Dom)>) -> (Vec<usize>, bool) {
        let rank = |k: &usize| match self.facts[*k] {
            Fact::Count { .. } => 0,
            Fact::OneOf { .. } => 1,
            Fact::IsNot { .. } => 2,
            Fact::Is { .. } => 3,
        };
        let mut order = all.to_vec();
        order.sort_by_key(|k| (rank(k), *k));
        let mut keep = all.to_vec();
        let mut exact = true;
        for f in order {
            let trial: Vec<usize> = keep.iter().copied().filter(|&k| k != f).collect();
            match self.satisfiable(&trial, restrict) {
                Answer::No => keep = trial,
                Answer::Yes => {}
                Answer::Unknown => exact = false,
            }
        }
        (keep, exact)
    }

    /// Every subject's possible values, each ruled-out value's minimal facts,
    /// and a decided subject's minimal facts; or a minimal set of facts that cannot
    /// all hold.
    pub(super) fn judge(&self) -> Judged {
        let all: Vec<usize> = (0..self.facts.len()).collect();
        match self.satisfiable(&all, None) {
            Answer::Unknown => return Judged::Unknown,
            Answer::No => {
                let (conflict, exact) = self.minimal(&all, None);
                return Judged::Inconsistent { conflict, exact };
            }
            Answer::Yes => {}
        }
        let judgements = (0..self.subjects)
            .map(|s| {
                let mut exact = true;
                let (mut possible, mut eliminated) = (Vec::new(), Vec::new());
                for v in 0..self.values {
                    match self.satisfiable(&all, Some((s, bit(v)))) {
                        Answer::No => {
                            let (support, ok) = self.minimal(&all, Some((s, bit(v))));
                            exact &= ok;
                            eliminated.push((v, support));
                        }
                        Answer::Yes => possible.push(v),
                        Answer::Unknown => {
                            exact = false;
                            possible.push(v);
                        }
                    }
                }
                let support = match possible.as_slice() {
                    [one] => {
                        let (support, ok) = self.minimal(&all, Some((s, self.full() & !bit(*one))));
                        exact &= ok;
                        support
                    }
                    _ => {
                        let mut union: Vec<usize> = eliminated
                            .iter()
                            .flat_map(|(_, support)| support.iter().copied())
                            .collect();
                        union.sort_unstable();
                        union.dedup();
                        union
                    }
                };
                Judgement {
                    possible,
                    eliminated,
                    support,
                    exact,
                }
            })
            .collect();
        Judged::Consistent(judgements)
    }
}

/// Narrow `dom` by every fact until nothing changes: `false` when some subject
/// can hold nothing or a fact cannot hold. A subject with one value left
/// holds it.
fn propagate(dom: &mut [Dom], facts: &[&Fact]) -> bool {
    loop {
        if dom.contains(&0) {
            return false;
        }
        let mut changed = false;
        for fact in facts {
            match fact {
                Fact::OneOf { subjects, value } => {
                    let b = bit(*value);
                    let mut can = subjects.iter().copied().filter(|&s| dom[s] & b != 0);
                    match (can.next(), can.next()) {
                        (None, _) => return false,
                        (Some(only), None) if dom[only] != b => {
                            dom[only] = b;
                            changed = true;
                        }
                        _ => {}
                    }
                }
                Fact::Count { value, n, among } => {
                    let b = bit(*value);
                    let held = among.iter().filter(|&&s| dom[s] == b).count();
                    let open = among
                        .iter()
                        .filter(|&&s| dom[s] != b && dom[s] & b != 0)
                        .count();
                    if held > *n || held + open < *n {
                        return false;
                    }
                    if open > 0 && (held == *n || held + open == *n) {
                        let take = held + open == *n;
                        for &s in among {
                            if dom[s] != b && dom[s] & b != 0 {
                                dom[s] = if take { b } else { dom[s] & !b };
                                changed = true;
                            }
                        }
                    }
                }
                Fact::Is { .. } | Fact::IsNot { .. } => {}
            }
        }
        if !changed {
            return true;
        }
    }
}

/// Values counted over the same subjects: the subjects, and each value's
/// bit with how many of them hold it.
type Counted = Vec<(Vec<usize>, Vec<(Dom, usize)>)>;

/// The most values of one group [`hall`] weighs every subset of.
const HALL_VALUES: usize = 12;

/// The count facts grouped by the subjects they count over; `None` when one
/// value is counted twice over the same subjects with different numbers.
fn counted(facts: &[&Fact]) -> Option<Counted> {
    let mut groups: Counted = Vec::new();
    for fact in facts {
        let Fact::Count { value, n, among } = fact else {
            continue;
        };
        let mut among = among.clone();
        among.sort_unstable();
        among.dedup();
        let at = match groups.iter().position(|(a, _)| *a == among) {
            Some(at) => at,
            None => {
                groups.push((among, Vec::new()));
                groups.len() - 1
            }
        };
        let values = &mut groups[at].1;
        match values.iter().find(|(b, _)| *b == bit(*value)) {
            Some((_, m)) if m != n => return None,
            Some(_) => {}
            None => values.push((bit(*value), *n)),
        }
    }
    groups.retain(|(_, values)| values.len() <= HALL_VALUES);
    Some(groups)
}

/// Hall's condition over each group of counts: for every set of its values,
/// the subjects that can hold one of them are at least as many as the set's
/// counts add to, and the subjects that can hold nothing else at most as
/// many. Local propagation cannot see a counting contradiction across values;
/// this sees it at once.
fn hall(dom: &[Dom], groups: &Counted) -> bool {
    for (among, values) in groups {
        for mask in 1u32..(1 << values.len()) {
            let (mut set, mut need) = (0 as Dom, 0usize);
            for (k, (b, n)) in values.iter().enumerate() {
                if mask & (1 << k) != 0 {
                    set |= b;
                    need += n;
                }
            }
            let (mut can, mut only) = (0usize, 0usize);
            for &s in among {
                if dom[s] & set != 0 {
                    can += 1;
                    if dom[s] & !set == 0 {
                        only += 1;
                    }
                }
            }
            if can < need || only > need {
                return false;
            }
        }
    }
    true
}

/// Whether some assignment within `dom` satisfies `facts`; `None` past the
/// budget. Only a subject with a value left that a fact over several
/// subjects names (`seen`) is a choice any fact can see: one with none left
/// is satisfied by any value it has. The search tries the subject with the
/// fewest choices first: each seen value, then every other value as one.
fn search(
    dom: &mut [Dom],
    facts: &[&Fact],
    groups: &Counted,
    seen: &[Dom],
    steps: &mut u64,
) -> Option<bool> {
    if *steps == 0 {
        return None;
    }
    *steps -= 1;
    if !propagate(dom, facts) || !hall(dom, groups) {
        return Some(false);
    }
    let choices = |s: usize| -> Vec<Dom> {
        let mut out: Vec<Dom> = Vec::new();
        let mut named = dom[s] & seen[s];
        while named != 0 {
            let b = named & named.wrapping_neg();
            named &= named - 1;
            out.push(b);
        }
        if dom[s] & !seen[s] != 0 {
            out.push(dom[s] & !seen[s]);
        }
        out
    };
    let Some(subject) = (0..dom.len())
        .filter(|&s| dom[s].count_ones() > 1 && dom[s] & seen[s] != 0)
        .min_by_key(|&s| (choices(s).len(), s))
    else {
        return Some(true);
    };
    for choice in choices(subject) {
        let mut next = dom.to_vec();
        next[subject] = choice;
        match search(&mut next, facts, groups, seen, steps) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => return None,
        }
    }
    Some(false)
}

#[cfg(test)]
#[path = "eliminate_solve_tests.rs"]
mod tests;
