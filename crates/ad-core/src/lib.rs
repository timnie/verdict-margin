mod adoption;
pub mod facts;
pub mod align;
pub mod docx;
pub mod merge;
pub mod model;
pub mod risk;
pub mod sniper;
pub mod terms;
pub mod text;
pub mod workspace;

pub use docx::{diff_docx_structure, extract_docx_text, patch_docx_clean, patch_docx_tracked, patch_docx_with_notes};
pub use merge::{merge, PendingPolicy};
pub use model::{
    Adoption, AlignKind, AtomicDelta, BlobHash, ByteSpan, Change, ChangeId, CoreError, Decision, DeltaKind,
    DocumentTape, Locale, RelocationHit, ReviewUnit, RiskKind, RiskTier,
    RuleSignal, Segment, Sentence, SessionState, StructuralChange, StructuralPartKind, UnitId,
};
pub use risk::{apply_partial_revert, extract_atomic_deltas, CompiledLexicon};
pub use sniper::{
    apply_sniper_response, build_sniper_batch, is_sniper_candidate, sniper_batch_token,
    verify_quote_in_sources, SniperApplyResult, SniperBatch, SniperItem, SniperVerdict,
};
pub use terms::{detect_term_conservation_reminders, extract_defined_terms, DefinedTerm, TermReminder};
pub use text::{normalize, sha256_bytes, sha256_hex, split_paragraphs, split_sentences};
pub use workspace::{
    PersonalRule, PersonalRulebook, PinnedBoundary, RejectedClaim, TermStats,
};

use align::{align_document, par_join, par_map, RawItem};
use docx::{ParagraphContext, extract_docx_audit_pair, extract_docx_text_and_toc};
use risk::{anchor_similarity, count_term_matches, detect_relocations};
use std::collections::BTreeSet;

pub fn build_tape(original_raw: &str, revised_raw: &str) -> DocumentTape {
    build_tape_inner(original_raw, revised_raw, &[], &[], &[], &ParagraphContext::default(), &ParagraphContext::default())
}

pub fn build_tape_with_rules(original_raw: &str, revised_raw: &str, extra_intercept_terms: &[String]) -> DocumentTape {
    build_tape_inner(original_raw, revised_raw, extra_intercept_terms, &[], &[], &ParagraphContext::default(), &ParagraphContext::default())
}

pub fn build_tape_with_rulebook(original_raw: &str, revised_raw: &str, rulebook: &PersonalRulebook) -> DocumentTape {
    build_tape_inner(original_raw, revised_raw, &rulebook.intercept_terms(), &rulebook.rejected_claims, &rulebook.dismissed_anchors, &ParagraphContext::default(), &ParagraphContext::default())
}

fn build_tape_inner(
    original_raw: &str, revised_raw: &str, extra_intercept_terms: &[String],
    rejected_claims: &[RejectedClaim], dismissed_anchors: &[String],
    left: &ParagraphContext, right: &ParagraphContext,
) -> DocumentTape {
    let prep = |raw: &str| {
        let text = normalize(raw);
        let (hash, (paras, groups)) = (sha256_hex(&text), split_sentences(&text));
        (text, hash, paras, groups)
    };
    let ((orig, orig_hash, o_paras, o_groups), (rev, rev_hash, r_paras, r_groups)) =
        par_join(|| prep(original_raw), || prep(revised_raw));
    let (items, lex) = par_join(
        || align_document(&orig, &rev, &o_paras, &o_groups, &r_paras, &r_groups),
        CompiledLexicon::default_compiled,
    );

    let mut segments = Vec::with_capacity(items.len());
    let mut pending = Vec::new();
    let (mut po, mut pr) = (0usize, 0usize);
    let advance = |span: Option<ByteSpan>, pos: &mut usize| {
        span.map(|sp| {
            debug_assert!(sp.start >= *pos);
            let gap = ByteSpan { start: *pos, end: sp.start, paragraph: sp.paragraph };
            *pos = sp.end;
            gap
        })
    };

    for (k, it) in items.iter().enumerate() {
        let (orig_gap, rev_gap) = (advance(it.orig, &mut po), advance(it.rev, &mut pr));
        let is_equal = matches!(
            (it.orig, it.rev),
            (Some(o), Some(r)) if it.kind == AlignKind::Equal || o.slice(&orig) == r.slice(&rev)
        );
        let change_id = (!is_equal).then(|| {
            let cid = pending.len();
            let o_span = it.orig.unwrap_or_else(|| anchor_span(&items, k, true));
            let r_span = it.rev.unwrap_or_else(|| anchor_span(&items, k, false));
            let in_toc = is_confirmed_both_sides_toc(&items, k, o_span, r_span, &left.toc, &right.toc);
            pending.push((cid, it.kind, o_span, r_span, in_toc));
            ChangeId(cid)
        });
        segments.push(Segment { change_id, orig_gap, rev_gap, orig_span: it.orig, rev_span: it.rev });
    }

    let rules = RiskRules { terms: extra_intercept_terms, claims: rejected_claims, dismissed: dismissed_anchors };
    let (mut changes, units) = classify(&orig, &rev, &pending, &r_paras, &r_groups, lex, rules);
    // A revised segment also selects adjacent gaps. Never authorize a whitespace
    // change outside the sentence as a side effect of typography.
    let stable_layout = orig[po..] == rev[pr..] && segments.iter().all(|s|
        s.orig_gap.map(|g| g.slice(&orig)) == s.rev_gap.map(|g| g.slice(&rev)));
    let prose = stable_layout && ![&orig, &rev].iter().any(|s| s.contains('`') || s.contains("~~~") || s.contains("$$"));
    for c in &mut changes {
        c.signals.adoption = Some(if c.signals.tier != RiskTier::SurfaceCopyedit {
            Adoption::Review
        } else if prose && c.kind == AlignKind::OneToOne
            && adoption::plain(&orig, c.orig, &o_paras, left)
            && adoption::plain(&rev, c.rev, &r_paras, right)
            && adoption::typography(c.orig.slice(&orig), c.rev.slice(&rev)) {
            Adoption::Typography
        } else {
            Adoption::Keep
        });
    }
    let tail_orig = ByteSpan { start: po, end: orig.len(), paragraph: None };
    let tail_rev = ByteSpan { start: pr, end: rev.len(), paragraph: None };
    DocumentTape { orig_hash, rev_hash, orig, rev, segments, tail_orig, tail_rev, changes, units, structural_changes: Vec::new() }
}

