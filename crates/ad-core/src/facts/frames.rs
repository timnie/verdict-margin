//! Compare relation slots, not bags of words. These are local alerts, never
//! permission to adopt text. Unknown frames stay with the normal safety policy.
use super::{body, FactKind, BREAKS};

type CnEvent<'a> = (&'a str, &'a str);

const CN_TIME_MARKERS: [(&str, bool); 6] = [
    ("之前", true),
    ("以前", true),
    ("之后", false),
    ("以后", false),
    ("前", true),
    ("后", false),
];

const GROUP_NOUNS: [&str; 8] = [
    "respondent",
    "interviewee",
    "participant",
    "subject",
    "patient",
    "student",
    "member",
    "volunteer",
];

fn matches_regular_verb(word: &str, stem: &str) -> bool {
    if word == stem {
        return true;
    }
    if let Some(root) = stem
        .strip_suffix('y')
        .filter(|r| !r.ends_with(['a', 'e', 'i', 'o', 'u']))
    {
        return word
            .strip_prefix(root)
            .is_some_and(|s| matches!(s, "ies" | "ied"));
    }
    if stem.ends_with('e') {
        return word
            .strip_prefix(stem)
            .is_some_and(|s| matches!(s, "s" | "d"));
    }
    word.strip_prefix(stem)
        .is_some_and(|s| matches!(s, "s" | "es" | "ed"))
}

fn any_verb(word: &str, stems: &[&str]) -> bool {
    word.bytes().all(|b| b.is_ascii_lowercase())
        && stems.iter().any(|stem| matches_regular_verb(word, stem))
}

fn cn_event_chars(e: CnEvent<'_>) -> usize {
    e.0.chars().count() + e.1.chars().count()
}

// Match identical CJK event phrases or two-part VO/SV rotations (each part >= 2
// chars, e.g. 恢复送水 / 送水恢复, 结束巡查 / 巡查结束, 完成清扫 / 清扫完成).
fn same_cn_event(a: CnEvent<'_>, b: CnEvent<'_>) -> bool {
    if a.0.len() + a.1.len() != b.0.len() + b.1.len() {
        return false;
    }
    let ac = || a.0.chars().chain(a.1.chars());
    let bc = || b.0.chars().chain(b.1.chars());
    let n = ac().count();
    if n < 2 {
        return false;
    }
    ac().eq(bc()) || (n >= 4 && (2..=n - 2).any(|k| ac().skip(k).chain(ac().take(k)).eq(bc())))
}

