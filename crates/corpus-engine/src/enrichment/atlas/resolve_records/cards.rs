// SPDX-License-Identifier: AGPL-3.0-or-later
//! RESOLVE as a card partition (`Answerer::Cards`, the build's answerer since
//! 2026-11-01, operator decision on quality/ontology-value/spike8/PROTOTYPES.md
//! A2 and A1b). Per document and type, the statements no key, field or floor
//! settled are shown as numbered cards: the names their readers gave them and
//! up to `CARD_LINES` of their document's lines. Each record the proposer
//! offered is a card too, marked as an existing record and rendered as every
//! RESOLVE question renders one (`answer::describe`, contract C2). One call
//! answers groups of card numbers; code judges them. The model partitions; it
//! does not name (canon `subject.rs`).
//!
//! Measured on two SEP articles against hand gold: 5 calls and 13-18k tokens
//! per article at pair F1 .67-.83, where the forced choice with reasoning
//! asked 222-400 calls and 1.8-3.4M tokens at .60-.61. The partition answerer
//! `Answerer::Model` scored .112 there: it shows statements only as marked
//! spans, with no names, and starts the model from a proposed answer. Its
//! prompt is not reused here.
//!
//! Before the call, the base kind `person` folds its statements' names within
//! one document (`fold_names`, A1b): statements whose folded names meet are one
//! card. Never across documents: a fold is a reading of one text.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::StreamExt;
use serde_json::json;
use tracing::{debug, info, warn};

use super::answer::{describe, reasons};
use super::apart::offerable;
use super::{
    lines_of, Criterion, Decision, Document, Outcome, Plan, Proposal, Record, Refusal, Statement,
    StatementOutcome,
};
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::InferenceFn;

const SYSTEM: &str = include_str!("../resolve_cards_prompt.md");

/// The most cards one call shows. A cost knob: it bounds the prompt, it
/// decides nothing beyond which statements can meet in one question. The
/// canon tool this follows affords about 100 cards a call; the prototype's
/// largest call showed 58 (chemistry's person cards). 60 keeps an article's
/// type in one or two calls with room to spare for the model's attention.
pub(super) const CARD_WINDOW: usize = 60;

/// The most lines one statement card shows, as the prototype showed them.
const CARD_LINES: usize = 4;

/// The most bytes of one line a card shows, centred on the statement's own
/// words. A cost knob, the prototype's 300-character cut: a document whose
/// lines are paragraphs would otherwise put whole paragraphs on every card.
const LINE_BYTES: usize = 300;

/// The cards' outcome for the asked statements, in `asked` order.
pub(super) struct Partitioned {
    pub plans: Vec<Plan>,
    /// For a statement the name fold put on another's card: the statement
    /// it met (an index into the document's statements) and the folded name
    /// they met on. `None` for a card's first statement and for any other.
    pub folded: Vec<Option<(usize, String)>>,
    pub calls: u32,
    /// Record cards withheld because no asked statement may join them.
    pub vetoed: u32,
}

/// One card of asked statements: positions in `asked`, in document order.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Card {
    pub members: Vec<usize>,
    /// For each member after the first, the member it was reached from and
    /// the folded name they share.
    pub met: BTreeMap<usize, (usize, String)>,
}

impl Card {
    fn single(j: usize) -> Self {
        Self {
            members: vec![j],
            met: BTreeMap::new(),
        }
    }
}

