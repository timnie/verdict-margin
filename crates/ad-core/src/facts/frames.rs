//! Compare relation slots, not bags of words. These are local alerts, never
//! permission to adopt text. Unknown frames stay with the normal safety policy.
use super::{body, FactKind, BREAKS};

// Event, reference and ordering are separate slots. Keep the verb in the
// identity so that a change in the event cannot look like a reordering.
fn event_order(s: &str) -> Option<(&str, &str, &str, bool)> {
    let s = body(s);
    if !s.chars().all(|c| ('一'..='鿿').contains(&c))
        || s.contains(['不', '未', '若', '仅', '或', '且', '非'])
    {
        return None;
    }
    for (marker, before) in [("前", true), ("后", false)] {
        if let Some((reference, event)) = s.split_once(marker) {
            let (event, reference) = if let Some(object) = event.strip_prefix("已完成") {
                (object, reference)
            } else if event == "完成" {
                reference.split_once("已在")?
            } else {
                continue;
            };
            return Some(("完成", event, reference, before));
        }
    }
    let (event, reference, before) = if let Some((event, tail)) = s.split_once('在') {
        let before = tail.ends_with("以前");
        (
            event,
            tail.strip_suffix(if before { "以前" } else { "以后" })?,
            before,
        )
    } else {
        let (event, reference) = s.split_once("先于").or_else(|| s.split_once("早于"))?;
        (event, reference, true)
    };
    let object = event
        .strip_prefix("恢复")
        .or_else(|| event.strip_suffix("恢复"))?;
    Some(("恢复", object, reference, before))
}

pub(super) fn time_change(a: &str, b: &str) -> Option<FactKind> {
    let (v, x, y, d) = event_order(a)?;
    let (w, u, t, e) = event_order(b)?;
    if (v, x, y) != (w, u, t) || x.is_empty() || y.is_empty() || x == y {
        return None;
    }
    Some(if d == e {
        FactKind::SameComparison
    } else {
        FactKind::TimeOrder
    })
}

// A figure pointing out an extremum is a literal depiction. Keep the
// qualifier warning for inferences ("indicates that ...") and other claims.
pub(crate) fn same_plot_feature(a: &str, b: &str) -> bool {
    fn feature(s: &str) -> Option<(&str, &str)> {
        let (subject, rest) = body(s).split_once(' ')?;
        if subject != "The" {
            return None;
        }
        let (figure, description) = rest.split_once(' ')?;
        let (verb, object) = description.split_once(' ')?;
        let shape = object.strip_prefix("a local ")?;
        (matches!(figure, "graph" | "plot" | "chart")
            && matches!(verb, "indicates" | "shows")
            && matches!(
                shape,
                "crest" | "valley" | "peak" | "trough" | "maximum" | "minimum"
            ))
        .then_some((figure, shape))
    }
    feature(a).is_some_and(|slots| feature(b) == Some(slots))
}

// Permit sentence capitalization on a moved common noun, but keep IDs intact.
fn same_label(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let split = |s: &str| s.find(' ').unwrap_or(s.len());
    let (x, rest) = a.split_at(split(a));
    let (y, tail) = b.split_at(split(b));
    rest == tail
        && x.len() > 1
        && x.eq_ignore_ascii_case(y)
        && x.as_bytes()[1..].iter().all(u8::is_ascii_lowercase)
        && y.as_bytes()[1..].iter().all(u8::is_ascii_lowercase)
}

// Subject + verb + directional quantifier + measure + than + reference.
// Each normalized relation stores the larger operand first. Require the full
// predicate and measure, so a change from fuel to time cannot cancel a swap.
fn metric(s: &str) -> Option<(&str, &str, &str, &str)> {
    let (lhs, rhs) = body(s).split_once(" than ")?;
    if !s.is_ascii() || body(s).contains(BREAKS) || rhs.contains(" than ") {
        return None;
    }
    for (op, less) in [(" more ", false), (" less ", true), (" fewer ", true)] {
        let Some((head, unit)) = lhs.split_once(op) else {
            continue;
        };
        let (subject, verb) = head.rsplit_once(' ')?;
        if [subject, verb, unit, rhs].iter().any(|part| {
            part.is_empty()
                || !part.bytes().all(|c| c.is_ascii_alphabetic() || c == b' ')
                || part.split_whitespace().any(|w| {
                    [
                        "if", "not", "no", "only", "than", "more", "less", "fewer", "and", "or",
                    ]
                    .iter()
                    .any(|op| w.eq_ignore_ascii_case(op))
                })
        }) {
            return None;
        }
        return Some(if less {
            (rhs, verb, unit, subject)
        } else {
            (subject, verb, unit, rhs)
        });
    }
    None
}