// Normalize Chinese temporal-sequence clauses to (earlier_event, later_event).
// Keep verb and noun together in each event slot so a changed event never looks
// like a reordering.
fn event_order(s: &str) -> Option<(CnEvent<'_>, CnEvent<'_>)> {
    let s = body(s);
    if s.is_empty()
        || !s.chars().all(|c| ('一'..='鿿').contains(&c))
        || s.contains(['不', '未', '若', '仅', '或', '且', '非', '只', '但', '的', '比'])
        || s.contains("前后")
        || ["高于", "低于", "大于", "小于", "优于", "劣于", "多于", "少于"]
            .iter()
            .any(|op| s.contains(op))
    {
        return None;
    }
    for (op, lhs_first) in [
        ("先于", true),
        ("早于", true),
        ("晚于", false),
        ("后于", false),
        ("迟于", false),
    ] {
        if let Some((a, b)) = s.split_once(op) {
            if a.contains('于') || b.contains('于') {
                return None;
            }
            let (e1, e2) = ((a, ""), (b, ""));
            return Some(if lhs_first { (e1, e2) } else { (e2, e1) });
        }
    }
    if let Some((subj, tail)) = s.split_once("已在").or_else(|| s.split_once('在')) {
        if !subj.is_empty() && !tail.contains('在') && !subj.contains(['前', '后']) {
            for (marker, before) in CN_TIME_MARKERS {
                if let Some((reference, after)) = tail.split_once(marker) {
                    if reference.is_empty()
                        || reference.contains(['前', '后'])
                        || after.contains(['前', '后'])
                    {
                        continue;
                    }
                    let verb = ["就已", "已", "就", "才", "再"]
                        .into_iter()
                        .find_map(|p| after.strip_prefix(p))
                        .unwrap_or(after);
                    let (ev, rf) = ((subj, verb), (reference, ""));
                    return Some(if before { (ev, rf) } else { (rf, ev) });
                }
            }
        }
    }
    for (marker, before) in CN_TIME_MARKERS {
        if let Some((reference, tail)) = s.split_once(marker) {
            if reference.is_empty()
                || reference.contains(['前', '后'])
                || tail.contains(['前', '后'])
            {
                continue;
            }
            let particles: &[&str] = if before {
                &["就已", "已", "就", "先"]
            } else {
                &["方才", "随后", "才", "再", "已", "就"]
            };
            if let Some(event) = particles.iter().find_map(|p| tail.strip_prefix(p)) {
                if !event.is_empty() {
                    let (ev, rf) = ((event, ""), (reference, ""));
                    return Some(if before { (ev, rf) } else { (rf, ev) });
                }
            }
        }
    }
    if !s.contains(['前', '后', '在']) {
        if let Some((a, b)) = s.split_once('才') {
            if !a.ends_with(['刚', '人', '天']) && !b.starts_with(['能', '料']) && !b.contains('才') {
                return Some(((a, ""), (b, "")));
            }
        }
    }
    None
}

pub(super) fn time_change(a: &str, b: &str) -> Option<FactKind> {
    let (x1, x2) = event_order(a)?;
    let (y1, y2) = event_order(b)?;
    if cn_event_chars(x1) < 2 || cn_event_chars(x2) < 2 || same_cn_event(x1, x2) {
        return None;
    }
    if same_cn_event(x1, y1) && same_cn_event(x2, y2) {
        Some(FactKind::SameComparison)
    } else if same_cn_event(x1, y2) && same_cn_event(x2, y1) {
        Some(FactKind::TimeOrder)
    } else {
        None
    }
}

fn is_cn_population_group(group: &str) -> bool {
    group.chars().count() >= 2
        && !matches!(group, "前者" | "后者")
        && (group.ends_with([
            '者', '员', '生', '人', '户', '民', '师', '士', '众', '客', '徒', '童', '妇',
        ]) || [
            "样本", "人群", "群体", "对象", "被试", "受试", "病例", "队列", "实验组",
            "对照组", "干预组", "观察组", "治疗组", "样本组", "受试组", "员工", "职工",
            "社工", "护工", "义工", "专家", "学者",
        ]
        .iter()
        .any(|s| group.ends_with(s)))
}