/// The cards in the order the windows show them, and each window's size.
/// Cards that fit one window keep document order and are one window. More,
/// and cards whose readers gave a name in common (folded) are laid side by
/// side and packed so a window never cuts such a run that fits in one: the
/// model can only group cards it is shown together, and groups never cross
/// windows. Which cards share a name decides only who meets; the model
/// still decides who is the same.
/// Why: on common-sense-doc (2026-12-07) the 75 `idea` statements were two
/// windows in document order, 60 and 15; two cards the readers both named
/// "monarchy" fell in different windows and became two records, and
/// "monarchy" then named five idea records, so 21 of Paine's positions read
/// "monarchy" were linked to none.
pub(super) fn arrange(
    cards: Vec<Card>,
    statements: &[Statement],
    asked: &[usize],
    per_window: usize,
) -> (Vec<Card>, Vec<usize>) {
    let n = cards.len();
    if n <= per_window {
        return (cards, if n == 0 { vec![] } else { vec![n] });
    }
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut parent: Vec<usize> = (0..n).collect();
    let mut first_named: HashMap<String, usize> = HashMap::new();
    for (k, card) in cards.iter().enumerate() {
        for &j in &card.members {
            for name in &statements[asked[j]].described.names {
                let key = fold(name);
                if key.is_empty() {
                    continue;
                }
                match first_named.get(&key) {
                    Some(&f) => {
                        let (a, b) = (find(&mut parent, f), find(&mut parent, k));
                        parent[b] = a;
                    }
                    None => {
                        first_named.insert(key, k);
                    }
                }
            }
        }
    }
    // Runs in order of their first card, each in document order.
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut run_of: HashMap<usize, usize> = HashMap::new();
    for k in 0..n {
        let root = find(&mut parent, k);
        let r = *run_of.entry(root).or_insert_with(|| {
            runs.push(Vec::new());
            runs.len() - 1
        });
        runs[r].push(k);
    }
    let mut sizes: Vec<usize> = Vec::new();
    let mut open = 0usize;
    for run in &runs {
        if open > 0 && open + run.len() > per_window && run.len() <= per_window {
            sizes.push(open);
            open = 0;
        }
        open += run.len();
        while open > per_window {
            sizes.push(per_window);
            open -= per_window;
        }
    }
    if open > 0 {
        sizes.push(open);
    }
    let mut slots: Vec<Option<Card>> = cards.into_iter().map(Some).collect();
    let ordered = runs
        .into_iter()
        .flatten()
        .map(|k| slots[k].take().expect("each card once"))
        .collect();
    (ordered, sizes)
}

