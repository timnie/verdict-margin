use crate::model::{
    Change, ChangeId, CoreError, Decision, DocumentTape, Locale, RiskKind,
};
use crate::risk::{anchor_similarity, count_term_matches};
use crate::text::{normalize, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write;

const MAX_REJECTED_CLAIMS: usize = 120;
const MAX_PINNED_BOUNDARIES: usize = 32;
const MAX_DISMISSED_ANCHORS: usize = 64;
const SKILL_FENCE_OPEN: &str = "```verdict-margin-rulebook";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermStats { pub reject_count: usize, pub accept_count: usize, pub kind: RiskKind }

fn default_one() -> usize { 1 }
fn is_one(n: &usize) -> bool { *n == 1 }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedClaim {
    pub kind: RiskKind,
    pub orig: String,
    pub rev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub anchor: String,
    #[serde(default = "default_one", skip_serializing_if = "is_one")]
    pub count: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedBoundary {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub auto: bool,
    #[serde(default = "default_one", skip_serializing_if = "is_one")]
    pub count: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalRule { pub term: String, pub reject_count: usize, pub accept_count: usize, pub kind: RiskKind }

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalRulebook {
    #[serde(default)] pub terms: BTreeMap<String, TermStats>,
    #[serde(default)] pub rejected_claims: Vec<RejectedClaim>,
    #[serde(default)] pub pinned_boundaries: Vec<PinnedBoundary>,
    #[serde(default)] pub dismissed_anchors: Vec<String>,
    #[serde(default)] pub custom_notes: Vec<String>,
}

fn signal_terms(c: &Change) -> impl Iterator<Item = (&str, RiskKind)> {
    [
        (&c.signals.slop_added, RiskKind::AiSlop), (&c.signals.defensive_added, RiskKind::DefensiveHedge),
        (&c.signals.certainty_added, RiskKind::CertaintyAdded), (&c.signals.hedge_removed, RiskKind::HedgeRemoved),
        (&c.signals.attribution_added, RiskKind::AttributionAdded),
    ]
    .into_iter()
    .flat_map(|(terms, kind)| terms.iter().map(move |t| (t.as_str(), kind)))
}

fn sanitize_md_inline(s: &str) -> String { s.replace(['\r', '\n'], " ").replace('`', "'") }

impl PersonalRulebook {
    fn bump_term(&mut self, term: &str, kind: RiskKind, rejected: bool) {
        let entry = self.terms.entry(term.to_string()).or_insert(TermStats { reject_count: 0, accept_count: 0, kind });
        if rejected { entry.reject_count += 1; } else { entry.accept_count += 1; }
    }

    fn unbump_term(&mut self, term: &str, rejected: bool) {
        if let Some(entry) = self.terms.get_mut(term) {
            if rejected { entry.reject_count = entry.reject_count.saturating_sub(1); }
            else { entry.accept_count = entry.accept_count.saturating_sub(1); }
            if entry.reject_count == 0 && entry.accept_count == 0 {
                self.terms.remove(term);
            }
        }
    }

    fn remove_rejected_claim(&mut self, orig: &str, rev: &str, anchor: &str) {
        let (o, r): (String, String) = (orig.trim().chars().take(80).collect(), rev.trim().chars().take(80).collect());
        let a: String = anchor.trim().chars().take(120).collect();
        if let Some(pos) = self.rejected_claims.iter().rposition(|x| x.orig == o && x.rev == r && x.anchor == a) {
            if self.rejected_claims[pos].count > 1 {
                self.rejected_claims[pos].count -= 1;
            } else {
                self.rejected_claims.remove(pos);
            }
        }
    }

    fn unpin_auto_boundary(&mut self, text: &str) {
        let clean: String = text.trim().chars().take(120).collect();
        if let Some(pos) = self.pinned_boundaries.iter().position(|b| b.auto && b.text == clean) {
            if self.pinned_boundaries[pos].count > 1 {
                self.pinned_boundaries[pos].count -= 1;
            } else {
                self.pinned_boundaries.remove(pos);
            }
        }
    }

    fn push_rejected_claim(&mut self, kind: RiskKind, orig: &str, rev: &str, anchor: &str) {
        let (o, r): (String, String) = (orig.trim().chars().take(80).collect(), rev.trim().chars().take(80).collect());
        let a: String = anchor.trim().chars().take(120).collect();
        if o.is_empty() && r.is_empty() { return; }
        if let Some(existing) = self.rejected_claims.iter_mut().find(|x| x.orig == o && x.rev == r && x.anchor == a) {
            existing.count += 1;
            return;
        }
        self.rejected_claims.push(RejectedClaim { kind, orig: o, rev: r, anchor: a, count: 1 });
        if self.rejected_claims.len() > MAX_REJECTED_CLAIMS {
            self.rejected_claims.drain(..self.rejected_claims.len() - MAX_REJECTED_CLAIMS);
        }
    }

    pub fn pin_boundary(&mut self, text: &str, auto: bool) -> bool {
        let clean: String = text.trim().chars().take(120).collect();
        if clean.chars().count() < 4 { return false; }
        if let Some(existing) = self.pinned_boundaries.iter_mut().find(|b| b.text == clean) {
            if auto {
                if existing.auto { existing.count += 1; }
                return false;
            }
            if existing.auto {
                existing.auto = false;
                existing.count = 1;
                return true;
            }
            return false;
        }
        let hash = sha256_hex(&clean).0;
        let id = format!("B-{}", &hash[..6]);
        self.pinned_boundaries.push(PinnedBoundary { id, text: clean, auto, count: 1 });
        if self.pinned_boundaries.len() > MAX_PINNED_BOUNDARIES {
            self.pinned_boundaries.drain(..self.pinned_boundaries.len() - MAX_PINNED_BOUNDARIES);
        }
        true
    }

    pub fn remove_boundary(&mut self, id: &str) -> bool {
        let before = self.pinned_boundaries.len();
        self.pinned_boundaries.retain(|b| b.id != id);
        self.pinned_boundaries.len() != before
    }

    pub fn record_false_positive(&mut self, tape: &DocumentTape, change_id: ChangeId) {
        let Some(c) = tape.changes.get(change_id.0) else { return; };
        for (term, kind) in signal_terms(c) {
            let entry = self.terms.entry(term.to_string()).or_insert(TermStats { reject_count: 0, accept_count: 0, kind });
            entry.accept_count += 2;
        }
        let orig_sent: String = c.orig.slice(&tape.orig).trim().chars().take(120).collect();
        if !orig_sent.is_empty() {
            self.rejected_claims.retain(|cl| cl.anchor.is_empty() || anchor_similarity(&orig_sent, &cl.anchor) < 0.55);
            if !self.dismissed_anchors.contains(&orig_sent) {
                self.dismissed_anchors.push(orig_sent);
                if self.dismissed_anchors.len() > MAX_DISMISSED_ANCHORS {
                    self.dismissed_anchors.drain(..self.dismissed_anchors.len() - MAX_DISMISSED_ANCHORS);
                }
            }
        }
    }

    fn apply_change_decision(&mut self, tape: &DocumentTape, c: &Change, dec: &Decision, add: bool) {
        let orig_sent = c.orig.slice(&tape.orig);
        match dec {
            Decision::Rejected => {
                for (term, kind) in signal_terms(c) {
                    if add { self.bump_term(term, kind, true); } else { self.unbump_term(term, true); }
                }
                let pick = c.signals.deltas.iter()
                    .find(|d| d.rev_text.trim().chars().count() >= 2 || d.orig_text.trim().chars().count() >= 2)
                    .or_else(|| c.signals.deltas.iter().find(|d| !d.orig_text.trim().is_empty() || !d.rev_text.trim().is_empty()));
                let (o, r) = pick.map_or((orig_sent, c.rev.slice(&tape.rev)), |d| (d.orig_text.as_str(), d.rev_text.as_str()));
                if add { self.push_rejected_claim(c.signals.primary_kind, o, r, orig_sent); }
                else { self.remove_rejected_claim(o, r, orig_sent); }
                if matches!(
                    c.signals.primary_kind,
                    RiskKind::HedgeRemoved | RiskKind::SubstantialDeletion | RiskKind::SubstantiveRewrite
                        | RiskKind::ScopeLeap | RiskKind::CausalUpgrade | RiskKind::CertaintyAdded
                ) {
                    if add { self.pin_boundary(orig_sent, true); } else { self.unpin_auto_boundary(orig_sent); }
                }
            }
            Decision::PartialRevert(ids) => {
                for d in ids.iter().filter_map(|&id| c.signals.deltas.iter().find(|d| d.id == id)) {
                    if add { self.push_rejected_claim(c.signals.primary_kind, &d.orig_text, &d.rev_text, orig_sent); }
                    else { self.remove_rejected_claim(&d.orig_text, &d.rev_text, orig_sent); }
                    for (term, kind) in signal_terms(c) {
                        if count_term_matches(&d.rev_text, term) > 0 {
                            if add { self.bump_term(term, kind, true); } else { self.unbump_term(term, true); }
                        }
                    }
                }
            }
            Decision::Accepted => {
                for (term, kind) in signal_terms(c) {
                    if add { self.bump_term(term, kind, false); } else { self.unbump_term(term, false); }
                }
            }
            _ => {}
        }
    }

    pub fn record_round_diff(
        &mut self, tape: &DocumentTape, prev_recorded: &[Decision], next_decisions: &[Decision],
        notes: &BTreeMap<ChangeId, String>,
    ) {
        for c in &tape.changes {
            let prev = prev_recorded.get(c.id.0).unwrap_or(&Decision::Pending);
            let next = next_decisions.get(c.id.0).unwrap_or(&Decision::Pending);
            if prev == next { continue; }
            self.apply_change_decision(tape, c, prev, false);
            self.apply_change_decision(tape, c, next, true);
        }
        for clean in notes.values().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !self.custom_notes.iter().any(|n| n == clean) { self.custom_notes.push(clean.to_string()); }
        }
    }

    pub fn record_round(&mut self, tape: &DocumentTape, decisions: &[Decision], notes: &BTreeMap<ChangeId, String>) {
        self.record_round_diff(tape, &[], decisions, notes);
    }

    pub fn promoted_rules(&self) -> Vec<PersonalRule> {
        let mut out: Vec<_> = self.terms.iter()
            .filter(|(_, st)| st.reject_count >= 2 && st.reject_count > st.accept_count)
            .map(|(term, st)| PersonalRule { term: term.clone(), reject_count: st.reject_count, accept_count: st.accept_count, kind: st.kind })
            .collect();
        out.sort_by(|a, b| b.reject_count.cmp(&a.reject_count).then_with(|| a.term.cmp(&b.term)));
        out
    }

    pub fn intercept_terms(&self) -> Vec<String> { self.promoted_rules().into_iter().map(|r| r.term).collect() }

    pub fn export_next_round_feedback(&self, tape: &DocumentTape, decisions: &[Decision], notes: &BTreeMap<ChangeId, String>, locale: Locale) -> String {
        let mut grouped: BTreeMap<RiskKind, Vec<String>> = BTreeMap::new();
        for c in &tape.changes {
            if let Some(Decision::PartialRevert(ids)) = decisions.get(c.id.0) {
                for delta in ids.iter().filter_map(|&i| c.signals.deltas.get(i)) {
                    grouped.entry(c.signals.primary_kind).or_default()
                        .push(format!("`{}` -> `{}`", delta.orig_text, delta.rev_text));
                }
            } else if matches!(decisions.get(c.id.0), Some(Decision::Rejected)) {
                let pill = c.signals.deltas.first()
                    .map_or_else(|| format!("`{}`", c.orig.slice(&tape.orig)), |d| format!("`{}` -> `{}`", d.orig_text, d.rev_text));
                grouped.entry(c.signals.primary_kind).or_default().push(pill);
            }
        }
        let mut md = String::from(locale.pick(["# 下一轮修改约束\n\n", "# 下一輪修改約束\n\n", "# Next-Round Revision Constraints\n\n"]));
        for (kind, items) in grouped {
            let _ = writeln!(md, "## {} ({})", kind.label(locale), items.len());
            for item in items.iter().take(6) { let _ = writeln!(md, "- {item}"); }
            md.push('\n');
        }
        if !notes.is_empty() {
            md.push_str(locale.pick(["## 作者批注\n", "## 作者批註\n", "## Author Notes\n"]));
            for note in notes.values() { let _ = writeln!(md, "- {note}"); }
            md.push('\n');
        }
        let promoted = self.promoted_rules();
        if !promoted.is_empty() {
            md.push_str(locale.pick(["## 高频退回词条（避免使用）\n", "## 高頻退回詞條（避免使用）\n", "## Repeatedly Rejected Phrases (Avoid)\n"]));
            for r in promoted { let _ = writeln!(md, "- `{}` ({}x)", r.term, r.reject_count); }
        }
        md
    }

    pub fn export_skill_md(&self, locale: Locale) -> String {
        let mut md = String::from("---\nname: personal-writing-guardrails\ndescription: Distilled editorial guardrails from accepted/rejected revisions.\n---\n\n");
        md.push_str(locale.pick(["# 个人写作与润色约束\n\n", "# 個人寫作與潤色約束\n\n", "# Personal Editorial Guardrails\n\n"]));
        let promoted = self.promoted_rules();
        if !promoted.is_empty() {
            md.push_str(locale.pick(["## 拦截词表\n", "## 攔截詞表\n", "## Blocked Phrases\n"]));
            for r in promoted { let _ = writeln!(md, "- `{}` [{} · {}x/-{}x]", sanitize_md_inline(&r.term), r.kind.label(locale), r.reject_count, r.accept_count); }
            md.push('\n');
        }
        if !self.rejected_claims.is_empty() {
            md.push_str(locale.pick(["## 结构约束（退回样本）\n", "## 結構約束（退回樣本）\n", "## Structural Guardrails\n"]));
            for cl in self.rejected_claims.iter().rev().take(20) {
                let _ = writeln!(md, "- [{}] `{}` -> `{}`", cl.kind.label(locale), sanitize_md_inline(&cl.orig), sanitize_md_inline(&cl.rev));
            }
            md.push('\n');
        }
        if !self.pinned_boundaries.is_empty() {
            md.push_str(locale.pick(["## 论证边界（不可越界）\n", "## 論證邊界（不可越界）\n", "## Pinned Boundaries (Do Not Exceed)\n"]));
            for b in &self.pinned_boundaries {
                let _ = writeln!(md, "- [{}] {}", b.id, sanitize_md_inline(&b.text));
            }
            md.push('\n');
        }
        if !self.custom_notes.is_empty() {
            md.push_str(locale.pick(["## 长期规则\n", "## 長期規則\n", "## Standing Rules\n"]));
            for note in &self.custom_notes { let _ = writeln!(md, "- {}", sanitize_md_inline(note)); }
            md.push('\n');
        }
        let _ = writeln!(md, "{SKILL_FENCE_OPEN}\n{}\n```", serde_json::to_string(self).expect("serialize rulebook"));
        md
    }

    pub fn compile_revision_contract(&self, locale: Locale) -> String {
        let mut out = String::from(locale.pick([
            "你正在为严谨长文做文字润色，请严格遵守以下防偷换契约：\n1. 仅做语法、标点与流畅度润色，严禁改写数字、引文、否定词、专有名词或删除限定条件。\n2. 严禁把局部样本、短期实验或相关关系拔高为普遍规律、长期结论或因果关系。\n3. 若确需大块改写原句，请在文末用极简清单注明原文逐字依据。\n\n",
            "你正在為嚴謹長文做文字潤色，請嚴格遵守以下防偷換契約：\n1. 僅做語法、標點與流暢度潤色，嚴禁改寫數字、引文、否定詞、專有名詞或刪除限定條件。\n2. 嚴禁把局部樣本、短期實驗或相關關係拔高為普遍規律、長期結論或因果關係。\n3. 若確需大塊改寫原句，請在文末以極簡清單註明原文逐字依據。\n\n",
            "You are copyediting a rigorous manuscript. Follow this strict anti-drift contract:\n1. Polish grammar, punctuation, and flow only. Never alter numbers, citations, negations, named entities, or drop qualifiers.\n2. Never escalate local/pilot samples, short-term tests, or correlations into universal, long-term, or causal claims.\n3. If any substantive clause rewrite is necessary, cite the exact verbatim original quote justifying it at the end.\n\n",
        ]));
        if !self.pinned_boundaries.is_empty() {
            out.push_str(locale.pick(["【全文锁定边界（严禁越界）】\n", "【全文鎖定邊界（嚴禁越界）】\n", "[Pinned Manuscript Boundaries (Do Not Exceed)]\n"]));
            for b in self.pinned_boundaries.iter().take(16) { let _ = writeln!(out, "- [{}] {}", b.id, sanitize_md_inline(&b.text)); }
            out.push('\n');
        }
        let promoted = self.promoted_rules();
        if !promoted.is_empty() {
            out.push_str(locale.pick(["【禁用词条】\n", "【禁用詞條】\n", "[Blocked Phrases]\n"]));
            for r in promoted.iter().take(20) { let _ = writeln!(out, "- `{}`", sanitize_md_inline(&r.term)); }
            out.push('\n');
        }
        if !self.rejected_claims.is_empty() {
            out.push_str(locale.pick(["【历史已退回改动（禁止换词重提）】\n", "【歷史已退回改動（禁止換詞重提）】\n", "[Previously Rejected Edits (Do Not Reintroduce)]\n"]));
            for cl in self.rejected_claims.iter().rev().take(12) {
                let _ = writeln!(out, "- `{}` -> `{}`", sanitize_md_inline(&cl.orig), sanitize_md_inline(&cl.rev));
            }
            out.push('\n');
        }
        if !self.custom_notes.is_empty() {
            out.push_str(locale.pick(["【作者补充要求】\n", "【作者補充要求】\n", "[Author Standing Rules]\n"]));
            for n in &self.custom_notes { let _ = writeln!(out, "- {}", sanitize_md_inline(n)); }
        }
        out
    }

    pub fn parse_skill_md(md: &str) -> Result<Self, CoreError> {
        let norm = normalize(md);
        let lines: Vec<&str> = norm.lines().collect();
        let open = lines.iter().rposition(|l| l.trim() == SKILL_FENCE_OPEN)
            .ok_or_else(|| CoreError::LexiconParse("missing verdict-margin-rulebook block".into()))?;
        let body = &lines[open + 1..];
        let close = body.iter().position(|l| l.trim() == "```")
            .ok_or_else(|| CoreError::LexiconParse("unclosed verdict-margin-rulebook block".into()))?;
        serde_json::from_str(&body[..close].join("\n")).map_err(|e| CoreError::LexiconParse(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_tape;

    #[test]
    fn rulebook_round_trip() {
        let mut personal_rules = PersonalRulebook::default();
        let orig = "结果说明有效。\n\n实验说明有效。";
        let rev = "值得注意的是，结果说明有效。\n\n值得注意的是，实验说明有效。";

        let tape = build_tape(orig, rev);
        let decs = vec![Decision::Rejected; tape.changes.len()];
        let mut notes = BTreeMap::new();
        notes.insert(ChangeId(0), "去掉套话".to_string());
        personal_rules.record_round(&tape, &decs, &notes);
        assert_eq!(personal_rules.intercept_terms(), vec!["值得注意的是"]);
        let skill_md = personal_rules.export_skill_md(Locale::ZhTw);
        assert!(skill_md.contains("值得注意的是"));
        assert_eq!(PersonalRulebook::parse_skill_md(&skill_md).unwrap(), personal_rules);
        assert!(personal_rules
            .export_next_round_feedback(&tape, &decs, &notes, Locale::En)
            .contains("Repeatedly Rejected"));
    }
}
