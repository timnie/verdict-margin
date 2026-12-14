use crate::model::{AlignKind, ByteSpan, Sentence};
use std::cmp::Ordering;
use std::collections::HashMap;

const PAIR_MIN_RATIO: f64 = 0.5;
const PARA_BAND_MIN: usize = 16;
const SENT_FULL_DP_LIMIT: usize = 4096;

#[derive(Debug, Clone, Copy)]
pub(crate) struct RawItem { pub kind: AlignKind, pub orig: Option<ByteSpan>, pub rev: Option<ByteSpan> }

pub(crate) fn par_join<A: Send, B: Send>(fa: impl FnOnce() -> A + Send, fb: impl FnOnce() -> B + Send) -> (A, B) {
    #[cfg(feature = "parallel")]
    { rayon::join(fa, fb) }
    #[cfg(not(feature = "parallel"))]
    { (fa(), fb()) }
}

pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], threshold: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    #[cfg(feature = "parallel")]
    if items.len() >= threshold {
        use rayon::prelude::*;
        return items.par_iter().map(&f).collect();
    }
    let _ = threshold;
    items.iter().map(f).collect()
}

struct SentGrams { chars_len: usize, bigrams: Vec<u64> }

impl SentGrams {
    fn from_str(s: &str) -> Self {
        let cap = if s.is_ascii() { s.len() } else { s.len() / 3 + 1 };
        let (mut chars_len, mut prev, mut bigrams) = (0usize, None, Vec::with_capacity(cap));
        for ch in s.chars() {
            if let Some(p) = prev { bigrams.push(((p as u64) << 32) | (ch as u64)); }
            (prev, chars_len) = (Some(ch), chars_len + 1);
        }
        bigrams.sort_unstable();
        Self { chars_len, bigrams }
    }
}

pub(crate) fn sorted_intersection_len(a: &[u64], b: &[u64]) -> usize {
    let (mut i, mut j, mut inter) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Equal => { inter += 1; i += 1; j += 1; }
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
        }
    }
    inter
}

fn sorted_dice_u64(a: &[u64], b: &[u64]) -> f64 {
    if a.is_empty() || b.is_empty() { 0.0 } else { (2.0 * sorted_intersection_len(a, b) as f64) / ((a.len() + b.len()) as f64) }
}

fn grams_similarity(a: &SentGrams, b: &SentGrams, a_str: &str, b_str: &str) -> f64 {
    if a_str == b_str { return 1.0; }
    if a.chars_len == 0 || b.chars_len == 0 { return 0.0; }
    let upper = (2.0 * a.chars_len.min(b.chars_len) as f64) / ((a.chars_len + b.chars_len) as f64);
    if upper < PAIR_MIN_RATIO { return 0.0; }
    if a.bigrams.is_empty() || b.bigrams.is_empty() {
        let hit = (a.chars_len == 1 && b_str.contains(a_str)) || (b.chars_len == 1 && a_str.contains(b_str));
        return if hit { upper } else { 0.0 };
    }
    sorted_dice_u64(&a.bigrams, &b.bigrams)
}

fn band_range(i: usize, n: usize, m: usize, band: usize) -> (usize, usize) {
    let center = (i * m) / n.max(1);
    (center.saturating_sub(band), (center + band).min(m))
}

pub(crate) fn exact_anchors(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let mut b_pos: HashMap<&str, Vec<usize>> = HashMap::with_capacity(b.len());
    for (j, &s) in b.iter().enumerate() { b_pos.entry(s).or_default().push(j); }
    let (mut tails, mut nodes) = (Vec::<(usize, usize)>::new(), Vec::new());
    for (i, &s) in a.iter().enumerate() {
        if let Some(js) = b_pos.get(s) {
            for &j in js.iter().rev() {
                let pos = tails.partition_point(|&(x, _)| x < j);
                let node_id = nodes.len();
                nodes.push((i, j, pos.checked_sub(1).map(|p| tails[p].1)));
                if pos == tails.len() { tails.push((j, node_id)); } else { tails[pos] = (j, node_id); }
            }
        }
    }
    let (mut out, mut cur) = (Vec::with_capacity(tails.len()), tails.last().map(|&(_, id)| id));
    while let Some(idx) = cur {
        let (i, j, prev) = nodes[idx];
        out.push((i, j));
        cur = prev;
    }
    out.reverse();
    out
}