// A reciprocal is exact only for the same verb, quantity kind and two
// plain labels. "Nearly twice" and conditional claims are outside this form.
fn reciprocal(s: &str) -> Option<(&str, &str, &str, &str)> {
    let s = body(s);
    let label = |text: &str| {
        let (noun, id) = text.split_once(' ').unwrap_or((text, ""));
        !noun.is_empty()
            && noun.bytes().all(|c| c.is_ascii_alphabetic())
            && (id.is_empty() || id.len() == 1 && id.as_bytes()[0].is_ascii_uppercase())
    };
    for (op, reverse) in [
        (" twice as ", false),
        (" half as ", true),
        (" double what ", false),
        (" half what ", true),
    ] {
        let Some((head, tail)) = s.split_once(op) else {
            continue;
        };
        let (subject, verb) = head.rsplit_once(' ')?;
        // In "A paid double what B paid" the second predicate must
        // repeat the first. An unlike measure cannot cancel a role swap.
        let (quantity, reference) = if op.ends_with("what ") {
            let (reference, repeated) = tail.rsplit_once(' ')?;
            if repeated != verb {
                return None;
            }
            ("what", reference)
        } else {
            let (quantity, reference) = tail.split_once(" as ")?;
            if !matches!(quantity, "much" | "many") {
                return None;
            }
            (quantity, reference)
        };
        if !label(subject)
            || !label(reference)
            || verb.is_empty()
            || !verb.bytes().all(|c| c.is_ascii_lowercase())
            || same_label(subject, reference)
        {
            return None;
        }
        return Some(if reverse {
            (reference, verb, quantity, subject)
        } else {
            (subject, verb, quantity, reference)
        });
    }
    None
}

pub(super) fn metric_change(a: &str, b: &str) -> Option<FactKind> {
    let ((l, v, m, r), (x, w, n, y)) = metric(a).zip(metric(b)).or_else(|| {
        let pair @ ((l, _, _, r), (x, _, _, y)) = reciprocal(a).zip(reciprocal(b))?;
        ((same_label(l, x) && same_label(r, y)) || (same_label(l, y) && same_label(r, x)))
            .then_some(pair)
    })?;
    if v != w || m != n {
        return None;
    }
    Some(if same_label(l, x) && same_label(r, y) {
        FactKind::SameComparison
    } else {
        FactKind::Comparison
    })
}

// Bind arguments before inspecting polarity. "A was followed by B"
// has the same roles as "B followed A". For membership the collection
// is the actor even in "A was excluded from B".
struct Relation<'a> {
    actor: &'a str,
    object: &'a str,
    axis: FactKind,
    positive: bool,
}

fn relation(s: &str) -> Option<Relation<'_>> {
    use FactKind::*;
    let s = body(s);
    if s.contains(BREAKS) {
        return None;
    }
    for (i, _) in s.match_indices(' ') {
        let (subject, rest) = (&s[..i], &s[i + 1..]);
        if matches!(subject, "The" | "An" | "A") {
            continue; // "The delay" is a subject, not an action by "The".
        }
        let Some((verb, complement)) = rest.split_once(' ') else {
            break;
        };
        // Particles can bracket the object. Compare its entire span and
        // the governing subject, not the fragments produced by the diff.
        let phrase = match verb {
            "set" | "sets" => complement
                .strip_prefix("back ")
                .or_else(|| complement.strip_suffix(" back"))
                .map(|o| (Effect, false, o)),
            "bring" | "brings" | "brought" => complement
                .strip_suffix(" forward")
                .or_else(|| complement.strip_prefix("forward "))
                .map(|o| (Effect, true, o)),
            "hold" | "holds" | "held" => complement
                .strip_prefix("on to ")
                .map(|o| (Membership, true, o)),
            "throw" | "throws" | "threw" => complement
                .strip_prefix("away ")
                .or_else(|| complement.strip_suffix(" away"))
                .map(|o| (Membership, false, o)),
            "ahead" if subject.ends_with(" took place") => {
                complement.strip_prefix("of ").map(|o| (TimeOrder, true, o))
            }
            "before" | "after" if subject.ends_with(" took place") => {
                Some((TimeOrder, verb == "before", complement))
            }
            _ => None,
        };
        if let Some((axis, positive, object)) = phrase {
            return (!subject.is_empty() && !object.is_empty()).then_some(Relation {
                actor: subject,
                object,
                axis,
                positive,
            });
        }
        let (axis, positive) = match verb {
            "prior" | "subsequent" if complement.starts_with("to ") => {
                let object = complement.strip_prefix("to ")?;
                if subject.is_empty() || object.is_empty() {
                    return None;
                }
                return Some(Relation {
                    actor: subject,
                    object,
                    axis: TimeOrder,
                    positive: verb == "prior",
                });
            }
            "delay" | "delays" | "delayed" => (Effect, false),
            "hasten" | "hastens" | "hastened" => (Effect, true),
            "discard" | "discards" | "discarded" => (Membership, false),
            "keep" | "keeps" | "retain" | "retains" => (Membership, true),
            "preceded" | "precedes" => (TimeOrder, true),
            "followed" | "follows" => (TimeOrder, false),
            "omitted" | "excluded" | "left" => (Membership, false),
            "included" | "retained" | "kept" => (Membership, true),
            _ => match predicate(verb) {
                Some((Effect, dir)) => (Effect, dir),
                _ => continue,
            },
        };
        let aux = subject
            .rsplit_once(' ')
            .filter(|(_, v)| matches!(*v, "was" | "were" | "is" | "are"));
        let (actor, object) = if let Some((patient, _)) = aux {
            let agent = match (verb, axis, positive) {
                (_, Membership, _) if complement.starts_with("by ") => {
                    complement.strip_prefix("by ")?
                }
                ("left", _, _) => complement.strip_prefix("out of ")?,
                (_, Membership, true) => complement.strip_prefix("in ")?,
                (_, Membership, false) => complement.strip_prefix("from ")?,
                _ => complement.strip_prefix("by ")?,
            };
            (agent, patient)
        } else if verb == "left" {
            continue;
        } else {
            (subject, complement)
        };
        if actor.is_empty() || object.is_empty() || same_label(actor, object) {
            return None;
        }
        return Some(Relation {
            actor,
            object,
            axis,
            positive,
        });
    }
    None
}