/// Ask the cards and judge the answer. `asked` are positions in `statements`,
/// in document order; `shown` the records the proposer offered.
#[allow(clippy::too_many_arguments)]
pub(super) async fn partition(
    criterion: &Criterion,
    doc: Document<'_>,
    statements: &[Statement],
    asked: &[usize],
    shown: &[(usize, &Proposal)],
    records: &[Record],
    key_edges: &[(usize, usize)],
    supplied: &[BTreeMap<String, BTreeSet<String>>],
    fold: bool,
    infer: &InferenceFn,
) -> Partitioned {
    let m = asked.len();
    // A record no asked statement may join is no card, as the forced choice
    // never offers one (`apart::offerable`): a supplied necessary value
    // differs, or it is wholly other particulars of the statement's window.
    let (shown, withheld): (Vec<(usize, &Proposal)>, Vec<(usize, &Proposal)>) =
        shown.iter().copied().partition(|&(r, _)| {
            asked
                .iter()
                .any(|&i| offerable(criterion, &supplied[i], &records[r].supplied))
        });
    for (r, _) in &withheld {
        debug!(document = doc.id, record = %records[*r].id, "atlas/resolve: no asked statement may join this record; it is no card");
    }
    let shown = shown.as_slice();
    let cards = if fold {
        fold_names(statements, asked)
    } else {
        (0..m).map(Card::single).collect()
    };
    let mut folded: Vec<Option<(usize, String)>> = vec![None; m];
    for card in &cards {
        for (&j, (from, name)) in &card.met {
            folded[j] = Some((asked[*from], name.clone()));
        }
    }
    if cards.len() < m {
        info!(
            document = doc.id,
            r#type = %criterion.type_name,
            statements = m,
            cards = cards.len(),
            "atlas/resolve: the person name fold joined statements of one document before the cards"
        );
    }
    let Some(rule) = criterion.same_when.as_deref() else {
        return Partitioned {
            plans: vec![Plan::Refuse(Refusal::NoCriterion); m],
            folded,
            calls: 0,
            vetoed: withheld.len() as u32,
        };
    };
    // Every window shows every record card, so a statement can meet a record
    // in whichever window it falls; at least one statement card a window.
    let per_window = CARD_WINDOW.saturating_sub(shown.len()).max(1);
    // Per card: the groups it was placed in (window-unique), or the refusal.
    let mut placed: Vec<Result<usize, Refusal>> = Vec::with_capacity(cards.len());
    // Per window-unique group: the records its record cards name.
    let mut group_records: Vec<BTreeSet<usize>> = Vec::new();
    let mut calls = 0;
    // A window's question depends on no other window's answer (each shows
    // every record card, and its groups are numbered from `base` when it is
    // judged), so the windows are asked at once, as many in flight as the
    // window reads ([`window_in_flight`]), and judged in order: the outcome
    // is the one asking them in turn gives. Asked in turn, one document's
    // cards were 39 calls and 19.5 of the 27 minutes of the wessex-hoard-doc
    // install (2026-12-07).
    let (cards, sizes) = arrange(cards, statements, asked, per_window);
    let mut windows: Vec<&[Card]> = Vec::with_capacity(sizes.len());
    let mut rest: &[Card] = &cards;
    for n in sizes {
        let (window, after) = rest.split_at(n);
        windows.push(window);
        rest = after;
    }
    // Nothing to ask of a window that shows no record and no two cards that
    // could be one: a card alone, or cards one window's reader read apart,
    // each from every other (two references of that window). The model's
    // answer could only be each card alone, since `split_read_apart` undoes
    // any group of two, and a question whose answer failed left every card of
    // the window in no record. Failing input, named: wessex-hoard-read
    // (2026-12-20), whose essay on Offa names Offa and Beonna, two
    // particulars of its one window, with no other window to meet.
    let reference = |j: usize| supplied[asked[j]].get(super::CHAPTER_SUBJECT_KEY);
    let read_apart = |a: &Card, b: &Card| {
        a.members.iter().all(|&x| {
            b.members.iter().all(|&y| {
                !super::apart::chapters_compatible(reference(x), reference(y))
                    || !super::apart::chapters_compatible(reference(y), reference(x))
            })
        })
    };
    let asks = |window: &[Card]| {
        let none_could_be_one = window
            .iter()
            .enumerate()
            .all(|(k, a)| window[k + 1..].iter().all(|b| read_apart(a, b)));
        !(shown.is_empty() && none_could_be_one)
    };
    // Each ask owns its prompt and a handle on the model, so the stream
    // borrows nothing (a borrowing stream is not `Send` for every lifetime
    // the resolve tool's future must be).
    let mut pending = Vec::new();
    for window in windows.iter().filter(|w| asks(w)) {
        let prompt = prompt(
            criterion, rule, doc, statements, asked, window, shown, records,
        );
        debug!(
            document = doc.id,
            r#type = %criterion.type_name,
            cards = window.len(),
            records = shown.len(),
            bytes = prompt.user.len(),
            user = %prompt.user,
            "atlas/resolve: cards asked"
        );
        let infer = infer.clone();
        pending.push(async move { infer(&prompt, None).await });
    }
    let mut answers = futures::stream::iter(pending)
        .buffered(crate::enrichment::pipeline::window_in_flight())
        .collect::<Vec<_>>()
        .await
        .into_iter();
    for window in windows {
        // Nothing was asked: each card is its own group.
        if !asks(window) {
            for _ in window {
                placed.push(Ok(group_records.len()));
                group_records.push(BTreeSet::new());
            }
            continue;
        }
        calls += 1;
        let raw = answers
            .next()
            .expect("one answer for every window asked, in order");
        let judged = match raw {
            Ok(raw) => judge(&raw, window.len(), shown.len()),
            Err(e) => Err(Refusal::NoAnswer {
                reason: format!("call failed: {e:#}"),
            }),
        };
        match judged {
            Ok(j) => {
                if j.unknown > 0 {
                    info!(document = doc.id, r#type = %criterion.type_name, unknown = j.unknown, "atlas/resolve: the cards' answer named card numbers it was not shown; ignored");
                }
                let base = group_records.len();
                for recs in &j.records {
                    group_records.push(recs.iter().map(|&k| shown[k].0).collect());
                }
                placed.extend(j.cards.into_iter().map(|c| c.map(|g| base + g)));
            }
            Err(refusal) => {
                warn!(document = doc.id, r#type = %criterion.type_name, ?refusal, "atlas/resolve: the cards' answer is refused for its window");
                placed.extend(window.iter().map(|_| Err(refusal.clone())));
            }
        }
    }

    // One group of statements per card placed in one group, joined further
    // by any declared key two of them share.
    let mut parent: Vec<usize> = (0..m).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut refused: Vec<Option<Refusal>> = vec![None; m];
    let mut first_of_group: HashMap<usize, usize> = HashMap::new();
    let mut recs_of: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    for (card, place) in cards.iter().zip(&placed) {
        match place {
            Err(r) => {
                for &j in &card.members {
                    refused[j] = Some(r.clone());
                }
            }
            Ok(g) => {
                let lead = card.members[0];
                for &j in &card.members[1..] {
                    let (a, b) = (find(&mut parent, lead), find(&mut parent, j));
                    parent[b] = a;
                }
                if let Some(&other) = first_of_group.get(g) {
                    let (a, b) = (find(&mut parent, other), find(&mut parent, lead));
                    parent[b] = a;
                } else {
                    first_of_group.insert(*g, lead);
                }
                recs_of
                    .entry(lead)
                    .or_default()
                    .extend(group_records[*g].iter().copied());
            }
        }
    }
    for &(a, b) in key_edges {
        if refused[a].is_none() && refused[b].is_none() {
            let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
            parent[rb] = ra;
        }
    }
    let splits = split_read_apart(
        &mut parent,
        &cards,
        statements,
        asked,
        key_edges,
        supplied,
        doc.id,
    );
    for split in &splits {
        calls += ask_split(
            &mut parent,
            split,
            criterion,
            rule,
            doc,
            statements,
            asked,
            infer,
        )
        .await;
    }
    let mut anchors: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    for (lead, recs) in recs_of {
        let root = find(&mut parent, lead);
        anchors.entry(root).or_default().extend(recs);
    }
    let plans = (0..m)
        .map(|j| {
            if let Some(r) = refused[j].take() {
                return Plan::Refuse(r);
            }
            let root = find(&mut parent, j);
            let recs = anchors.get(&root).cloned().unwrap_or_default();
            match (recs.iter().next(), recs.len()) {
                (None, _) => Plan::Open {
                    group: root,
                    cite: None,
                },
                (Some(&record), 1) => Plan::Partitioned { record },
                // The model may not merge records: two are two particulars.
                _ => Plan::Refuse(Refusal::Contradiction {
                    targets: recs.iter().map(|&r| records[r].id.clone()).collect(),
                }),
            }
        })
        .collect();
    Partitioned {
        plans,
        folded,
        calls,
        vetoed: withheld.len() as u32,
    }
}

/// Undo a group the model formed that one window's reader contradicts: two of
/// its statements read in one window as two particulars (two references of
/// the same window, `CHAPTER_SUBJECT_KEY`). Such a group is the model's
/// error, so none of its joins is trusted: its statements are joined again
/// only by what code itself reads, the name fold's cards, the declared keys,
/// and a name the readers gave both (folded), and `gate_plans` still refuses
/// a statement whose rebuilt group holds a sibling of its window.
/// Why: without it the gate kept whichever statement came first and refused
/// its window siblings one by one, so a sibling read in a LATER window joined
/// the first statement's record. On brothers-karamazov-book-1-doc
/// (2026-12-07) Qwen4 put Ivan's cards with Alexey's and Grigory's with
/// Dmitri's, each pair on the same line of the novel; Ivan's second-window
/// statements and all of Grigory's landed on Alexey's and Dmitri's records,
/// and "who are the sons of Fyodor Pavlovitch?" lost Ivan.
fn split_read_apart(
    parent: &mut [usize],
    cards: &[Card],
    statements: &[Statement],
    asked: &[usize],
    key_edges: &[(usize, usize)],
    supplied: &[BTreeMap<String, BTreeSet<String>>],
    document: &str,
) -> Vec<Split> {
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let m = parent.len();
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for j in 0..m {
        let root = find(parent, j);
        groups.entry(root).or_default().push(j);
    }
    let reference = |j: usize| supplied[asked[j]].get(super::CHAPTER_SUBJECT_KEY);
    let mut splits = Vec::new();
    for members in groups.values().filter(|g| g.len() > 1) {
        let apart = members.iter().enumerate().any(|(x, &a)| {
            members[x + 1..].iter().any(|&b| {
                !super::apart::chapters_compatible(reference(a), reference(b))
                    || !super::apart::chapters_compatible(reference(b), reference(a))
            })
        });
        if !apart {
            continue;
        }
        debug!(
            document,
            statements = members.len(),
            "atlas/resolve: the cards' group holds two particulars one window read apart; only the fold, the keys and shared names join it"
        );
        let inside: BTreeSet<usize> = members.iter().copied().collect();
        for &j in members {
            parent[j] = j;
        }
        let mut join = |p: &mut [usize], a: usize, b: usize| {
            let (ra, rb) = (find(p, a), find(p, b));
            p[rb] = ra;
        };
        for card in cards {
            if let Some((&lead, rest)) = card.members.split_first() {
                if inside.contains(&lead) {
                    for &j in rest {
                        join(parent, lead, j);
                    }
                }
            }
        }
        for &(a, b) in key_edges {
            if inside.contains(&a) && inside.contains(&b) {
                join(parent, a, b);
            }
        }
        let mut first_named: HashMap<String, usize> = HashMap::new();
        for &j in members {
            for name in &statements[asked[j]].described.names {
                let key = fold(name);
                if key.is_empty() {
                    continue;
                }
                match first_named.get(&key) {
                    Some(&f) => join(parent, f, j),
                    None => {
                        first_named.insert(key, j);
                    }
                }
            }
            // The same reference of one window is one particular.
            if let Some(r) = reference(j) {
                for value in r {
                    match first_named.get(value) {
                        Some(&f) => join(parent, f, j),
                        None => {
                            first_named.insert(value.clone(), j);
                        }
                    }
                }
            }
        }
        // What the rebuild left: its parts, in document order, and which
        // two of them one window read apart.
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &j in members {
            parts.entry(find(parent, j)).or_default().push(j);
        }
        let parts: Vec<Vec<usize>> = parts.into_values().collect();
        let mut apart = BTreeSet::new();
        for (x, px) in parts.iter().enumerate() {
            for (y, py) in parts.iter().enumerate().skip(x + 1) {
                let read_apart = px.iter().any(|&a| {
                    py.iter().any(|&b| {
                        !super::apart::chapters_compatible(reference(a), reference(b))
                            || !super::apart::chapters_compatible(reference(b), reference(a))
                    })
                });
                if read_apart {
                    apart.insert((x, y));
                }
            }
        }
        splits.push(Split { parts, apart });
    }
    splits
}

/// A group [`split_read_apart`] undid: the parts its rebuild left (positions
/// in `asked`, each part's in document order) and the pairs of parts one
/// window's reader read apart (indexes into `parts`, the smaller first).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Split {
    pub parts: Vec<Vec<usize>>,
    pub apart: BTreeSet<(usize, usize)>,
}

/// Ask a split group again, its parts as cards, told which parts a window's
/// reader read apart; join the parts as the answer groups them, unless the
/// answer puts two parts read apart together, leaves a part out or places
/// one twice: then the rebuild stands. Asked only when the split left more
/// than two parts, since two parts read apart are two particulars already.
/// Why: the split trusted none of the model's joins, so a statement whose
/// names never meet the others' was left alone even where the model was
/// right about it. On brothers-karamazov-book-1-doc (2026-12-07) Qwen4
/// grouped Sofya Ivanovna, the general's widow (read apart from her in one
/// window) and "Alyosha's mother" (the crazy woman); the rebuild kept the
/// two Sofya cards and the widow's apart, and Alyosha's mother, whose names
/// meet neither, became a record of her own. Returns the calls made.
#[allow(clippy::too_many_arguments)]
async fn ask_split(
    parent: &mut [usize],
    split: &Split,
    criterion: &Criterion,
    rule: &str,
    doc: Document<'_>,
    statements: &[Statement],
    asked: &[usize],
    infer: &InferenceFn,
) -> u32 {
    if split.parts.len() <= 2 {
        return 0;
    }
    let window: Vec<Card> = split
        .parts
        .iter()
        .map(|p| Card {
            members: p.clone(),
            met: BTreeMap::new(),
        })
        .collect();
    let mut prompt = prompt(criterion, rule, doc, statements, asked, &window, &[], &[]);
    let pairs: Vec<String> = split
        .apart
        .iter()
        .map(|(x, y)| format!("{} and {}", x + 1, y + 1))
        .collect();
    prompt.user.push_str(&format!(
        "\nA reader read these cards as different particulars, each pair in one passage: {}. Never put such a pair in one group.",
        pairs.join("; ")
    ));
    debug!(document = doc.id, parts = split.parts.len(), user = %prompt.user, "atlas/resolve: a split group asked again");
    let judged = match infer(&prompt, None).await {
        Ok(raw) => judge(&raw, window.len(), 0),
        Err(e) => Err(Refusal::NoAnswer {
            reason: format!("call failed: {e:#}"),
        }),
    };
    let placed: Option<Vec<usize>> = judged
        .ok()
        .and_then(|j| j.cards.into_iter().collect::<Result<Vec<_>, _>>().ok());
    let Some(placed) = placed else {
        warn!(
            document = doc.id,
            "atlas/resolve: a split group's second answer is refused; the rebuild stands"
        );
        return 1;
    };
    if split.apart.iter().any(|&(x, y)| placed[x] == placed[y]) {
        warn!(document = doc.id, "atlas/resolve: a split group's second answer joins parts a reader read apart; the rebuild stands");
        return 1;
    }
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut first: HashMap<usize, usize> = HashMap::new();
    for (x, g) in placed.iter().enumerate() {
        let lead = split.parts[x][0];
        match first.get(g) {
            Some(&other) => {
                let (a, b) = (find(parent, other), find(parent, lead));
                parent[b] = a;
            }
            None => {
                first.insert(*g, lead);
            }
        }
    }
    1
}

/// What code read from one window's answer.
#[derive(Debug, PartialEq)]
pub(super) struct Judged {
    /// Per statement card, the group (index into `records`) it was placed in.
    pub cards: Vec<Result<usize, Refusal>>,
    /// Per group, the record cards in it (positions in `shown`).
    pub records: Vec<BTreeSet<usize>>,
    /// Card numbers the answer named that the window did not show.
    pub unknown: usize,
}

/// Judge one window's answer: `n` statement cards numbered 1..=n, then `r`
/// record cards numbered n+1..=n+r. A statement card in no group is
/// unanswered, in two groups duplicated; a number named twice in one group
/// counts once; an unknown number is ignored and counted.
pub(super) fn judge(raw: &str, n: usize, r: usize) -> Result<Judged, Refusal> {
    #[derive(serde::Deserialize)]
    struct Answer {
        groups: Vec<Vec<i64>>,
    }
    let text = strip_think(raw);
    let answer: Answer = serde_json::from_str(text.trim()).map_err(|e| {
        let head: String = raw.chars().take(200).collect();
        Refusal::NoAnswer {
            reason: format!("not the schema's JSON: {e}; head {head:?}"),
        }
    })?;
    let mut groups_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut records: Vec<BTreeSet<usize>> = Vec::new();
    let mut unknown = 0;
    for (g, group) in answer.groups.iter().enumerate() {
        let mut recs = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for &k in group {
            if !seen.insert(k) {
                continue;
            }
            match usize::try_from(k) {
                Ok(k) if (1..=n).contains(&k) => groups_of[k - 1].push(g),
                Ok(k) if (n + 1..=n + r).contains(&k) => {
                    recs.insert(k - n - 1);
                }
                _ => {
                    unknown += 1;
                    debug!(
                        card = k,
                        "atlas/resolve: the cards' answer names a card not shown; ignored"
                    );
                }
            }
        }
        records.push(recs);
    }
    let cards = groups_of
        .into_iter()
        .map(|gs| match gs.as_slice() {
            [g] => Ok(*g),
            [] => Err(Refusal::Unanswered),
            _ => Err(Refusal::Duplicated),
        })
        .collect();
    Ok(Judged {
        cards,
        records,
        unknown,
    })
}

/// A reply's JSON after any leading reasoning block a model wrote first.
fn strip_think(raw: &str) -> &str {
    match raw.find("</think>") {
        Some(at) => &raw[at + "</think>".len()..],
        None => raw,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prompt(
    criterion: &Criterion,
    rule: &str,
    doc: Document<'_>,
    statements: &[Statement],
    asked: &[usize],
    window: &[Card],
    shown: &[(usize, &Proposal)],
    records: &[Record],
) -> ChatPrompt {
    let mut u = format!("Type: {}", criterion.type_name);
    if !criterion.description.is_empty() {
        u.push_str(&format!(" ({})", criterion.description));
    }
    u.push_str(&format!("\nSame particular when: {rule}\n\nCards:\n"));
    for (k, card) in window.iter().enumerate() {
        u.push_str(&statement_card(k + 1, card, doc, statements, asked));
        u.push('\n');
    }
    for (k, &(r, proposal)) in shown.iter().enumerate() {
        u.push_str(&format!(
            "{}. existing record {}",
            window.len() + k + 1,
            describe(&records[r], &reasons(proposal), doc.id)
        ));
    }
    u.push_str("\nAnswer the groups of card numbers.");
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["groups"],
        "properties": {"groups": {"type": "array", "items": {
            "type": "array", "minItems": 1, "items": {"type": "integer"}}}}
    });
    let cards = window.len() + shown.len();
    let mut prompt = ChatPrompt::new(SYSTEM, u)
        .with_phase_id("resolve_cards")
        .with_temperature(0.0)
        .with_max_output_tokens((256 + 16 * cards as u32).min(4000));
    // Untitled: the wire sends a schema's label as its `title`
    // (`oicp_client::titled_schema`). Titled `resolve_cards`, `resolve` or
    // `partition`, deepseek-flash answered both SEP articles' position cards
    // as `{"groups": [{"groups": ...}]}`, which `judge` refuses; untitled,
    // the same prompt answered the schema (2026-11-01, spike8 port-a2).
    prompt.response_schema = Some(schema);
    prompt
}

/// One card: the names its statements' readers gave them, then up to
/// `CARD_LINES` lines of the document, each statement's own lines in turn.
pub(super) fn statement_card(
    k: usize,
    card: &Card,
    doc: Document<'_>,
    statements: &[Statement],
    asked: &[usize],
) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for &j in &card.members {
        let s = &statements[asked[j]];
        for n in &s.described.names {
            if !names.contains(&n.as_str()) {
                names.push(n);
            }
        }
        let line = line_around(doc.body, s.start, s.end);
        if !line.is_empty() && !lines.contains(&line) {
            lines.push(line);
        }
    }
    let mut out = match names.split_first() {
        Some((first, [])) => format!("{k}. name: {first}"),
        Some((first, rest)) => format!(
            "{k}. name: {first}; other names: {}",
            rest.iter().take(7).copied().collect::<Vec<_>>().join(" | ")
        ),
        None => format!("{k}. name: (none)"),
    };
    for line in lines.iter().take(CARD_LINES) {
        out.push_str(&format!("\n   - {line}"));
    }
    out
}