fn pair_paragraphs_banded(o_texts: &[&str], r_texts: &[&str]) -> Vec<(Option<usize>, Option<usize>)> {
    let (n, m) = (o_texts.len(), r_texts.len());
    if n == 0 { return (0..m).map(|j| (None, Some(j))).collect(); }
    if m == 0 { return (0..n).map(|i| (Some(i), None)).collect(); }
    if n == 1 && m == 1 { return vec![(Some(0), Some(0))]; }
    let band = (n.abs_diff(m) + PARA_BAND_MIN).max((n.max(m) / 8).min(48));
    let gram_thresh = if n + m >= 64 { 0 } else { usize::MAX };
    let (og, rg) = par_join(
        || par_map(o_texts, gram_thresh, |t| SentGrams::from_str(t)),
        || par_map(r_texts, gram_thresh, |t| SentGrams::from_str(t)),
    );
    let precomputed_gains: Option<Vec<(usize, Vec<f64>)>> = (cfg!(feature = "parallel") && n >= 32 && m >= 32).then(|| {
        let rows: Vec<usize> = (1..=n).collect();
        par_map(&rows, 0, |&i| {
            let (lo, hi) = band_range(i, n, m, band);
            let sj = lo.max(1);
            (sj, (sj..=hi).map(|j| sorted_dice_u64(&og[i - 1].bigrams, &rg[j - 1].bigrams)).collect())
        })
    });

    let (stride, mut row_lo) = ((2 * band + 1).min(m + 1), vec![0usize; n + 1]);
    let mut dp = vec![(f64::NEG_INFINITY, 0u8); (n + 1) * stride];
    dp[0].0 = 0.0;

    for i in 0..=n {
        let (lo, hi) = band_range(i, n, m, band);
        row_lo[i] = lo;
        let (row_off, prev_off) = (i * stride, i.saturating_sub(1) * stride);
        let (prev_lo, prev_hi) = if i > 0 { (row_lo[i - 1], band_range(i - 1, n, m, band).1) } else { (0, 0) };
        for j in lo..=hi {
            if i == 0 && j == 0 { continue; }
            let (mut best, mut step) = (f64::NEG_INFINITY, 0u8);
            if i > 0 && (prev_lo..=prev_hi).contains(&j) && dp[prev_off + j - prev_lo].0 > best {
                (best, step) = (dp[prev_off + j - prev_lo].0, 2);
            }
            if j > lo && dp[row_off + j - 1 - lo].0 > best { (best, step) = (dp[row_off + j - 1 - lo].0, 3); }
            if i > 0 && j > 0 && (prev_lo..=prev_hi).contains(&(j - 1)) {
                let p = dp[prev_off + j - 1 - prev_lo].0;
                if p.is_finite() && p + 1.0 >= best {
                    let gain = match &precomputed_gains {
                        Some(rows) => rows[i - 1].1[j - rows[i - 1].0],
                        None => sorted_dice_u64(&og[i - 1].bigrams, &rg[j - 1].bigrams),
                    };
                    if p + gain >= best { (best, step) = (p + gain, 1); }
                }
            }
            dp[row_off + j - lo] = (best, step);
        }
    }

    let (mut out, mut i, mut j) = (Vec::with_capacity(n.max(m)), n, m);
    while i > 0 || j > 0 {
        let (di, dj) = match dp[i * stride + j - row_lo[i]].1 {
            1 => (1, 1), 2 => (1, 0), 3 => (0, 1),
            _ => unreachable!("invalid paragraph DP backpointer"),
        };
        out.push(((di > 0).then(|| i - 1), (dj > 0).then(|| j - 1)));
        (i, j) = (i - di, j - dj);
    }
    out.reverse();
    out
}