type AlignedChange = (usize, AlignKind, ByteSpan, ByteSpan, bool);
struct RiskRules<'a> {
    terms: &'a [String],
    claims: &'a [RejectedClaim],
    dismissed: &'a [String],
}

fn classify(
    orig: &str, rev: &str, pending: &[AlignedChange],
    r_paras: &[(usize, usize)], r_groups: &[Vec<Sentence>],
    lex: &CompiledLexicon, rules: RiskRules<'_>,
) -> (Vec<Change>, Vec<ReviewUnit>) {
    let mut changes = par_map(pending, 32, |&(cid, kind, o_span, r_span, in_toc)| {
        let (os, rs) = (o_span.slice(orig), r_span.slice(rev));
        let mut signals = lex.analyze_change(os, rs, kind, rules.terms);
        if in_toc {
            signals.tier = RiskTier::SurfaceCopyedit;
            signals.primary_kind = RiskKind::SurfaceCopyedit;
            signals.kinds = vec![RiskKind::SurfaceCopyedit];
        }
        Change { id: ChangeId(cid), kind, in_toc, orig: o_span, rev: r_span, unit_id: UnitId(0), signals }
    });

    terms::annotate_changes(orig,rev,&mut changes);
    detect_relocations(&mut changes, orig, rev, r_paras, r_groups);
    apply_claim_lineage(&mut changes, orig, rev, rules.claims, rules.dismissed);
    let units = group_review_units(orig, rev, &mut changes);
    (changes, units)
}

/// Rules cannot change offsets or relocation evidence. Recompute sentence
/// signals only for possible term changes and transient external judgements.
/// Claims can depend on any anchor, so recheck their overlay across all rows.
pub fn reclassify(tape: &mut DocumentTape, rb: &PersonalRulebook) {
    let terms = rb.intercept_terms();
    let lex = CompiledLexicon::default_compiled();
    let mut dirty = Vec::new();
    for (index,c) in tape.changes.iter_mut().enumerate() {
        let s = &mut c.signals;
        let revised = c.rev.slice(&tape.rev);
        if !s.slop_added.is_empty() || s.sniper_folded || s.proof_quote.is_some()
            || s.primary_kind == RiskKind::ScopeLeap
            || terms.iter().any(|t| count_term_matches(revised, t) > 0)
        {
            let mut fresh = lex.analyze_change(c.orig.slice(&tape.orig), revised, c.kind, &terms);
            fresh.adoption = s.adoption.take();
            fresh.relocation = s.relocation.take();
            if c.in_toc {
                fresh.kinds = vec![RiskKind::SurfaceCopyedit];
                fresh.primary_kind = RiskKind::SurfaceCopyedit;
                fresh.tier = RiskTier::SurfaceCopyedit;
            }
            *s = fresh;
            dirty.push(index);
        } else if s.reverted_before {
            s.reverted_before = false;
            s.reverted_trigger = None;
            s.tier = s.primary_kind.tier();
        }
    }
    if !dirty.is_empty() {
        let mut updated: Vec<_> = dirty.iter().map(|&i| tape.changes[i].clone()).collect();
        terms::annotate_changes(&tape.orig, &tape.rev, &mut updated);
        for (i,mut c) in dirty.into_iter().zip(updated) {
            if c.signals.relocation.is_some() {
                risk::mark_relocated(&mut c.signals);
            }
            tape.changes[i] = c;
        }
    }
    apply_claim_lineage(&mut tape.changes, &tape.orig, &tape.rev, &rb.rejected_claims, &rb.dismissed_anchors);
    for c in &mut tape.changes {
        c.signals.adoption = match c.signals.adoption {
            None => None,
            _ if c.signals.tier != RiskTier::SurfaceCopyedit => Some(Adoption::Review),
            Some(Adoption::Typography) => Some(Adoption::Typography),
            _ => Some(Adoption::Keep),
        };
    }
    tape.units = group_review_units(&tape.orig, &tape.rev, &mut tape.changes);
}