/// The statement's lines (`passage::lines_of`), cut to `LINE_BYTES` around
/// its own words when longer, each cut end marked.
fn line_around(body: &str, start: usize, end: usize) -> String {
    let line = lines_of(body, start, end);
    if line.len() <= LINE_BYTES {
        return line;
    }
    let words = super::super::resolution_documents::fold_ws(body.get(start..end).unwrap_or(""));
    let at = line.find(&words).unwrap_or(0);
    let spare = LINE_BYTES.saturating_sub(words.len());
    let mut lo = at.saturating_sub(spare / 2);
    let mut hi = (at + words.len() + spare / 2).min(line.len());
    if hi - lo < LINE_BYTES {
        lo = hi.saturating_sub(LINE_BYTES);
    }
    hi = hi.min(lo + LINE_BYTES).max(lo);
    while !line.is_char_boundary(lo) {
        lo += 1;
    }
    while !line.is_char_boundary(hi) {
        hi -= 1;
    }
    let mut out = String::new();
    if lo > 0 {
        out.push('…');
    }
    out.push_str(line[lo..hi].trim());
    if hi < line.len() {
        out.push('…');
    }
    out
}

/// A name as the fold compares it (partition.py `fold`): case, punctuation,
/// a leading article and whitespace dropped; apostrophes kept.
pub(super) fn fold(name: &str) -> String {
    // Diacritics fold: "al-Fārābī" and "al-Farabi" are one name. On all of
    // SEP the two spellings were two records, and a later mention the model
    // put with both was refused (2026-12-19).
    use unicode_normalization::UnicodeNormalization;
    let bare: String = name
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    let lowered = bare.to_lowercase().replace('’', "'");
    let spaced: String = lowered
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '\'' || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect();
    let trimmed = spaced.trim();
    let rest = ["the", "a", "an"]
        .iter()
        .find_map(|article| {
            let tail = trimmed.strip_prefix(article)?;
            tail.starts_with(char::is_whitespace)
                .then(|| tail.trim_start())
        })
        .unwrap_or(trimmed);
    rest.split_whitespace().collect::<Vec<_>>().join(" ")
}