fn span_of(sents: &[Sentence]) -> ByteSpan {
    ByteSpan { start: sents[0].start, end: sents[sents.len() - 1].end, paragraph: Some(sents[0].paragraph) }
}

fn map_one_sided(sents: &[Sentence], is_orig: bool) -> Vec<RawItem> {
    sents.iter().map(|s| {
        let sp = Some(span_of(std::slice::from_ref(s)));
        if is_orig { RawItem { kind: AlignKind::Delete, orig: sp, rev: None } }
        else { RawItem { kind: AlignKind::Insert, orig: None, rev: sp } }
    }).collect()
}

fn slot_compatible(a: &str, b: &str) -> bool {
    if crate::facts::pairable(a,b) {return true;}
    let (al, bl) = (a.chars().count(), b.chars().count());
    let min_len = if a.is_ascii() && b.is_ascii() { 28 } else { 12 };
    al >= min_len && bl >= min_len && al.min(bl) * 5 >= al.max(bl) * 2
}

fn share_displaced_phrase(orig: &str, kept_rev: &str, adj_rev: &str) -> bool {
    let strip = |s: &str| -> Vec<char> {
        s.chars().filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation() && !matches!(c, '，' | '。' | '、' | '；' | '：' | '！' | '？' | '（' | '）' | '“' | '”' | '《' | '》')).collect()
    };
    let (oc, kc, ac) = (strip(orig), strip(kept_rev), strip(adj_rev));
    let win = if orig.is_ascii() && adj_rev.is_ascii() { 10 } else { 4 };
    if oc.len() < win || ac.len() < win { return false; }
    oc.windows(win).any(|w| ac.windows(win).any(|aw| aw == w) && !kc.windows(win).any(|kw| kw == w))
}

fn merge_spans(a: ByteSpan, b: ByteSpan) -> ByteSpan {
    ByteSpan { start: a.start.min(b.start), end: a.end.max(b.end), paragraph: a.paragraph.or(b.paragraph) }
}

fn try_merge_split(o_full: &str, r_full: &str, prev: &mut RawItem, it: RawItem) -> bool {
    match (prev.kind, it.kind, prev.orig, prev.rev, it.orig, it.rev) {
        (AlignKind::OneToOne | AlignKind::OneToTwo | AlignKind::TwoToOne, AlignKind::Insert, Some(po), Some(pr), None, Some(ir))
            if pr.end <= ir.start && share_displaced_phrase(po.slice(o_full), pr.slice(r_full), ir.slice(r_full)) =>
        {
            (prev.kind, prev.rev) = (AlignKind::OneToTwo, Some(merge_spans(pr, ir)));
            true
        }
        (AlignKind::Insert, AlignKind::OneToOne | AlignKind::OneToTwo | AlignKind::TwoToOne, None, Some(pr), Some(io), Some(ir))
            if pr.end <= ir.start && share_displaced_phrase(io.slice(o_full), ir.slice(r_full), pr.slice(r_full)) =>
        {
            (prev.kind, prev.orig, prev.rev) = (AlignKind::OneToTwo, Some(io), Some(merge_spans(pr, ir)));
            true
        }
        (AlignKind::Delete, AlignKind::Insert, Some(po), None, None, Some(ir))
            if share_displaced_phrase(po.slice(o_full), "", ir.slice(r_full)) =>
        {
            (prev.kind, prev.rev) = (AlignKind::OneToOne, Some(ir));
            true
        }
        (AlignKind::Insert, AlignKind::Delete, None, Some(pr), Some(io), None)
            if share_displaced_phrase(io.slice(o_full), "", pr.slice(r_full)) =>
        {
            (prev.kind, prev.orig) = (AlignKind::OneToOne, Some(io));
            true
        }
        (AlignKind::OneToOne | AlignKind::OneToTwo | AlignKind::TwoToOne, AlignKind::Delete, Some(po), Some(pr), Some(io), None)
            if po.end <= io.start && po.paragraph == io.paragraph && share_displaced_phrase(pr.slice(r_full), po.slice(o_full), io.slice(o_full)) =>
        {
            (prev.kind, prev.orig) = (AlignKind::TwoToOne, Some(merge_spans(po, io)));
            true
        }
        (AlignKind::Delete, AlignKind::OneToOne | AlignKind::OneToTwo | AlignKind::TwoToOne, Some(po), None, Some(io), Some(ir))
            if po.end <= io.start && po.paragraph == io.paragraph && share_displaced_phrase(ir.slice(r_full), io.slice(o_full), po.slice(o_full)) =>
        {
            (prev.kind, prev.orig, prev.rev) = (AlignKind::TwoToOne, Some(merge_spans(po, io)), Some(ir));
            true
        }
        _ => false,
    }
}