fn population(s: &str) -> Option<(&str, &str)> {
    let s = body(s);
    // Universal copular claims about a group. Exclude multiword
    // qualifications and passive verbs from the category slot.
    if let Some((group, category)) = s.strip_prefix("All ").and_then(|s| s.split_once(" were ")) {
        return (matches!(
            group,
            "respondents" | "interviewees" | "participants" | "subjects"
        ) && category.ends_with('s')
            && category.bytes().all(|c| c.is_ascii_lowercase()))
        .then_some((group, category));
    }
    for predicate in [
        " consisted of ",
        " consists of ",
        " comprised ",
        " comprises ",
        " was composed of ",
    ] {
        if let Some((group, members)) = s.split_once(predicate) {
            let head = group.split_whitespace().next_back()?;
            return (matches!(
                head,
                "sample" | "cohort" | "group" | "population" | "participants"
            ) && !members.is_empty())
            .then_some((group, members));
        }
    }
    None
}

// A temporal adjunct moved intact between the start and end is not deleted.
// Require the entire main clause and the exact temporal object to survive.
pub(crate) fn moved_adjunct(front: &str, end: &str) -> bool {
    let front = body(front);
    let Some((phrase, clause)) = front.split_once(", ").or_else(|| {
        let event = front.strip_prefix("At ")?;
        let (name, main) = event.split_once(' ')?;
        Some((&front[..3 + name.len()], main))
    }) else {
        return false;
    };
    let Some((prep, event)) = phrase.split_once(' ') else {
        return false;
    };
    if !matches!(prep, "After" | "Before" | "At")
        || !event.bytes().all(|c| c.is_ascii_lowercase())
        || event.is_empty()
        || clause.contains(BREAKS)
    {
        return false;
    }
    body(end)
        .strip_suffix(event)
        .and_then(|s| s.strip_suffix(' '))
        .and_then(|s| s.rsplit_once(' '))
        .is_some_and(|(main, p)| p.eq_ignore_ascii_case(prep) && same_label(main, clause))
}

// Preserve the action when it changes grammatical form, for example
// "reviewed independently" vs "held a joint review".
fn mode(s: &str) -> Option<(&str, bool)> {
    let (head, tail) = s.rsplit_once(' ')?;
    let (action, joint) = match tail {
        "separately" | "independently" => (head.strip_suffix("ed")?, false),
        "jointly" | "together" => (head.strip_suffix("ed")?, true),
        _ => {
            let (intro, adj) = head.rsplit_once(' ')?;
            if !matches!(
                intro,
                "met for a" | "met for" | "held" | "held a" | "conducted" | "conducted a"
            ) {
                return None;
            }
            let noun = tail.strip_suffix('s').unwrap_or(tail);
            let joint = match adj {
                "joint" => true,
                "separate" | "independent" => false,
                _ => return None,
            };
            (noun.strip_suffix("ion").unwrap_or(noun), joint)
        }
    };
    (action.len() >= 3 && !action.contains(' ')).then_some((action, joint))
}