const PARTICLES: [&str; 3] = ["van", "de", "von"];

/// A person's name as surname and given name (partition.py `surname_parts`):
/// its capitalised words and particles, the last (with a particle before it)
/// the surname, the first the given name when there are two or more. `None`
/// for a name with no capitalised word ("the incompatibilist").
pub(super) fn surname_parts(name: &str) -> Option<(String, String)> {
    if fold(name)
        .replace("'s", "")
        .split_whitespace()
        .next()
        .is_none()
    {
        return None;
    }
    // A word is capitalised when any of its hyphened parts is: "al-Farabi".
    let capital = |t: &str| {
        t.split('-')
            .any(|p| p.chars().next().is_some_and(char::is_uppercase))
    };
    if !name.split_whitespace().any(capital) {
        return None;
    }
    let spaced = name.replace('.', ". ");
    let caps: Vec<&str> = spaced
        .split_whitespace()
        .filter(|t| capital(t) || PARTICLES.contains(t))
        .collect();
    let last = caps.len().checked_sub(1)?;
    let surname = if caps.len() > 1 && PARTICLES.contains(&caps[last - 1]) {
        caps[last - 1..].join(" ")
    } else {
        caps[last].to_string()
    };
    let given = if caps.len() > 1 && !PARTICLES.contains(&caps[0]) {
        fold(caps[0])
    } else {
        String::new()
    };
    let surname = fold(&surname);
    (!surname.is_empty()).then_some((surname, given))
}