pub fn audit_text(original_raw: &str, revised_raw: &str) -> DocumentTape { build_tape(original_raw, revised_raw) }

pub fn audit_text_with_rulebook(original_raw: &str, revised_raw: &str, rulebook: &PersonalRulebook) -> DocumentTape {
    build_tape_with_rulebook(original_raw, revised_raw, rulebook)
}

pub fn audit_docx(orig_docx: &[u8], rev_docx: &[u8]) -> Result<DocumentTape, CoreError> {
    audit_docx_with_rulebook(orig_docx, rev_docx, &PersonalRulebook::default())
}

pub fn audit_docx_with_rulebook(orig_docx: &[u8], rev_docx: &[u8], rulebook: &PersonalRulebook) -> Result<DocumentTape, CoreError> {
    let (orig_text, toc_o, rev_text, toc_r, structural) = extract_docx_audit_pair(orig_docx, rev_docx)?;
    let mut tape = build_tape_inner(&orig_text, &rev_text, &rulebook.intercept_terms(), &rulebook.rejected_claims, &rulebook.dismissed_anchors, &toc_o, &toc_r);
    tape.structural_changes = structural;
    Ok(tape)
}

pub fn audit_hybrid_docx_text(orig_docx: &[u8], revised_raw: &str) -> Result<DocumentTape, CoreError> {
    audit_hybrid_docx_text_with_rulebook(orig_docx, revised_raw, &PersonalRulebook::default())
}

pub fn audit_hybrid_docx_text_with_rulebook(orig_docx: &[u8], revised_raw: &str, rulebook: &PersonalRulebook) -> Result<DocumentTape, CoreError> {
    let (orig_text, toc_o) = extract_docx_text_and_toc(orig_docx)?;
    Ok(build_tape_inner(&orig_text, revised_raw, &rulebook.intercept_terms(), &rulebook.rejected_claims, &rulebook.dismissed_anchors, &toc_o, &ParagraphContext::default()))
}

pub fn audit_hybrid_text_docx_with_rulebook(original_raw: &str, rev_docx: &[u8], rulebook: &PersonalRulebook) -> Result<DocumentTape, CoreError> {
    let (rev_text, toc_r) = extract_docx_text_and_toc(rev_docx)?;
    Ok(build_tape_inner(original_raw, &rev_text, &rulebook.intercept_terms(), &rulebook.rejected_claims, &rulebook.dismissed_anchors, &ParagraphContext::default(), &toc_r))
}

fn apply_claim_lineage(
    changes: &mut [Change], orig: &str, rev: &str, rejected_claims: &[RejectedClaim], dismissed_anchors: &[String],
) {
    let active: Vec<_> = rejected_claims.iter()
        .filter(|cl| cl.rev.chars().count() >= 2 || (cl.rev.is_empty() && cl.orig.chars().count() >= 2) || cl.anchor.chars().count() >= 8)
        .collect();
    if active.is_empty() { return; }
    for c in changes {
        let (o_text, r_text) = (c.orig.slice(orig), c.rev.slice(rev));
        if dismissed_anchors.iter().any(|d| anchor_similarity(o_text, d) >= 0.85) { continue; }
        let verbatim_hit = |cl: &&RejectedClaim| if !cl.rev.is_empty() {
            (count_term_matches(r_text, &cl.rev) > 0 || c.signals.deltas.iter().any(|d| count_term_matches(&d.rev_text, &cl.rev) > 0))
                && count_term_matches(o_text, &cl.rev) == 0
        } else {
            count_term_matches(o_text, &cl.orig) > 0 && count_term_matches(r_text, &cl.orig) == 0
        };
        let anchor_hit = |cl: &&RejectedClaim| {
            !cl.anchor.is_empty()
                && c.signals.tier != RiskTier::SurfaceCopyedit
                && anchor_similarity(o_text, &cl.anchor) >= 0.55
        };
        if let Some(cl) = active.iter().find(|cl| verbatim_hit(cl) || anchor_hit(cl)) {
            c.signals.reverted_before = true;
            c.signals.reverted_trigger = Some(if !cl.rev.is_empty() { format!("{} → {}", cl.orig, cl.rev) } else { cl.orig.clone() });
            c.signals.tier = RiskTier::SemanticRisk;
        }
    }
}

