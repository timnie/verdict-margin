//! Local, checkable relations. Even exact arithmetic never grants writing authority.
mod frames;
pub(crate) use frames::{moved_adjunct, same_plot_feature};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FactKind {
    Binding,
    Unit,
    Ratio,
    Denominator,
    Numerator,
    Comparison,
    Severity,
    Effect,
    TimeOrder,
    Membership,
    Collaboration,
    Extremum,
    Population,
    Source,
    Definition,
    TermUse,
    SameQuantity,
    SameComparison,
    SameBindings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub kind: FactKind,
    pub before: String,
    pub after: String,
}

impl Fact {
    pub(crate) fn new(kind: FactKind, before: &str, after: &str) -> Self {
        Self {
            kind,
            before: before.into(),
            after: after.into(),
        }
    }
    pub(crate) fn equivalent(&self) -> bool {
        matches!(
            self.kind,
            FactKind::SameQuantity | FactKind::SameComparison | FactKind::SameBindings
        )
    }
}

type Numbers<'a> = &'a [(usize, usize, Cow<'a, str>)];
type Citations<'a> = &'a [(usize, usize, &'a str)];
const BREAKS: [char; 6] = ['，', ',', '；', ';', '。', '\n'];

fn body(s: &str) -> &str {
    s.trim().trim_end_matches(['。', '.']).trim_end()
}

// Require two plain, independent operands. A comparison embedded in a condition
// cannot be treated as an invertible assertion.
fn comparison(s: &str) -> Option<(&str, &str, &str)> {
    let s = body(s);
    for (more, less) in [
        ("高于", "低于"),
        ("优于", "劣于"),
        ("大于", "小于"),
        ("多于", "少于"),
        ("早于", "晚于"),
        (" is higher than ", " is lower than "),
        (" is greater than ", " is less than "),
        (">", "<"),
        ("≥", "≤"),
    ] {
        for (op, reverse) in [(more, false), (less, true)] {
            let Some((a, b)) = s.split_once(op) else {
                continue;
            };
            let (a, b) = (a.trim(), b.trim());
            if more == "早于"
                && [a, b].iter().any(|s| {
                    s.contains(['非', '或', '且', '如', '比', '于'])
                        || !s.chars().all(|c| ('一'..='鿿').contains(&c))
                })
            {
                return None;
            }
            if [a, b].iter().any(|x| {
                x.is_empty()
                    || !x.chars().all(|c| c.is_alphanumeric() || c == ' ')
                    || x.contains(['不', '未', '仅', '若'])
            }) {
                return None;
            }
            return Some(if reverse { (b, more, a) } else { (a, more, b) });
        }
    }
    None
}

// Normalize positive SI decimal quantities using integers. Unrecognized units,
// compound expressions and arithmetic overflow have no equivalence proof.
fn scaled(n: &str, unit: &str) -> Option<(char, u128)> {
    let (dim, power) = match unit {
        "kg" => ('g', 12),
        "g" => ('g', 9),
        "mg" => ('g', 6),
        "µg" | "μg" | "ug" => ('g', 3),
        "ng" => ('g', 0),
        "km" => ('m', 12),
        "m" => ('m', 9),
        "cm" => ('m', 7),
        "mm" => ('m', 6),
        "L" => ('L', 9),
        "mL" => ('L', 6),
        "µL" | "μL" => ('L', 3),
        _ => return None,
    };
    let (int, frac) = n.split_once('.').unwrap_or((n, ""));
    if !int.bytes().chain(frac.bytes()).all(|x| x.is_ascii_digit()) {
        return None;
    }
    let shift = u32::checked_sub(power, frac.len().try_into().ok()?)?;
    Some((
        dim,
        format!("{int}{frac}")
            .parse::<u128>()
            .ok()?
            .checked_mul(10u128.checked_pow(shift)?)?,
    ))
}
fn single_quantity(s: &str) -> Option<(&str, &str, &str, &str)> {
    let s = body(s);
    let i = s.find(|c: char| c.is_ascii_digit())?;
    let j = i + s[i..].find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let rest = s[j..].trim();
    let (unit, suffix) = rest.split_at(
        rest.find(|c: char| ('一'..='鿿').contains(&c))
            .unwrap_or(rest.len()),
    );
    if !unit.chars().all(char::is_alphabetic)
        || unit.is_empty()
        || !suffix.chars().all(|c| ('一'..='鿿').contains(&c))
    {
        return None;
    }
    Some((&s[..i], &s[i..j], unit, suffix))
}

fn bindings<'a>(s: &'a str, nums: Numbers<'_>) -> Option<BTreeMap<&'a str, &'a str>> {
    if nums.len() < 2 {
        return None;
    }
    let mut out = BTreeMap::new();
    let mut start = 0;
    for clause in body(s).split(['，', ',', ';', '；']) {
        let (i, j, _) = nums.get(out.len())?;
        if *i <= start || *j != start + clause.len() {
            return None;
        }
        let key = &s[start..*i];
        if out.insert(key, &s[*i..*j]).is_some() {
            return None;
        }
        start = *j + s[*j..].chars().next().map_or(0, char::len_utf8);
    }
    (out.len() == nums.len()).then_some(out)
}

// Case changes are allowed only for the first letter of a moved word.
// Never collapse acronym case, symbols or a change of comparison operator.
fn same_comparison(x: (&str, &str, &str), y: (&str, &str, &str)) -> bool {
    let moved = |a: &str, b: &str| {
        a == b
            || (a.len() > 1
                && a.eq_ignore_ascii_case(b)
                && a.as_bytes()[1..].iter().all(u8::is_ascii_lowercase)
                && b.as_bytes()[1..].iter().all(u8::is_ascii_lowercase))
    };
    x.1 == y.1 && moved(x.0, y.0) && moved(x.2, y.2)
}

pub(crate) fn pairable(a: &str, b: &str) -> bool {
    if let (Some((p, _)), Some((q, _))) = (a.split_once("纳入"), b.split_once("纳入")) {
        if p.trim_end_matches('仅') == q.trim_end_matches('仅') {
            return true;
        }
    }
    // A short acronym replacement with exactly the same surrounding text.
    let acronym = |s: &str| {
        let i = s.find(|c: char| c.is_ascii_uppercase())?;
        let len = s[i..].bytes().take_while(u8::is_ascii_uppercase).count();
        (len >= 2).then_some((i, i + len))
    };
    if let (Some((i, j)), Some((k, l))) = (acronym(a), acronym(b)) {
        if a[..i] == b[..k] && a[j..] == b[l..] && (!a[..i].is_empty() || !body(&a[j..]).is_empty())
        {
            return true;
        }
    }
    if frames::time_change(a, b).is_some()
        || frames::metric_change(a, b).is_some()
        || frames::contrast(a, b).is_some()
        || frames::same_population_group(a, b)
    {
        return true;
    }
    // Align a possible expansion as one substitution. Only the document's
    // definitions can later establish that the two names denote one term.
    for (short, long) in [(a, b), (b, a)] {
        if let Some((i, j)) = acronym(short) {
            let (head, tail) = (&short[..i], &short[j..]);
            if head.chars().count() + body(tail).chars().count() >= 4
                && long
                    .strip_prefix(head)
                    .and_then(|r| r.strip_suffix(tail))
                    .is_some_and(|name| {
                        (2..=24).contains(&name.chars().count())
                            && name.chars().all(|c| ('一'..='鿿').contains(&c))
                    })
            {
                return true;
            }
        }
    }
    if let (Some((p, _, u, tail)), Some((q, _, v, end))) = (single_quantity(a), single_quantity(b))
    {
        if p == q && tail == end && scaled("1", u).is_some() && scaled("1", v).is_some() {
            return true;
        }
    }
    if let (Some(x), Some(y)) = (comparison(a), comparison(b)) {
        return same_comparison(x, y) || (x.0 == y.2 && x.2 == y.0);
    }
    false
}

fn attribution<'a>(s: &'a str, cits: Citations<'a>) -> Vec<(&'a str, &'a str)> {
    let mut pairs = Vec::new();
    for &(i, j, c) in cits {
        let left = s[..i].rsplit(BREAKS).next().unwrap_or("").trim();
        let claim = if left.is_empty() {
            s[j..].split(BREAKS).next().unwrap_or("").trim()
        } else {
            left
        };
        pairs.push((c, claim));
    }
    pairs.sort_unstable();
    pairs
}
// A different surrounding sentence alone is not evidence that the source moved.
// Compare the associated clauses and require displacement or a changed source.
fn reassigned(a: &str, b: &str, ac: Citations<'_>, bc: Citations<'_>) -> bool {
    if ac.is_empty() && bc.is_empty() {
        return false;
    }
    let x = attribution(a, ac);
    let y = attribution(b, bc);
    if x == y {
        return false;
    }
    if !x.iter().map(|v| v.0).eq(y.iter().map(|v| v.0)) {
        return true;
    }
    let stripped = |s: &str, cits: Citations<'_>| {
        let mut out = String::new();
        let mut pos = 0;
        for &(i, j, _) in cits {
            out.push_str(&s[pos..i]);
            pos = j;
        }
        out.push_str(&s[pos..]);
        out
    };
    stripped(a, ac) == stripped(b, bc)
        || x.iter().zip(&y).any(|((_, old), (_, new))| {
            old != new
                && !old.is_empty()
                && !new.is_empty()
                && (b.contains(old) && !new.contains(old) || a.contains(new) && !old.contains(new))
        })
}

fn population(s: &str) -> Option<&str> {
    for predicate in [
        "均为",
        "对象为",
        "纳入",
        "适用于",
        "限于",
        " enrolled ",
        " included ",
    ] {
        if let Some((_, obj)) = body(s).split_once(predicate) {
            return obj.split(BREAKS).next();
        }
    }
    None
}

// A line item in an estimate is not a change in study membership.
// Require the same account, inclusion and expense category on both sides.
fn same_expense(a: &str, b: &str) -> bool {
    fn item(s: &str) -> Option<&str> {
        let (head, unit) = body(s).rsplit_once(' ')?;
        let (account, category) = head.split_once(" included ")?;
        (matches!(
            account.split_whitespace().next_back(),
            Some("budget" | "estimate" | "price" | "invoice")
        ) && matches!(unit, "costs" | "expenses")
            && !category.is_empty()
            && !head.contains(BREAKS))
        .then_some(head)
    }
    item(a).is_some_and(|head| item(b) == Some(head))
}

// Return only the qualifier that survives intact in the other construction.
// No inference about the rest of the manuscript, or permission to adopt.
pub(crate) fn preserved_limit(a: &str, b: &str) -> Option<&'static str> {
    for (x, y) in [(body(a), body(b)), (body(b), body(a))] {
        if let Some((subject, rest)) = x.split_once("仅面向") {
            if !subject.is_empty()
                && !rest.is_empty()
                && y.split_once("只向") == Some((subject, rest))
            {
                return Some("仅");
            }
        }
        if let Some(group) = x
            .strip_prefix("Only ")
            .and_then(|s| s.strip_suffix(" were sampled"))
        {
            if group.ends_with('s')
                && !group.contains(BREAKS)
                && y.strip_prefix("The sample was limited to ") == Some(group)
            {
                return Some("only");
            }
        }
    }
    None
}
fn qualifier_position(s: &str) -> Option<usize> {
    body(s).split(BREAKS).position(|p| {
        p.contains('仅')
            || p.contains("部分")
            || p.split_whitespace().any(|w| w.eq_ignore_ascii_case("only"))
    })
}