/// The person name fold (A1b), over the asked statements of one document:
/// statements one of whose folded names is the same are one card, and a
/// surname joins every name with that surname ("Lewis", "D. Lewis", "David
/// Lewis") unless two different given initials share it in the document.
/// Cards come in document order of their first statement.
pub(super) fn fold_names(statements: &[Statement], asked: &[usize]) -> Vec<Card> {
    let m = asked.len();
    let mut edges: Vec<(usize, usize, String)> = Vec::new();
    let mut first_named: HashMap<String, usize> = HashMap::new();
    // surname -> (statement, given name) in document order
    let mut by_surname: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    for (j, &i) in asked.iter().enumerate() {
        for name in &statements[i].described.names {
            let key = fold(name);
            if key.is_empty() {
                continue;
            }
            match first_named.get(&key) {
                Some(&f) if f != j => edges.push((f, j, key)),
                Some(_) => {}
                None => {
                    first_named.insert(key, j);
                }
            }
            if let Some((surname, given)) = surname_parts(name) {
                by_surname.entry(surname).or_default().push((j, given));
            }
        }
    }
    for (surname, xs) in &by_surname {
        let initials: BTreeSet<char> = xs.iter().filter_map(|(_, g)| g.chars().next()).collect();
        if initials.len() > 1 {
            debug!(%surname, ?initials, "atlas/resolve: two given names share a surname in this document; the surname joins nothing");
            continue;
        }
        let first = xs[0].0;
        for (j, _) in &xs[1..] {
            if *j != first {
                edges.push((first, *j, surname.clone()));
            }
        }
    }
    let mut adjacent: Vec<Vec<(usize, &str)>> = vec![Vec::new(); m];
    for (a, b, name) in &edges {
        adjacent[*a].push((*b, name));
        adjacent[*b].push((*a, name));
    }
    let mut seen = vec![false; m];
    let mut cards = Vec::new();
    for start in 0..m {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut card = Card::single(start);
        let mut queue = vec![start];
        while let Some(at) = queue.pop() {
            for &(next, name) in &adjacent[at] {
                if !seen[next] {
                    seen[next] = true;
                    card.met.insert(next, (at, name.to_string()));
                    card.members.push(next);
                    queue.push(next);
                }
            }
        }
        card.members.sort_unstable();
        cards.push(card);
    }
    cards
}