fn coalesce_split_rewrites(o_full: &str, r_full: &str, items: Vec<RawItem>) -> Vec<RawItem> {
    let mut out: Vec<RawItem> = Vec::with_capacity(items.len());
    for it in items {
        out.push(it);
        while out.len() >= 2 {
            let last = out.pop().unwrap();
            if !try_merge_split(o_full, r_full, out.last_mut().unwrap(), last) {
                out.push(last);
                break;
            }
        }
    }
    out
}

fn coalesce_positional_slots(o_full: &str, r_full: &str, items: Vec<RawItem>) -> Vec<RawItem> {
    let (mut out, mut i) = (Vec::with_capacity(items.len()), 0);
    while i < items.len() {
        if !matches!(items[i].kind, AlignKind::Delete | AlignKind::Insert) {
            out.push(items[i]);
            i += 1;
            continue;
        }
        let start = i;
        let (mut dels, mut ins) = (Vec::new(), Vec::new());
        while i < items.len() && matches!(items[i].kind, AlignKind::Delete | AlignKind::Insert) {
            if let Some(o) = items[i].orig { dels.push(o); }
            if let Some(r) = items[i].rev { ins.push(r); }
            i += 1;
        }
        if !dels.is_empty() && dels.len() == ins.len()
            && dels.iter().zip(&ins).all(|(o, r)| slot_compatible(o.slice(o_full), r.slice(r_full)))
        {
            for (o, r) in dels.into_iter().zip(ins) {
                out.push(RawItem { kind: AlignKind::OneToOne, orig: Some(o), rev: Some(r) });
            }
        } else {
            out.extend_from_slice(&items[start..i]);
        }
    }
    out
}