// A contrast is evidence only for an aligned substitution between opposite
// poles of the same relation. Neither a lone token nor a synonym qualifies.
fn pole(word: &str) -> Option<(FactKind, bool)> {
    use FactKind::*;
    Some(match word {
        "加重" | "恶化" | "worsened" | "worsens" => (Severity, true),
        "减轻" | "缓解" | "improved" | "improves" => (Severity, false),
        "促进" | "promote" | "promotes" | "promoted" | "stimulates" => (Effect, true),
        "抑制" | "inhibit" | "inhibits" | "inhibited" | "suppresses" | "impedes" => {
            (Effect, false)
        }
        "前" | "之前" | "before" => (TimeOrder, false),
        "后" | "之后" | "after" => (TimeOrder, true),
        "包括" | "包含" | "include" | "includes" | "included" => (Membership, true),
        "排除" | "exclude" | "excludes" | "excluded" => (Membership, false),
        "独立" | "单独" | "independently" | "separately" => (Collaboration, false),
        "共同" | "联合" | "together" | "jointly" => (Collaboration, true),
        "小" | "低" | "minimum" | "lowest" => (Extremum, false),
        "大" | "高" | "maximum" | "highest" => (Extremum, true),
        _ => return None,
    })
}

pub(crate) fn contrasts(a: &str, b: &str, deltas: &[crate::AtomicDelta], facts: &mut Vec<Fact>) {
    // Inverting an entire comparison can move both time labels together.
    // The canonical operands already include these labels.
    if facts
        .iter()
        .any(|f| matches!(f.kind, FactKind::SameComparison | FactKind::SameBindings))
    {
        return;
    }
    for d in deltas {
        let (old, new) = (d.orig_text.trim(), d.rev_text.trim());
        if old.is_empty() || new.is_empty() || old.len() > 16 || new.len() > 16 {
            continue;
        }
        // The edit may include a temporal particle on either side, e.g.
        // "前已" vs "后才". Only normalize it inside an anchored time phrase.
        if d.orig_start > 0 && d.rev_start > 0 && a[..d.orig_start] == b[..d.rev_start] {
            let temporal = |word: &str| {
                let marker = word.strip_suffix(['已', '就', '才', '再']).unwrap_or(word);
                match marker {
                    "前" | "之前" => Some(false),
                    "后" | "之后" => Some(true),
                    _ => None,
                }
            };
            if let (Some(left), Some(right)) = (temporal(old), temporal(new)) {
                if left != right {
                    facts.push(Fact::new(FactKind::TimeOrder, old, new));
                }
                continue;
            }
        }
        let Some((kind, left)) = pole(&old.to_ascii_lowercase()) else {
            continue;
        };
        if pole(&new.to_ascii_lowercase()) != Some((kind, !left)) {
            continue;
        }
        if kind == FactKind::Extremum
            && !old.is_ascii()
            && !(a[..d.orig_start].ends_with('最') && b[..d.rev_start].ends_with('最'))
        {
            continue;
        }
        facts.push(Fact::new(kind, old, new));
    }
    if let Some(kind) = frames::contrast(a, b) {
        if !facts.iter().any(|f| f.kind == kind) {
            facts.push(Fact::new(kind, a, b));
        }
    }
}