/// Trace each statement the name fold carried: where it went to the record
/// the statement it met went to, its outcome is `Decision::Folded`, so the
/// trace says the fold, not the model, put it there. Where a veto parted the
/// two, its own outcome stands.
pub(super) fn trace_folds(
    statements: &[Statement],
    folded_with: &[Option<(usize, String)>],
    outcomes: &mut [Option<StatementOutcome>],
) {
    for (i, f) in folded_with.iter().enumerate() {
        let Some((w, name)) = f else { continue };
        let theirs = outcomes[*w]
            .as_ref()
            .and_then(|o| o.outcome.record().map(str::to_string));
        let Some(o) = outcomes[i].as_mut() else {
            continue;
        };
        match (o.outcome.record(), theirs) {
            (Some(mine), Some(theirs)) if mine == theirs => {
                o.outcome = Outcome::Decided(Decision::Folded {
                    record: theirs,
                    with: statements[*w].id.clone(),
                    name: name.clone(),
                });
                o.by = o.outcome.by();
                debug!(statement = %o.statement, with = %statements[*w].id, %name, "atlas/resolve: decided by the person name fold");
            }
            _ => {
                debug!(statement = %o.statement, with = %statements[*w].id, %name, outcome = o.outcome.label(), "atlas/resolve: a folded statement parted from the one it met; its own outcome stands");
            }
        }
    }
}

#[cfg(test)]
#[path = "cards_tests.rs"]
mod tests;