fn dp_align_sentences(o_full: &str, r_full: &str, orig: &[Sentence], rev: &[Sentence]) -> Vec<RawItem> {
    let (n, m) = (orig.len(), rev.len());
    if n == 0 { return map_one_sided(rev, false); }
    if m == 0 { return map_one_sided(orig, true); }
    if n == 1 && m == 1 {
        let (os, rs) = (&o_full[orig[0].start..orig[0].end], &r_full[rev[0].start..rev[0].end]);
        let (osp, rsp) = (Some(span_of(orig)), Some(span_of(rev)));
        return if grams_similarity(&SentGrams::from_str(os), &SentGrams::from_str(rs), os, rs) >= PAIR_MIN_RATIO || slot_compatible(os, rs) || crate::risk::short_claim_pair(os, rs) {
            vec![RawItem { kind: AlignKind::OneToOne, orig: osp, rev: rsp }]
        } else {
            vec![
                RawItem { kind: AlignKind::Insert, orig: None, rev: rsp },
                RawItem { kind: AlignKind::Delete, orig: osp, rev: None },
            ]
        };
    }
    let o_single: Vec<_> = orig.iter().map(|s| SentGrams::from_str(&o_full[s.start..s.end])).collect();
    let r_single: Vec<_> = rev.iter().map(|s| SentGrams::from_str(&r_full[s.start..s.end])).collect();
    let o_pairs: Vec<_> = orig.windows(2).map(|w| SentGrams::from_str(&o_full[w[0].start..w[1].end])).collect();
    let r_pairs: Vec<_> = rev.windows(2).map(|w| SentGrams::from_str(&r_full[w[0].start..w[1].end])).collect();

    let band = if n * m > SENT_FULL_DP_LIMIT { (n.abs_diff(m) + 24).max(48) } else { m };
    let cols = m + 1;
    let mut dp = vec![(f64::NEG_INFINITY, i32::MIN, 0usize, 0usize, AlignKind::Equal); (n + 1) * cols];
    dp[0] = (0.0, 0, 0, 0, AlignKind::Equal);
    let steps = [
        (1, 1, AlignKind::OneToOne, 0), (1, 2, AlignKind::OneToTwo, 1),
        (2, 1, AlignKind::TwoToOne, 1), (1, 0, AlignKind::Delete, 0), (0, 1, AlignKind::Insert, 0),
    ];

    for i in 0..=n {
        let (j_lo, j_hi) = band_range(i, n, m, band);
        for j in j_lo..=j_hi {
            if i == 0 && j == 0 { continue; }
            let idx = i * cols + j;
            for &(di, dj, kind, merge_cost) in &steps {
                if i < di || j < dj { continue; }
                let prev = dp[(i - di) * cols + (j - dj)];
                if !prev.0.is_finite() { continue; }
                let s = if di == 0 || dj == 0 {
                    0.0
                } else {
                    if prev.0 + 1.0 < dp[idx].0 { continue; }
                    let o_g = if di == 1 { &o_single[i - 1] } else { &o_pairs[i - 2] };
                    let r_g = if dj == 1 { &r_single[j - 1] } else { &r_pairs[j - 2] };
                    let ratio = grams_similarity(o_g, r_g, &o_full[orig[i - di].start..orig[i - 1].end], &r_full[rev[j - dj].start..rev[j - 1].end]);
                    if ratio < PAIR_MIN_RATIO { continue; }
                    ratio
                };
                let cand = (((prev.0 + s) * 1e9).round() / 1e9, prev.1 - merge_cost);
                if cand > (dp[idx].0, dp[idx].1) { dp[idx] = (cand.0, cand.1, di, dj, kind); }
            }
        }
    }

    let (mut items, mut i, mut j) = (Vec::new(), n, m);
    while i > 0 || j > 0 {
        let (_, _, di, dj, kind) = dp[i * cols + j];
        items.push(RawItem {
            kind,
            orig: (di > 0).then(|| span_of(&orig[i - di..i])),
            rev: (dj > 0).then(|| span_of(&rev[j - dj..j])),
        });
        (i, j) = (i - di, j - dj);
    }
    items.reverse();
    coalesce_split_rewrites(o_full, r_full, coalesce_positional_slots(o_full, r_full, items))
}

fn align_sentences_in_para(o_full: &str, r_full: &str, orig: &[Sentence], rev: &[Sentence]) -> Vec<RawItem> {
    let o_slice: Vec<&str> = orig.iter().map(|s| &o_full[s.start..s.end]).collect();
    let r_slice: Vec<&str> = rev.iter().map(|s| &r_full[s.start..s.end]).collect();
    let (mut out, mut oi, mut ri) = (Vec::new(), 0, 0);
    for (ai, aj) in exact_anchors(&o_slice, &r_slice).into_iter().chain(std::iter::once((orig.len(), rev.len()))) {
        if oi < ai || ri < aj { out.extend(dp_align_sentences(o_full, r_full, &orig[oi..ai], &rev[ri..aj])); }
        if ai < orig.len() {
            out.push(RawItem { kind: AlignKind::Equal, orig: Some(span_of(&orig[ai..=ai])), rev: Some(span_of(&rev[aj..=aj])) });
        }
        (oi, ri) = (ai + 1, aj + 1);
    }
    out
}