pub(crate) fn assess(
    a: &str,
    b: &str,
    an: Numbers<'_>,
    bn: Numbers<'_>,
    ac: Citations<'_>,
    bc: Citations<'_>,
) -> Vec<Fact> {
    use FactKind::*;
    let mut facts = Vec::new();
    if a.is_empty() || b.is_empty() {
        if !ac.is_empty() || !bc.is_empty() {
            facts.push(Fact::new(Source, a, b));
        }
        return facts;
    }
    if reassigned(a, b, ac, bc) {
        facts.push(Fact::new(Source, a, b));
    }
    if let (Some(x), Some(y)) = (comparison(a), comparison(b)) {
        if same_comparison(x, y) {
            facts.push(Fact::new(SameComparison, a, b));
        } else if x.1 == "早于" && y.1 == "早于" {
            if x.0 == y.2 && x.2 == y.0 {
                facts.push(Fact::new(TimeOrder, a, b));
            }
        } else {
            facts.push(Fact::new(Comparison, a, b));
        }
    }
    if let Some(kind) = frames::time_change(a, b).or_else(|| frames::metric_change(a, b)) {
        if !facts.iter().any(|f| f.kind == kind) {
            facts.push(Fact::new(kind, a, b));
        }
    }
    if (qualifier_position(a) != qualifier_position(b) && preserved_limit(a, b).is_none())
        || matches!((population(a),population(b)),(Some(x),Some(y)) if x!=y && !same_expense(a,b))
    {
        facts.push(Fact::new(Population, a, b));
    }
    if let (Some((p, m, u, tail)), Some((q, n, v, end))) = (single_quantity(a), single_quantity(b))
    {
        if p == q && tail == end && u != v && (scaled("1", u).is_some() || scaled("1", v).is_some())
        {
            let same = scaled(m, u).is_some_and(|x| Some(x) == scaled(n, v));
            facts.push(Fact::new(if same { SameQuantity } else { Unit }, a, b));
        }
    }
    if let (Some(x), Some(y)) = (bindings(a, an), bindings(b, bn)) {
        if x == y {
            facts.push(Fact::new(SameBindings, a, b));
        } else if x.keys().eq(y.keys()) {
            for (key, v) in x {
                if v != y[key] {
                    facts.push(Fact::new(
                        Binding,
                        &format!("{key}{v}"),
                        &format!("{key}{}", y[key]),
                    ));
                }
            }
        } else {
            facts.push(Fact::new(Binding, a, b));
        }
    }
    let ratios = |s: &str, i: usize, j: usize| i <= j && matches!(s[i..j].trim(), "/" | "／");
    for (x, y) in an.windows(2).zip(bn.windows(2)) {
        if ratios(a, x[0].1, x[1].0) && ratios(b, y[0].1, y[1].0) {
            let k = match (x[0].2 != y[0].2, x[1].2 != y[1].2) {
                (true, true) => Ratio,
                (false, true) => Denominator,
                (true, false) => Numerator,
                _ => continue,
            };
            facts.push(Fact::new(k, &a[x[0].0..x[1].1], &b[y[0].0..y[1].1]));
        }
    }
    facts
}