// Universal copular claims about a Chinese study/human population group:
// "所有受访者都是学徒" / "受访者均为学徒" -> ("受访者", "学徒").
fn cn_population(s: &str) -> Option<(&str, &str)> {
    let s = body(s);
    if s.is_empty()
        || !s.chars().all(|c| ('一'..='鿿').contains(&c))
        || s.contains([
            '不', '未', '非', '若', '仅', '或', '且', '但', '的', '了', '着', '过', '已', '可',
            '能', '会', '应', '须',
        ])
    {
        return None;
    }
    let (group, category) = [
        ("均为", false),
        ("皆为", false),
        ("全为", false),
        ("均系", false),
        ("全是", false),
        ("都是", true),
        ("都为", true),
    ]
    .into_iter()
    .find_map(|(cop, needs_quant)| {
        let (subj, cat) = s.split_once(cop)?;
        let stripped = ["所有", "全部", "全体"]
            .into_iter()
            .find_map(|q| subj.strip_prefix(q));
        let group = match stripped {
            Some(g) => g,
            None if !needs_quant => subj,
            None => return None,
        };
        Some((group, cat))
    })?;
    if !is_cn_population_group(group)
        || !(2..=8).contains(&category.chars().count())
        || category.contains(['把', '被', '将', '由', '从', '向', '对', '于'])
    {
        return None;
    }
    Some((group, category))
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

// A reciprocal is exact only for the same verb, factor ratio, quantity kind
// and two plain labels. "Nearly twice" and conditional claims are outside this form.
fn reciprocal(s: &str) -> Option<(&str, &str, (u8, &str), &str)> {
    let s = body(s);
    let label = |text: &str| {
        let (noun, id) = text.split_once(' ').unwrap_or((text, ""));
        !noun.is_empty()
            && noun.bytes().all(|c| c.is_ascii_alphabetic())
            && (id.is_empty() || id.len() == 1 && id.as_bytes()[0].is_ascii_uppercase())
    };
    for (factor, ratio, reverse, allow_as) in [
        (" twice ", 2u8, false, true),
        (" double ", 2, false, false),
        (" half ", 2, true, true),
        (" triple ", 3, false, false),
        (" three times ", 3, false, true),
        (" a third ", 3, true, true),
        (" one third ", 3, true, true),
        (" one-third ", 3, true, true),
    ] {
        let Some((head, tail)) = s.split_once(factor) else {
            continue;
        };
        let (subject, verb) = head.rsplit_once(' ')?;
        // In "A paid double/twice what B paid" the second predicate must
        // repeat the first. An unlike measure cannot cancel a role swap.
        let (quantity, reference) = if let Some(rest) = tail.strip_prefix("what ") {
            let (reference, repeated) = rest.rsplit_once(' ')?;
            if repeated != verb {
                return None;
            }
            ("what", reference)
        } else if allow_as {
            let (quantity, reference) = tail.strip_prefix("as ")?.split_once(" as ")?;
            if !matches!(quantity, "much" | "many") {
                return None;
            }
            (quantity, reference)
        } else {
            continue;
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
            (reference, verb, (ratio, quantity), subject)
        } else {
            (subject, verb, (ratio, quantity), reference)
        });
    }
    None
}

pub(super) fn metric_change(a: &str, b: &str) -> Option<FactKind> {
    if let (Some((l, v, m, r)), Some((x, w, n, y))) = (metric(a), metric(b)) {
        return (v == w && m == n).then_some(if same_label(l, x) && same_label(r, y) {
            FactKind::SameComparison
        } else {
            FactKind::Comparison
        });
    }
    let ((l, v, (r1, q1), r), (x, w, (r2, q2), y)) = (reciprocal(a)?, reciprocal(b)?);
    if v != w || q1 != q2 {
        return None;
    }
    if same_label(l, x) && same_label(r, y) {
        Some(if r1 == r2 {
            FactKind::SameComparison
        } else {
            FactKind::Comparison
        })
    } else if same_label(l, y) && same_label(r, x) {
        Some(FactKind::Comparison)
    } else {
        None
    }
}

fn strip_occurrence_verb(subject: &str) -> Option<&str> {
    [
        " took place",
        " takes place",
        " take place",
        " occurred",
        " occurs",
        " occur",
        " happened",
        " happens",
        " happen",
        " came",
        " comes",
        " come",
    ]
    .into_iter()
    .find_map(|v| subject.strip_suffix(v).filter(|e| !e.is_empty()))
}

fn strip_the(s: &str) -> &str {
    s.strip_prefix("the ")
        .or_else(|| s.strip_prefix("The "))
        .unwrap_or(s)
}

fn strip_particle<'a>(complement: &'a str, particle: &str, passive: bool) -> Option<&'a str> {
    if passive {
        return if complement == particle {
            Some("")
        } else {
            complement.strip_prefix(particle)?.strip_prefix(' ')
        };
    }
    complement
        .strip_prefix(particle)
        .and_then(|r| r.strip_prefix(' '))
        .or_else(|| {
            complement
                .strip_suffix(particle)
                .and_then(|r| r.strip_suffix(' '))
        })
}