enum ParaJob { Exact(usize, usize), Paired(usize, usize), Insert(usize), Delete(usize) }

pub(crate) fn align_document(
    orig: &str, rev: &str, o_paras: &[(usize, usize)], o_groups: &[Vec<Sentence>],
    r_paras: &[(usize, usize)], r_groups: &[Vec<Sentence>],
) -> Vec<RawItem> {
    let o_texts: Vec<&str> = o_paras.iter().map(|&(s, e)| &orig[s..e]).collect();
    let r_texts: Vec<&str> = r_paras.iter().map(|&(s, e)| &rev[s..e]).collect();
    let (mut windows, mut oi, mut ri) = (Vec::new(), 0, 0);
    for (ai, aj) in exact_anchors(&o_texts, &r_texts).into_iter().chain(std::iter::once((o_texts.len(), r_texts.len()))) {
        windows.push((oi, ai, ri, aj, ai < o_texts.len()));
        (oi, ri) = (ai + 1, aj + 1);
    }
    let jobs: Vec<ParaJob> = par_map(&windows, 8, |&(oi, ai, ri, aj, has_anchor)| {
        let mut local = Vec::new();
        if oi < ai || ri < aj {
            for pair in pair_paragraphs_banded(&o_texts[oi..ai], &r_texts[ri..aj]) {
                local.push(match pair {
                    (None, Some(j)) => ParaJob::Insert(ri + j),
                    (Some(i), None) => ParaJob::Delete(oi + i),
                    (Some(i), Some(j)) => ParaJob::Paired(oi + i, ri + j),
                    (None, None) => unreachable!(),
                });
            }
        }
        if has_anchor { local.push(ParaJob::Exact(ai, aj)); }
        local
    }).into_iter().flatten().collect();

    let paired_count = jobs.iter().filter(|j| matches!(j, ParaJob::Paired(_, _))).count();
    par_map(&jobs, if paired_count >= 16 { 0 } else { usize::MAX }, |job| match *job {
        ParaJob::Exact(ai, aj) => o_groups[ai].iter().zip(&r_groups[aj])
            .map(|(os, rs)| RawItem { kind: AlignKind::Equal, orig: Some(span_of(std::slice::from_ref(os))), rev: Some(span_of(std::slice::from_ref(rs))) })
            .collect(),
        ParaJob::Paired(i, j) => align_sentences_in_para(orig, rev, &o_groups[i], &r_groups[j]),
        ParaJob::Insert(j) => map_one_sided(&r_groups[j], false),
        ParaJob::Delete(i) => map_one_sided(&o_groups[i], true),
    }).into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::split_sentences;

    #[test]
    fn exact_anchors_and_sentence_alignment() {
        let a = ["a", "b", "c", "b"];
        let b = ["b", "a", "c", "b"];
        let anchors = exact_anchors(&a, &b);
        assert_eq!(anchors.len(), 3);
        for &(i, j) in &anchors {
            assert_eq!(a[i], b[j]);
        }
        for w in anchors.windows(2) {
            assert!(w[0].0 < w[1].0 && w[0].1 < w[1].1);
        }

        let orig = "第一句样本412例。第二句保持不变。\n\n第三句将被删除。";
        let rev = "第一句样本421例。第二句保持不变。\n\n新增段落一句。";
        let (op, og) = split_sentences(orig);
        let (rp, rg) = split_sentences(rev);
        let items = align_document(orig, rev, &op, &og, &rp, &rg);
        assert!(items.iter().any(|it| it.kind == AlignKind::OneToOne));
        assert!(items.iter().any(|it| it.kind == AlignKind::Equal));
        assert!(items.iter().any(|it| it.kind == AlignKind::Delete));
        assert!(items.iter().any(|it| it.kind == AlignKind::Insert));
    }
}
