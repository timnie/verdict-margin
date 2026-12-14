use crate::model::{Adoption, Decision, DocumentTape, RuleSignal};
use crate::risk::apply_partial_revert;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PendingPolicy { Original, Revised, SafeDefault }

fn pending_uses_rev(policy: PendingPolicy, signals: &RuleSignal) -> bool {
    match policy {
        PendingPolicy::Original => false,
        PendingPolicy::Revised => true,
        PendingPolicy::SafeDefault => signals.adoption == Some(Adoption::Typography) && !signals.sniper_folded,
    }
}

fn apply_carried<'a>(carried: &mut Option<&'a str>, raw_gap: &'a str, use_rev: bool, has_out: bool) -> &'a str {
    match carried.take() {
        Some(pb) if !use_rev && !raw_gap.contains('\n') && has_out => pb,
        _ => raw_gap,
    }
}

pub(crate) fn walk_resolved(
    tape: &DocumentTape,
    decisions: &[Decision],
    pending: PendingPolicy,
    mut emit: impl FnMut(&str, Option<&str>, Option<usize>) -> bool,
) -> bool {
    assert_eq!(decisions.len(), tape.changes.len());
    let mut follow_rev = tape.changes.first().map_or(pending == PendingPolicy::Revised, |c| match &decisions[c.id.0] {
        Decision::Rejected => false,
        Decision::Pending => pending_uses_rev(pending, &c.signals),
        Decision::Accepted | Decision::PartialRevert(_) | Decision::Edited(_) => true,
    });
    let (mut carried_para_break, mut has_out) = (None::<&str>, false);

    for seg in &tape.segments {
        let orig_para = seg.orig_span.and_then(|s| s.paragraph);
        let g_o = seg.orig_gap.map(|s| s.slice(&tape.orig));
        let g_r = seg.rev_gap.map(|s| s.slice(&tape.rev));
        match seg.change_id {
            None => {
                let raw_gap = if follow_rev { g_r } else { g_o }.unwrap_or("");
                let gap = apply_carried(&mut carried_para_break, raw_gap, follow_rev, has_out);
                has_out = emit(gap, seg.orig_span.map(|s| s.slice(&tape.orig)), orig_para);
            }
            Some(cid) => {
                let c = &tape.changes[cid.0];
                let (orig_s, rev_s) = (c.orig.slice(&tape.orig), c.rev.slice(&tape.rev));
                let (use_rev, text): (bool, Cow<'_, str>) = match &decisions[cid.0] {
                    Decision::Pending if pending_uses_rev(pending, &c.signals) => (true, Cow::Borrowed(rev_s)),
                    Decision::Pending | Decision::Rejected => (false, Cow::Borrowed(orig_s)),
                    Decision::Accepted => (true, Cow::Borrowed(rev_s)),
                    Decision::PartialRevert(ids) => {
                        (true, Cow::Owned(apply_partial_revert(orig_s, rev_s, &c.signals.deltas, ids)))
                    }
                    Decision::Edited(s) => (true, Cow::Borrowed(s.as_str())),
                };
                let raw_gap = if use_rev { g_r.or(g_o) } else { g_o.or(g_r) }.unwrap_or("");
                if text.is_empty() {
                    if let Some(og) = g_o.filter(|g| g.contains("\n\n")) { carried_para_break.get_or_insert(og); }
                    has_out = emit("", None, orig_para);
                } else {
                    let gap = apply_carried(&mut carried_para_break, raw_gap, use_rev, has_out);
                    has_out = emit(gap, Some(&text), orig_para);
                }
                follow_rev = use_rev;
            }
        }
    }
    follow_rev
}

/// Capture paragraph boundaries and the exact text for the delayed storage
/// digest in one pass. Exports resolve their own immutable decision snapshot.
pub fn resolved_layout(tape: &DocumentTape, decisions: &[Decision]) -> (Vec<String>, String) {
    let mut gaps = Vec::with_capacity(tape.segments.len() + 1);
    let text = merge_with_gaps(tape, decisions, PendingPolicy::SafeDefault, |gap| gaps.push(gap.to_owned()));
    (gaps, text)
}

pub fn merge(tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy) -> String {
    merge_with_gaps(tape, decisions, pending, |_| {})
}

fn merge_with_gaps(tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy, mut record: impl FnMut(&str)) -> String {
    let mut out = String::with_capacity(tape.orig.len().max(tape.rev.len()));
    let follow_rev = walk_resolved(tape, decisions, pending, |gap, text, _| {
        record(gap);
        out.push_str(gap);
        if let Some(t) = text { out.push_str(t); }
        !out.is_empty()
    });
    let tail = if follow_rev { tape.tail_rev.slice(&tape.rev) } else { tape.tail_orig.slice(&tape.orig) };
    record(tail);
    out.push_str(tail);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_tape;

    #[test]
    fn merge_handles_all_decision_variants_and_para_break() {
        let orig = "第一段。\n\n将被删去的前导句。后一句保留。";
        let rev = "第一段。\n\n值得注意的是，后一句保留。";
        let tape = build_tape(orig, rev);
        let all_reject = vec![Decision::Rejected; tape.changes.len()];
        let all_accept = vec![Decision::Accepted; tape.changes.len()];
        assert_eq!(merge(&tape, &all_reject, PendingPolicy::Original), orig);
        assert_eq!(merge(&tape, &all_accept, PendingPolicy::Revised), rev);

        let mut mixed = vec![Decision::Rejected; tape.changes.len()];
        mixed[0] = Decision::Accepted;
        let merged = merge(&tape, &mixed, PendingPolicy::Original);
        assert_eq!(merged, "第一段。\n\n后一句保留。");

        let mut edited = vec![Decision::Pending; tape.changes.len()];
        edited[0] = Decision::Edited("手工改写。".to_string());
        let merged_ed = merge(&tape, &edited, PendingPolicy::Original);
        assert!(merged_ed.contains("手工改写。"));
    }
}
