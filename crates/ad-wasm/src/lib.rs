use ad_core::{
    apply_partial_revert, apply_sniper_response, audit_docx_with_rulebook,
    audit_hybrid_docx_text_with_rulebook, audit_hybrid_text_docx_with_rulebook,
    audit_text_with_rulebook, build_sniper_batch, merge, patch_docx_with_notes, AlignKind,
    AtomicDelta, ChangeId, CompiledLexicon, CoreError, Decision, DocumentTape, Locale,
    PendingPolicy, PersonalRulebook,
};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::str::FromStr;
use wasm_bindgen::prelude::*;

type Notes = BTreeMap<ChangeId, String>;

#[cold]
#[inline(never)]
fn js_err_dyn(e: &dyn Display) -> JsValue { JsValue::from_str(&e.to_string()) }
fn js_err(e: impl Display) -> JsValue { js_err_dyn(&e) }

#[inline(never)]
fn parse_tape(json: &str) -> Result<DocumentTape, JsValue> {
    serde_json::from_str(json).map_err(js_err)
}

#[inline(never)]
fn parse_decisions(json: &str) -> Result<Vec<Decision>, JsValue> {
    serde_json::from_str(json).map_err(js_err)
}

#[inline(never)]
fn tape_to_json(tape: &DocumentTape) -> Result<String, JsValue> {
    serde_json::to_string(tape).map_err(js_err)
}

#[inline(never)]
fn rb_to_json(rb: &PersonalRulebook) -> Result<String, JsValue> {
    serde_json::to_string(rb).map_err(js_err)
}

#[inline(never)]
fn parse_rulebook(json: &str) -> Result<PersonalRulebook, JsValue> {
    if json.trim().is_empty() { Ok(PersonalRulebook::default()) } else { serde_json::from_str(json).map_err(js_err) }
}

fn parse_pending_policy(policy: &str) -> Result<PendingPolicy, JsValue> {
    match policy.trim().to_ascii_lowercase().as_str() {
        "safe" | "safe_default" | "" => Ok(PendingPolicy::SafeDefault),
        "revised" | "true" => Ok(PendingPolicy::Revised),
        "original" | "false" => Ok(PendingPolicy::Original),
        other => {
            let mut msg = String::from("invalid pending policy: ");
            msg.push_str(other);
            Err(JsValue::from_str(&msg))
        }
    }
}

#[inline(never)]
fn parse_merge_inputs(tape_json: &str, decisions_json: &str, pending_policy: &str) -> Result<(DocumentTape, Vec<Decision>, PendingPolicy), JsValue> {
    let (tape, decisions) = (parse_tape(tape_json)?, parse_decisions(decisions_json)?);
    if decisions.len() != tape.changes.len() {
        return Err(js_err(CoreError::DecisionCountMismatch {
            expected: tape.changes.len(),
            actual: decisions.len(),
        }));
    }
    Ok((tape, decisions, parse_pending_policy(pending_policy)?))
}

#[inline(never)]
fn parse_approved_notes(json: &str) -> Result<BTreeMap<String, String>, JsValue> {
    if json.trim().is_empty() { Ok(BTreeMap::new()) } else { serde_json::from_str(json).map_err(js_err) }
}

#[inline(never)]
fn parse_round(tape_json: &str, decisions_json: &str, notes_json: &str) -> Result<(DocumentTape, Vec<Decision>, Notes), JsValue> {
    let (tape, decisions, _) = parse_merge_inputs(tape_json, decisions_json, "safe")?;
    Ok((tape, decisions, serde_json::from_str(notes_json).map_err(js_err)?))
}

#[wasm_bindgen]
pub fn reclassify_json(tape_json: &str, rulebook_json: &str) -> Result<String, JsValue> {
    let mut tape = parse_tape(tape_json)?;
    for (i, c) in tape.changes.iter().enumerate() {
        if c.id.0 != i || tape.orig.get(c.orig.start..c.orig.end).is_none() || tape.rev.get(c.rev.start..c.rev.end).is_none() {
            return Err(JsValue::from_str("invalid alignment"));
        }
    }
    ad_core::reclassify(&mut tape, &parse_rulebook(rulebook_json)?);
    tape_to_json(&tape)
}

#[wasm_bindgen]
pub fn audit_text_with_rulebook_json(orig: &str, rev: &str, rulebook_json: &str) -> Result<String, JsValue> {
    tape_to_json(&audit_text_with_rulebook(orig, rev, &parse_rulebook(rulebook_json)?))
}