fn is_confirmed_both_sides_toc(
    items: &[RawItem], k: usize, o_span: ByteSpan, r_span: ByteSpan,
    toc_orig: &BTreeSet<usize>, toc_rev: &BTreeSet<usize>,
) -> bool {
    if toc_orig.is_empty() || toc_rev.is_empty() { return false; }
    let it = &items[k];
    let orig_toc = |sp: Option<ByteSpan>| sp.and_then(|s| s.paragraph).is_some_and(|p| toc_orig.contains(&p));
    let rev_toc = |sp: Option<ByteSpan>| sp.and_then(|s| s.paragraph).is_some_and(|p| toc_rev.contains(&p));
    match (it.orig, it.rev) {
        (Some(_), Some(_)) => orig_toc(it.orig) && rev_toc(it.rev),
        (Some(_), None) => {
            if !orig_toc(it.orig) { return false; }
            if rev_toc(Some(r_span)) { return true; }
            hunk_is_both_sides_toc(items, k, toc_orig, toc_rev)
        }
        (None, Some(_)) => {
            if !rev_toc(it.rev) { return false; }
            if orig_toc(Some(o_span)) { return true; }
            hunk_is_both_sides_toc(items, k, toc_orig, toc_rev)
        }
        (None, None) => false,
    }
}

fn hunk_is_both_sides_toc(items: &[RawItem], k: usize, toc_orig: &BTreeSet<usize>, toc_rev: &BTreeSet<usize>) -> bool {
    let one_sided = |it: &RawItem| matches!(it.kind, AlignKind::Delete | AlignKind::Insert);
    let mut start = k;
    while start > 0 && one_sided(&items[start - 1]) { start -= 1; }
    let mut end = k + 1;
    while end < items.len() && one_sided(&items[end]) { end += 1; }
    let (mut has_del, mut has_ins) = (false, false);
    for it in &items[start..end] {
        match it.kind {
            AlignKind::Delete => {
                if !it.orig.and_then(|s| s.paragraph).is_some_and(|p| toc_orig.contains(&p)) { return false; }
                has_del = true;
            }
            AlignKind::Insert => {
                if !it.rev.and_then(|s| s.paragraph).is_some_and(|p| toc_rev.contains(&p)) { return false; }
                has_ins = true;
            }
            _ => return false,
        }
    }
    has_del && has_ins
}

fn anchor_span(items: &[RawItem], k: usize, want_orig: bool) -> ByteSpan {
    let pick = |it: &RawItem| it.orig.zip(it.rev).map(|(o, r)| if want_orig { o } else { r });
    items[..k].iter().rev().find_map(pick)
        .map(|s| ByteSpan { start: s.end, end: s.end, paragraph: s.paragraph })
        .or_else(|| items[k + 1..].iter().find_map(pick).map(|s| ByteSpan { start: s.start, end: s.start, paragraph: s.paragraph }))
        .unwrap_or(ByteSpan { start: 0, end: 0, paragraph: None })
}

fn group_review_units(orig: &str, rev: &str, changes: &mut [Change]) -> Vec<ReviewUnit> {
    let gap_ok = |text: &str, a: ByteSpan, b: ByteSpan| {
        let g = if b.start >= a.end { &text[a.end..b.start] } else { "" };
        g.trim().is_empty() && !g.contains("\n\n")
    };
    let one_sided = |k| matches!(k, AlignKind::Insert | AlignKind::Delete);
    let (mut units, mut i) = (Vec::new(), 0);
    while i < changes.len() {
        let mut end = i + 1;
        while end < changes.len()
            && (one_sided(changes[end - 1].kind) || one_sided(changes[end].kind))
            && gap_ok(orig, changes[end - 1].orig, changes[end].orig)
            && gap_ok(rev, changes[end - 1].rev, changes[end].rev)
        {
            end += 1;
        }
        let uid = UnitId(units.len());
        let (mut has_o, mut has_r, mut tier, mut change_ids) = (false, false, RiskTier::SurfaceCopyedit, Vec::with_capacity(end - i));
        for c in &mut changes[i..end] {
            (c.unit_id, has_o, has_r, tier) = (uid, has_o || !c.orig.is_empty(), has_r || !c.rev.is_empty(), tier.min(c.signals.tier));
            change_ids.push(c.id);
        }
        units.push(ReviewUnit { id: uid, change_ids, one_sided: !(has_o && has_r), tier });
        i = end;
    }
    units
}