fn phrasal_relation<'a>(
    verb: &str,
    complement: &'a str,
    passive: bool,
) -> Option<(FactKind, bool, &'a str)> {
    use FactKind::*;
    if matches!(verb, "set" | "sets" | "put" | "puts") || any_verb(verb, &["push", "move"]) {
        if let Some(rem) = strip_particle(complement, "back", passive) {
            return Some((Effect, false, rem));
        }
    }
    if matches!(verb, "bring" | "brings" | "brought") || any_verb(verb, &["move", "push", "pull"]) {
        if let Some(rem) = strip_particle(complement, "forward", passive) {
            return Some((Effect, true, rem));
        }
    }
    if matches!(verb, "speed" | "speeds" | "sped") {
        return strip_particle(complement, "up", passive).map(|r| (Effect, true, r));
    }
    if any_verb(verb, &["slow"]) {
        return strip_particle(complement, "down", passive).map(|r| (Effect, false, r));
    }
    if matches!(verb, "hold" | "holds" | "held") {
        return strip_particle(complement, "on to", passive).map(|r| (Membership, true, r));
    }
    if matches!(verb, "throw" | "throws" | "threw" | "thrown") {
        return strip_particle(complement, "away", passive).map(|r| (Membership, false, r));
    }
    None
}

fn lexical_relation(verb: &str) -> Option<(FactKind, bool)> {
    use FactKind::*;
    if matches!(verb, "deferred") || any_verb(verb, &["delay", "postpone", "defer", "slow"]) {
        return Some((Effect, false));
    }
    if any_verb(verb, &["hasten", "expedite", "accelerate"]) {
        return Some((Effect, true));
    }
    if matches!(verb, "omitted" | "dropped" | "left")
        || any_verb(
            verb,
            &["discard", "omit", "exclude", "remove", "delete", "drop", "purge"],
        )
    {
        return Some((Membership, false));
    }
    if matches!(verb, "kept")
        || any_verb(verb, &["keep", "retain", "include", "preserve", "store"])
    {
        return Some((Membership, true));
    }
    if any_verb(verb, &["precede"]) {
        return Some((TimeOrder, true));
    }
    if any_verb(verb, &["follow"]) {
        return Some((TimeOrder, false));
    }
    None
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
        if matches!(verb, "prior" | "subsequent") && complement.starts_with("to ") {
            let object = complement.strip_prefix("to ")?;
            let actor = strip_occurrence_verb(subject).unwrap_or(subject);
            return (!actor.is_empty() && !object.is_empty() && !same_label(actor, object))
                .then_some(Relation {
                    actor,
                    object,
                    axis: TimeOrder,
                    positive: verb == "prior",
                });
        }
        if matches!(verb, "ahead" | "before" | "after") {
            if let Some(event) = strip_occurrence_verb(subject) {
                let (positive, object) = match verb {
                    "ahead" => (true, complement.strip_prefix("of ")?),
                    "before" => (true, complement),
                    _ => (false, complement),
                };
                return (!object.is_empty() && !same_label(event, object)).then_some(Relation {
                    actor: event,
                    object,
                    axis: TimeOrder,
                    positive,
                });
            }
            continue;
        }
        let aux = subject
            .rsplit_once(' ')
            .filter(|(_, v)| matches!(*v, "was" | "were" | "is" | "are"));
        let passive = aux.is_some();

        // Intransitive containment persistence: "<Item> remained/stayed in/on <Container>".
        if !passive && any_verb(verb, &["remain", "stay"]) {
            if let Some(container) = complement
                .strip_prefix("in ")
                .or_else(|| complement.strip_prefix("on "))
            {
                return (!subject.is_empty()
                    && !container.is_empty()
                    && !same_label(container, subject))
                .then_some(Relation {
                    actor: container,
                    object: subject,
                    axis: Membership,
                    positive: true,
                });
            }
            continue;
        }

        let (axis, positive, effective_comp, is_phrasal) =
            if let Some((ax, pos, rem)) = phrasal_relation(verb, complement, passive) {
                (ax, pos, rem, true)
            } else if let Some((ax, pos)) = lexical_relation(verb) {
                (ax, pos, complement, false)
            } else {
                continue;
            };
        let (actor, object) = if let Some((patient, _)) = aux {
            if is_phrasal && effective_comp.is_empty() {
                ("", patient)
            } else {
                let agent = match (verb, axis, positive) {
                    (_, Membership, _) if effective_comp.starts_with("by ") => {
                        effective_comp.strip_prefix("by ")?
                    }
                    ("left", _, _) => effective_comp.strip_prefix("out of ")?,
                    (_, Membership, true) => effective_comp
                        .strip_prefix("in ")
                        .or_else(|| effective_comp.strip_prefix("on "))?,
                    (_, Membership, false) => effective_comp
                        .strip_prefix("from ")
                        .or_else(|| effective_comp.strip_prefix("out of "))?,
                    _ => effective_comp.strip_prefix("by ")?,
                };
                if agent.is_empty() {
                    return None;
                }
                (agent, patient)
            }
        } else if verb == "left" {
            continue;
        } else {
            if effective_comp.is_empty()
                || (axis == Membership
                    && !is_phrasal
                    && ["in ", "on ", "from ", "by ", "to ", "below ", "above "]
                        .iter()
                        .any(|p| effective_comp.starts_with(p)))
            {
                return None;
            }
            (subject, effective_comp)
        };
        if object.is_empty() || (!actor.is_empty() && same_label(actor, object)) {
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

fn population(s: &str) -> Option<(&str, &str, bool)> {
    let s = body(s);
    // Universal copular claims about a group. Normalize plural "All <groups> were/are <cats>"
    // and distributive singular "Every/Each <group> was/is a/an <cat>" so equivalent
    // restatements stay quiet while category swaps are caught in either form.
    if let Some((group, category)) = s
        .strip_prefix("All ")
        .and_then(|s| s.split_once(" were ").or_else(|| s.split_once(" are ")))
    {
        let g = group
            .strip_suffix('s')
            .filter(|s| GROUP_NOUNS.contains(s))?;
        return (category.ends_with('s')
            && category.len() >= 2
            && category.bytes().all(|c| c.is_ascii_lowercase()))
        .then_some((g, category, true));
    }
    if let Some((group, raw_cat)) = s
        .strip_prefix("Every ")
        .or_else(|| s.strip_prefix("Each "))
        .and_then(|r| r.split_once(" was ").or_else(|| r.split_once(" is ")))
    {
        let cat = raw_cat
            .strip_prefix("a ")
            .or_else(|| raw_cat.strip_prefix("an "))?;
        return (GROUP_NOUNS.contains(&group)
            && !cat.is_empty()
            && !cat.ends_with('s')
            && cat.bytes().all(|c| c.is_ascii_lowercase()))
        .then_some((group, cat, false));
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
            .then_some((group, members, true));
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

struct Activity<'a> {
    raw_actor: &'a str,
    group_np: Option<(&'a str, bool)>, // (bare noun phrase, is_distributive_singular)
    verb: &'a str,
    together: bool,
}

fn same_plural_word(singular: &str, plural: &str) -> bool {
    plural
        .strip_suffix('s')
        .is_some_and(|p| p.eq_ignore_ascii_case(singular))
        || plural
            .strip_suffix("es")
            .is_some_and(|p| p.eq_ignore_ascii_case(singular))
        || singular
            .strip_suffix('y')
            .zip(plural.strip_suffix("ies"))
            .is_some_and(|(s, p)| p.eq_ignore_ascii_case(s))
}

fn same_distributive_plural(singular_np: &str, plural_np: &str) -> bool {
    let (sp, sh) = singular_np.rsplit_once(' ').unwrap_or(("", singular_np));
    let (pp, ph) = plural_np.rsplit_once(' ').unwrap_or(("", plural_np));
    (sp.is_empty() && pp.is_empty() || same_label(sp, pp)) && same_plural_word(sh, ph)
}

fn same_activity(a: &Activity<'_>, b: &Activity<'_>) -> bool {
    let actors_match = match (a.group_np, b.group_np) {
        (Some((sa, true)), Some((pb, false))) => same_distributive_plural(sa, pb),
        (Some((pa, false)), Some((sb, true))) => same_distributive_plural(sb, pa),
        (Some((xa, true)), Some((xb, true))) => xa == xb,
        _ => a.raw_actor == b.raw_actor,
    };
    if !actors_match {
        return false;
    }
    if a.verb == b.verb {
        return true;
    }
    match (a.group_np, b.group_np) {
        (Some((_, true)), Some((_, false))) => {
            a.verb.strip_suffix('s') == Some(b.verb) || a.verb.strip_suffix("es") == Some(b.verb)
        }
        (Some((_, false)), Some((_, true))) => {
            b.verb.strip_suffix('s') == Some(a.verb) || b.verb.strip_suffix("es") == Some(a.verb)
        }
        _ => false,
    }
}

fn activity(s: &str) -> Option<Activity<'_>> {
    let (head, together) = [
        (" in isolation", false),
        (" on their own", false),
        (" by themselves", false),
        (" in concert", true),
        (" in unison", true),
        (" independently", false),
        (" separately", false),
        (" individually", false),
        (" alone", false),
        (" solo", false),
        (" singly", false),
        (" as a team", true),
        (" as a group", true),
        (" collectively", true),
        (" collaboratively", true),
        (" jointly", true),
        (" together", true),
    ]
    .into_iter()
    .find_map(|(tail, mode)| s.strip_suffix(tail).map(|head| (head, mode)))?;
    if head.contains(BREAKS) {
        return None;
    }
    let (actor, verb) = head.rsplit_once(' ')?;
    if verb.len() < 3
        || !verb.bytes().all(|b| b.is_ascii_lowercase())
        || matches!(
            verb,
            "was" | "were" | "are" | "is" | "been" | "may" | "might" | "can" | "could"
                | "will" | "would" | "should" | "must" | "not" | "did" | "does" | "had"
                | "has" | "have"
        )
    {
        return None;
    }
    let alpha_np = |np: &str| {
        !np.is_empty()
            && np.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
            && !np.split_whitespace().any(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "the" | "a" | "an" | "some" | "few" | "many" | "one" | "no"
                )
            })
    };
    let group_np = if let Some(np) = actor
        .strip_prefix("Each ")
        .or_else(|| actor.strip_prefix("Every "))
    {
        Some((alpha_np(np) && !np.ends_with('s')).then_some((np, true))?)
    } else if !actor.ends_with('s') {
        return None;
    } else if let Some(np) = actor
        .strip_prefix("The ")
        .or_else(|| actor.strip_prefix("Both "))
        .or_else(|| actor.strip_prefix("All "))
    {
        alpha_np(np).then_some((np, false))
    } else if alpha_np(actor) && !actor.contains(' ') {
        Some((actor, false))
    } else {
        None
    };
    Some(Activity {
        raw_actor: actor,
        group_np,
        verb,
        together,
    })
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
        if matches!((a, c), ("more", "less") | ("less", "more"))
            || (b == "strength"
                && matches!(
                    (a, c),
                    ("lost", "gained")
                        | ("gained", "lost")
                        | ("loses", "gains")
                        | ("gains", "loses")
                        | ("lose", "gain")
                        | ("gain", "lose")
                ))
        {
            break;
        }
        (x, y) = (a.trim_end(), c.trim_end());
        anchored = true;
    }
    anchored.then_some((x, y))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeverityPole {
    Valence(bool),     // false: improve | true: worsen, deteriorate, aggravate
    Intensity(bool),   // false: weaken, diminish, lessen, recede, ease, lost strength | true: intensify, escalate, gained strength
    AdverseLessen,     // abate, subside, slacken (presupposes adverse subject -> opposes worsening & intensifying)
    Comparative(bool), // false: milder, less severe, less intense | true: worse, more severe, more intense
}

impl SeverityPole {
    fn opposes(self, other: Self) -> bool {
        use SeverityPole::*;
        matches!(
            (self, other),
            (Valence(a), Valence(b))
                | (Intensity(a), Intensity(b))
                | (Comparative(a), Comparative(b))
                if a != b
        ) || matches!(
            (self, other),
            (AdverseLessen, Valence(true) | Intensity(true))
                | (Valence(true) | Intensity(true), AdverseLessen)
        )
    }
}

// Keep valence ("improved" ↔ "worsened") separate from pure intensity ("weakened" ↔
// "intensified") so positive/negative domain paraphrases ("economy weakened" → "economy
// deteriorated", "improved accuracy" → "strengthened accuracy") do not cross-fire.
fn severity_pred(slot: &str, has_prefix: bool) -> Option<SeverityPole> {
    use SeverityPole::*;
    match slot {
        "milder" | "less severe" | "less intense" => return Some(Comparative(false)),
        "worse" | "more severe" | "more intense" => return Some(Comparative(true)),
        _ => {}
    }
    if !has_prefix {
        return None;
    }
    match slot {
        "lost strength" | "loses strength" | "lose strength" => return Some(Intensity(false)),
        "gained strength" | "gains strength" | "gain strength" => return Some(Intensity(true)),
        _ => {}
    }
    if any_verb(slot, &["abate", "subside", "slacken"]) {
        return Some(AdverseLessen);
    }
    if any_verb(slot, &["improve"]) {
        return Some(Valence(false));
    }
    if any_verb(slot, &["worsen", "deteriorate", "aggravate"]) {
        return Some(Valence(true));
    }
    if any_verb(slot, &["weaken", "diminish", "lessen", "recede", "ease"]) {
        return Some(Intensity(false));
    }
    if any_verb(slot, &["intensify", "escalate"]) {
        return Some(Intensity(true));
    }
    None
}

// Verbal and attainment-noun extremum predicates (e.g. "bottomed out" vs "peaked"
// vs "reached its minimum"). Bare "crest"/"valley" still require " local " context.
fn extremum_pred(slot: &str, prefix: &str) -> Option<bool> {
    match slot {
        "peak" => return Some(true),
        "trough" => return Some(false),
        "crest" if prefix.ends_with(" local ") => return Some(true),
        "valley" if prefix.ends_with(" local ") => return Some(false),
        _ => {}
    }
    if prefix.is_empty() {
        return None;
    }
    match slot {
        "peaked" | "peaks" | "topped out" | "tops out" | "top out" | "maxed out" | "maxes out"
        | "max out" => return Some(true),
        "bottomed out" | "bottoms out" | "bottom out" | "troughed" | "troughs" => {
            return Some(false);
        }
        _ => {}
    }
    let (verb, rest) = slot.split_once(' ')?;
    if !matches!(verb, "hit" | "hits")
        && !any_verb(verb, &["reach", "attain", "form", "record", "touch"])
    {
        return None;
    }
    let noun = [
        "a local ",
        "the local ",
        "its local ",
        "a ",
        "the ",
        "its ",
        "their ",
    ]
    .into_iter()
    .find_map(|det| rest.strip_prefix(det))?;
    match noun {
        "peak" | "maximum" | "max" | "crest" | "high" => Some(true),
        "trough" | "minimum" | "min" | "valley" | "low" => Some(false),
        _ => None,
    }
}

// Only compare these predicates as whole slots with shared context. In
// particular, never search for an opposite anywhere in the other sentence.
fn predicate(slot: &str) -> Option<(FactKind, bool)> {
    use FactKind::*;
    Some(match slot {
        "accelerate" | "accelerates" | "accelerated" | "sped up" | "speeds up" => (Effect, true),
        "slow" | "slows" | "slowed" | "slowed down" | "slows down" => (Effect, false),
        "included in" | "retained in" | "kept in" => (Membership, true),
        "excluded from" | "left out of" | "omitted from" => (Membership, false),
        _ => return None,
    })
}

pub(super) fn same_population_group(a: &str, b: &str) -> bool {
    if let (Some((g1, _)), Some((g2, _))) = (cn_population(a), cn_population(b)) {
        return g1 == g2;
    }
    if let (Some((g1, _, _)), Some((g2, _, _))) = (population(a), population(b)) {
        return g1 == g2;
    }
    false
}

pub(super) fn contrast(a: &str, b: &str) -> Option<FactKind> {
    use FactKind::*;
    if let (Some((g1, c1)), Some((g2, c2))) = (cn_population(a), cn_population(b)) {
        return (g1 == g2 && c1 != c2).then_some(Population);
    }
    if !a.is_ascii() || !b.is_ascii() || !a.contains(' ') || !b.contains(' ') {
        return None;
    }
    if let (Some(x), Some(y)) = (relation(a), relation(b)) {
        if x.axis == y.axis {
            let same_actor = (x.actor.is_empty() && y.actor.is_empty())
                || (!x.actor.is_empty()
                    && !y.actor.is_empty()
                    && (same_label(x.actor, y.actor)
                        || (x.axis == Membership
                            && same_label(strip_the(x.actor), strip_the(y.actor))
                            && !strip_the(x.actor).contains(' '))));
            let direct = same_actor && same_label(x.object, y.object);
            let swapped = !x.actor.is_empty()
                && !y.actor.is_empty()
                && same_label(x.actor, y.object)
                && same_label(x.object, y.actor);
            if direct && x.positive != y.positive
                || swapped && (x.axis != TimeOrder || x.positive == y.positive)
            {
                return Some(x.axis);
            }
        }
    }
    if let (Some((x, y, xp)), Some((u, v, up))) = (population(a), population(b)) {
        let same_cat = match (xp, up) {
            (true, true) | (false, false) => y == v,
            (true, false) => same_plural_word(v, y),
            (false, true) => same_plural_word(y, v),
        };
        return (x == u && !same_cat).then_some(Population);
    }
    // A manner adjunct modifies the same overt activity of the same
    // participants (plural or distributive singular). Never infer coordination from "team" alone.
    if let (Some(x), Some(y)) = (activity(body(a)), activity(body(b))) {
        if same_activity(&x, &y) && x.together != y.together {
            return Some(Collaboration);
        }
    }
    let (x, y) = slot(body(a), body(b))?;
    if let (Some((action, left)), Some((other, right))) = (mode(x), mode(y)) {
        return (action == other && left != right).then_some(Collaboration);
    }
    if x.len().max(y.len()) > 32 {
        return None;
    }
    let prefix = body(a)
        .split_once(x)
        .map(|(p, _)| p)
        .filter(|p| body(b).split_once(y).is_some_and(|(q, _)| *p == q))
        .unwrap_or("");
    let (xl, yl) = (x.to_ascii_lowercase(), y.to_ascii_lowercase());
    if let (Some(d1), Some(d2)) = (
        severity_pred(&xl, !prefix.is_empty()),
        severity_pred(&yl, !prefix.is_empty()),
    ) {
        return d1.opposes(d2).then_some(Severity);
    }
    if let (Some(d1), Some(d2)) = (extremum_pred(&xl, prefix), extremum_pred(&yl, prefix)) {
        return (d1 != d2).then_some(Extremum);
    }
    let (axis, dir) = predicate(&xl)?;
    (predicate(&yl) == Some((axis, !dir))).then_some(axis)
}