#[wasm_bindgen]
pub fn content_digest(bytes: &[u8]) -> String { ad_core::sha256_bytes(bytes).0 }

#[wasm_bindgen]
pub fn docx_preview(bytes: &[u8]) -> Result<String, JsValue> {
    Ok(ad_core::normalize(&ad_core::extract_docx_text(bytes).map_err(js_err)?))
}

#[wasm_bindgen]
pub fn audit_docx_with_rulebook_json(orig_docx: &[u8], rev_docx: &[u8], rulebook_json: &str) -> Result<String, JsValue> {
    tape_to_json(&audit_docx_with_rulebook(orig_docx, rev_docx, &parse_rulebook(rulebook_json)?).map_err(js_err)?)
}

#[wasm_bindgen]
pub fn audit_hybrid_docx_text_with_rulebook_json(orig_docx: &[u8], rev: &str, rulebook_json: &str) -> Result<String, JsValue> {
    tape_to_json(&audit_hybrid_docx_text_with_rulebook(orig_docx, rev, &parse_rulebook(rulebook_json)?).map_err(js_err)?)
}

#[wasm_bindgen]
pub fn audit_hybrid_text_docx_with_rulebook_json(orig: &str, rev_docx: &[u8], rulebook_json: &str) -> Result<String, JsValue> {
    tape_to_json(&audit_hybrid_text_docx_with_rulebook(orig, rev_docx, &parse_rulebook(rulebook_json)?).map_err(js_err)?)
}

#[wasm_bindgen]
pub fn resolved_layout_json(tape_json: &str, decisions_json: &str) -> Result<String, JsValue> {
    let (tape, decisions, _) = parse_merge_inputs(tape_json, decisions_json, "safe")?;
    serde_json::to_string(&ad_core::merge::resolved_layout(&tape, &decisions)).map_err(js_err)
}

#[wasm_bindgen]
pub fn merge_json(tape_json: &str, decisions_json: &str, pending_policy: &str) -> Result<String, JsValue> {
    let (tape, decisions, policy) = parse_merge_inputs(tape_json, decisions_json, pending_policy)?;
    Ok(merge(&tape, &decisions, policy))
}

// One immutable input for both the downloaded file and the next-round text.
// Transfer each output once, without JSON-encoding the Word archive.
#[wasm_bindgen]
pub struct CleanDraft {
    text: String,
    word: Vec<u8>,
}

#[wasm_bindgen]
impl CleanDraft {
    pub fn take_text(&mut self) -> String { std::mem::take(&mut self.text) }
    pub fn take_word(&mut self) -> Vec<u8> { std::mem::take(&mut self.word) }
}

#[wasm_bindgen]
pub fn clean_draft(orig_docx: &[u8], tape_json: &str, decisions_json: &str, pending_policy: &str, approved_notes_json: &str) -> Result<CleanDraft, JsValue> {
    let (tape, decisions, policy) = parse_merge_inputs(tape_json, decisions_json, pending_policy)?;
    let notes = parse_approved_notes(approved_notes_json)?;
    let word = patch_docx_with_notes(orig_docx, &tape, &decisions, policy, None, &notes).map_err(js_err)?;
    Ok(CleanDraft { text: merge(&tape, &decisions, policy), word })
}

#[wasm_bindgen]
pub fn patch_docx_clean_bytes(orig_docx: &[u8], tape_json: &str, decisions_json: &str, pending_policy: &str, approved_notes_json: &str) -> Result<Vec<u8>, JsValue> {
    let (tape, decisions, policy) = parse_merge_inputs(tape_json, decisions_json, pending_policy)?;
    let notes = parse_approved_notes(approved_notes_json)?;
    patch_docx_with_notes(orig_docx, &tape, &decisions, policy, None, &notes).map_err(js_err)
}

#[wasm_bindgen]
pub fn patch_docx_tracked_bytes(orig_docx: &[u8], tape_json: &str, decisions_json: &str, pending_policy: &str, author: &str, approved_notes_json: &str) -> Result<Vec<u8>, JsValue> {
    let (tape, decisions, policy) = parse_merge_inputs(tape_json, decisions_json, pending_policy)?;
    let notes = parse_approved_notes(approved_notes_json)?;
    patch_docx_with_notes(orig_docx, &tape, &decisions, policy, Some(author), &notes).map_err(js_err)
}