fn activity(s: &str) -> Option<(&str, bool)> {
    let (head, together) = [
        (" in isolation", false),
        (" on their own", false),
        (" in concert", true),
        (" independently", false),
        (" separately", false),
        (" as a team", true),
        (" jointly", true),
        (" together", true),
    ]
    .into_iter()
    .find_map(|(tail, mode)| s.strip_suffix(tail).map(|head| (head, mode)))?;
    let (actor, verb) = head.rsplit_once(' ')?;
    if !actor.ends_with('s') || !verb.ends_with("ed") || head.contains(BREAKS) {
        return None;
    }
    Some((head, together))
}

// Strip shared context by whole words. An atomic edit can cut a multiword
// predicate in two, or absorb an unrelated adjacent word.
fn slot<'a>(mut x: &'a str, mut y: &'a str) -> Option<(&'a str, &'a str)> {
    let mut anchored = false;
    while let (Some((a, b)), Some((c, d))) = (x.split_once(' '), y.split_once(' ')) {
        if a != c {
            break;
        }
        (x, y) = (b.trim_start(), d.trim_start());
        anchored = true;
    }
    while let (Some((a, b)), Some((c, d))) = (x.rsplit_once(' '), y.rsplit_once(' ')) {
        if b != d {
            break;
        }
        if matches!((a, c), ("more", "less") | ("less", "more")) {
            break;
        }
        (x, y) = (a.trim_end(), c.trim_end());
        anchored = true;
    }
    anchored.then_some((x, y))
}

// Only compare these predicates as whole slots with shared context. In
// particular, never search for an opposite anywhere in the other sentence.
fn predicate(slot: &str) -> Option<(FactKind, bool)> {
    use FactKind::*;
    Some(match slot {
        "milder" | "less severe" | "less intense" => (Severity, false),
        "worse" | "more severe" | "more intense" => (Severity, true),
        "accelerate" | "accelerates" | "accelerated" | "sped up" | "speeds up" => (Effect, true),
        "slow" | "slows" | "slowed" | "slowed down" | "slows down" => (Effect, false),
        "included in" | "retained in" | "kept in" => (Membership, true),
        "excluded from" | "left out of" | "omitted from" => (Membership, false),
        "peak" => (Extremum, true),
        "trough" => (Extremum, false),
        _ => return None,
    })
}

pub(super) fn contrast(a: &str, b: &str) -> Option<FactKind> {
    use FactKind::*;
    if !a.is_ascii() || !b.is_ascii() || !a.contains(' ') || !b.contains(' ') {
        return None;
    }
    if let (Some(x), Some(y)) = (relation(a), relation(b)) {
        if x.axis == y.axis {
            let direct = same_label(x.actor, y.actor) && same_label(x.object, y.object);
            let swapped = same_label(x.actor, y.object) && same_label(x.object, y.actor);
            if direct && x.positive != y.positive
                || swapped && (x.axis != TimeOrder || x.positive == y.positive)
            {
                return Some(x.axis);
            }
        }
    }
    if let (Some((x, y)), Some((u, v))) = (population(a), population(b)) {
        return (x == u && y != v).then_some(Population);
    }
    // A manner adjunct modifies the same overt activity of the same
    // plural participants. Never infer coordination from "team" alone.
    if let (Some((x, l)), Some((y, r))) = (activity(body(a)), activity(body(b))) {
        if x == y && l != r {
            return Some(Collaboration);
        }
    }
    let (x, y) = slot(body(a), body(b))?;
    if !body(a).contains(BREAKS) && !body(b).contains(BREAKS) {
        let prefix = body(a).split_once(x)?.0;
        if !prefix.is_empty() && prefix == body(b).split_once(y)?.0 {
            match (x, y) {
                ("weakened", "intensified") | ("intensified", "weakened") => return Some(Severity),
                ("crest", "valley") | ("valley", "crest") if prefix.ends_with(" local ") => {
                    return Some(Extremum)
                }
                _ => {}
            }
        }
    }
    if let (Some((action, left)), Some((other, right))) = (mode(x), mode(y)) {
        return (action == other && left != right).then_some(Collaboration);
    }
    if x.len().max(y.len()) > 24 {
        return None;
    }
    let (axis, dir) = predicate(&x.to_ascii_lowercase())?;
    (predicate(&y.to_ascii_lowercase()) == Some((axis, !dir))).then_some(axis)
}