#[wasm_bindgen]
pub fn apply_partial_revert_json(orig: &str, rev: &str, deltas_json: &str, reverted_ids_json: &str) -> Result<String, JsValue> {
    let deltas: Vec<AtomicDelta> = serde_json::from_str(deltas_json).map_err(js_err)?;
    let reverted_ids: Vec<usize> = serde_json::from_str(reverted_ids_json).map_err(js_err)?;
    Ok(apply_partial_revert(orig, rev, &deltas, &reverted_ids))
}

#[wasm_bindgen]
pub fn rescan_sentence_json(orig: &str, edited: &str) -> Result<String, JsValue> {
    serde_json::to_string(&CompiledLexicon::default_compiled().analyze_change(orig, edited, AlignKind::OneToOne, &[])).map_err(js_err)
}

#[wasm_bindgen]
pub fn export_feedback_md_json(tape_json: &str, decisions_json: &str, notes_json: &str, locale: &str) -> Result<String, JsValue> {
    let (tape, decisions, notes) = parse_round(tape_json, decisions_json, notes_json)?;
    let mut rb = PersonalRulebook::default();
    rb.record_round(&tape, &decisions, &notes);
    Ok(rb.export_next_round_feedback(&tape, &decisions, &notes, Locale::from_str(locale).map_err(js_err)?))
}

#[wasm_bindgen]
pub fn record_round_rulebook_json(
    rulebook_json: &str, tape_json: &str, prev_decisions_json: &str, decisions_json: &str, notes_json: &str,
) -> Result<String, JsValue> {
    let (mut rb, (tape, decisions, notes)) = (parse_rulebook(rulebook_json)?, parse_round(tape_json, decisions_json, notes_json)?);
    let prev = if prev_decisions_json.trim().is_empty() {
        Vec::new()
    } else {
        parse_decisions(prev_decisions_json)?
    };
    rb.record_round_diff(&tape, &prev, &decisions, &notes);
    rb_to_json(&rb)
}

#[wasm_bindgen]
pub fn export_skill_md_from_rulebook_json(rulebook_json: &str, locale: &str) -> Result<String, JsValue> {
    Ok(parse_rulebook(rulebook_json)?.export_skill_md(Locale::from_str(locale).map_err(js_err)?))
}

#[wasm_bindgen]
pub fn parse_skill_md_json(skill_md: &str) -> Result<String, JsValue> {
    rb_to_json(&PersonalRulebook::parse_skill_md(skill_md).map_err(js_err)?)
}

#[wasm_bindgen]
pub fn compile_revision_contract_json(rulebook_json: &str, locale: &str) -> Result<String, JsValue> {
    Ok(parse_rulebook(rulebook_json)?.compile_revision_contract(Locale::from_str(locale).map_err(js_err)?))
}

#[wasm_bindgen]
pub fn pin_boundary_json(rulebook_json: &str, text: &str) -> Result<String, JsValue> {
    let mut rb = parse_rulebook(rulebook_json)?;
    rb.pin_boundary(text, false);
    rb_to_json(&rb)
}

#[wasm_bindgen]
pub fn remove_boundary_json(rulebook_json: &str, id: &str) -> Result<String, JsValue> {
    let mut rb = parse_rulebook(rulebook_json)?;
    rb.remove_boundary(id);
    rb_to_json(&rb)
}

#[wasm_bindgen]
pub fn record_false_positive_json(rulebook_json: &str, tape_json: &str, change_id: usize) -> Result<String, JsValue> {
    let mut rb = parse_rulebook(rulebook_json)?;
    let tape = parse_tape(tape_json)?;
    rb.record_false_positive(&tape, ChangeId(change_id));
    rb_to_json(&rb)
}

#[wasm_bindgen]
pub fn build_sniper_batch_json(tape_json: &str, rulebook_json: &str, locale: &str) -> Result<String, JsValue> {
    let tape = parse_tape(tape_json)?;
    let rb = parse_rulebook(rulebook_json)?;
    let batch = build_sniper_batch(&tape, &rb, Locale::from_str(locale).map_err(js_err)?);
    serde_json::to_string(&batch).map_err(js_err)
}

#[wasm_bindgen]
pub fn apply_sniper_response_json(tape_json: &str, rulebook_json: &str, raw_response: &str) -> Result<String, JsValue> {
    let tape = parse_tape(tape_json)?;
    let rb = parse_rulebook(rulebook_json)?;
    serde_json::to_string(&apply_sniper_response(&tape, &rb, raw_response).map_err(js_err)?).map_err(js_err)
}
