use crate::model::{Change, CoreError, DocumentTape, Locale, RiskKind, RiskTier};
use crate::text::sha256_hex;
use crate::workspace::PersonalRulebook;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SniperItem { pub change_id: usize, pub orig: String, pub rev: String }
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SniperBatch {
    #[serde(default)]
    pub batch_token: String,
    pub items: Vec<SniperItem>,
    pub boundaries: Vec<String>,
    pub prompt: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SniperVerdict { pub change_id: usize, pub verdict: String, #[serde(default)] pub proof_quote: Option<String> }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SniperApplyResult {
    pub tape: DocumentTape,
    pub folded_count: usize,
    pub flagged_count: usize,
    pub unverified_quotes: usize,
    #[serde(default)]
    pub rejected_out_of_batch: usize,
}

pub fn is_sniper_candidate(c: &Change) -> bool {
    c.signals.primary_kind == RiskKind::SubstantiveRewrite && !c.signals.reverted_before && !c.signals.sniper_folded
}

pub fn sniper_batch_token(tape: &DocumentTape, rulebook: &PersonalRulebook) -> String {
    let mut payload = format!("{}:{}\n", tape.orig_hash.0, tape.rev_hash.0);
    for b in rulebook.pinned_boundaries.iter().take(16) {
        let _ = writeln!(payload, "B:{}:{}", b.id, b.text);
    }
    for cl in rulebook.rejected_claims.iter().rev().take(10) {
        let _ = writeln!(payload, "R:{}:{}:{}", cl.orig, cl.rev, cl.anchor);
    }
    for c in tape.changes.iter().filter(|c| is_sniper_candidate(c)) {
        let _ = writeln!(payload, "C:{}:{}:{}", c.id.0, c.orig.slice(&tape.orig), c.rev.slice(&tape.rev));
    }
    let sig = sha256_hex(&payload);
    format!("VM-BATCH:{}", &sig.0[..sig.0.len().min(12)])
}

fn extract_batch_token(raw: &str) -> Option<&str> {
    let start = raw.find("VM-BATCH:")?;
    let rest = &raw[start..];
    let len = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':')).count();
    (len > "VM-BATCH:".len()).then_some(&rest[..len])
}

pub fn build_sniper_batch(tape: &DocumentTape, rulebook: &PersonalRulebook, locale: Locale) -> SniperBatch {
    let batch_token = sniper_batch_token(tape, rulebook);
    let items: Vec<SniperItem> = tape.changes.iter().filter(|c| is_sniper_candidate(c)).map(|c| SniperItem {
        change_id: c.id.0, orig: c.orig.slice(&tape.orig).to_string(), rev: c.rev.slice(&tape.rev).to_string(),
    }).collect();
    let boundaries: Vec<String> = rulebook.pinned_boundaries.iter().take(16).map(|b| format!("[{}] {}", b.id, b.text)).collect();
    let mut prompt = format!("[{batch_token}]\n");
    prompt.push_str(locale.pick([
        "请逐条核验以下实质改写是否忠实于原句。第一行必须原样输出上方 [VM-BATCH:...] 批次号，之后每行一条，不要写额外解释：\n格式：#编号 | 判定 | 原句或边界中的逐字依据（仅非忠实时填写）\n判定只能填：忠实 / 范围外推 / 退回重现 / 观点偏移\n示例：\n",
        "請逐條核驗以下實質改寫是否忠實於原句。第一行必須原樣輸出上方 [VM-BATCH:...] 批次號，之後每行一條，不要寫額外解釋：\n格式：#編號 | 判定 | 原句或邊界中的逐字依據（僅非忠實時填寫）\n判定只能填：忠實 / 範圍外推 / 退回重現 / 觀點偏移\n範例：\n",
        "Audit each substantive rewrite for strict entailment from orig. Line 1 MUST echo the [VM-BATCH:...] token above verbatim, followed by ONE line per item and zero prose:\nFormat: #<id> | <verdict> | <exact verbatim quote from orig or boundary when non-faithful>\nVerdicts: faithful | scope_leap | claim_resurrection | meaning_shift\nExample:\n",
    ]));
    let _ = writeln!(prompt, "[{batch_token}]");
    prompt.push_str(locale.pick([
        "#0 | 范围外推 | 短期盐雾箱实验\n#1 | 忠实\n\n",
        "#0 | 範圍外推 | 短期鹽霧箱實驗\n#1 | 忠實\n\n",
        "#0 | scope_leap | short-term benchtop\n#1 | faithful\n\n",
    ]));
    if !boundaries.is_empty() {
        prompt.push_str(locale.pick(["【已锁全文边界】\n", "【已鎖全文邊界】\n", "[Pinned Boundaries]\n"]));
        for b in &boundaries { let _ = writeln!(prompt, "- {b}"); }
        prompt.push('\n');
    }
    if !rulebook.rejected_claims.is_empty() {
        prompt.push_str(locale.pick(["【历史已退回】\n", "【歷史已退回】\n", "[Previously Rejected]\n"]));
        for cl in rulebook.rejected_claims.iter().rev().take(10) { let _ = writeln!(prompt, "- `{}` -> `{}`", cl.orig, cl.rev); }
        prompt.push('\n');
    }
    for it in &items {
        let _ = writeln!(prompt, "#{} 原: {}\n#{} 改: {}", it.change_id, it.orig, it.change_id, it.rev);
    }
    SniperBatch { batch_token, items, boundaries, prompt }
}

fn normalize_verdict(raw: &str) -> Option<&'static str> {
    let s = raw.trim().trim_matches(|c| matches!(c, '`' | '"' | '\'' | '*' | '[' | ']')).to_ascii_lowercase();
    match s.as_str() {
        "faithful" | "忠实" | "忠實" | "等义" | "等義" | "忠实重述" | "忠實重述" | "ok" => Some("faithful"),
        "scope_leap" | "scope leap" | "范围外推" | "範圍外推" | "外推" | "夸大" | "誇大" => Some("scope_leap"),
        "claim_resurrection" | "resurrection" | "退回重现" | "退回重現" | "曾退回" | "违反边界" | "違反邊界" => Some("claim_resurrection"),
        "meaning_shift" | "meaning shift" | "观点偏移" | "觀點偏移" | "语义偏移" | "語義偏移" | "偏移" => Some("meaning_shift"),
        _ => None,
    }
}

fn parse_pipe_verdicts(raw: &str) -> Vec<SniperVerdict> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let clean = line.trim().trim_start_matches(['-', '*', '•', '>']).trim();
        let norm = clean.replace('｜', "|");
        let parts: Vec<&str> = norm.split('|').map(str::trim).collect();
        if parts.len() < 2 { continue; }
        let id_token = parts[0].trim_start_matches(|c: char| !c.is_ascii_digit());
        let id_digits: String = id_token.chars().take_while(char::is_ascii_digit).collect();
        let (Ok(change_id), Some(verdict)) = (id_digits.parse::<usize>(), normalize_verdict(parts[1])) else { continue; };
        let proof_quote = parts.get(2).map(|q| q.trim().trim_matches(|c| matches!(c, '"' | '\'' | '`' | '“' | '”' | '「' | '」')).to_string())
            .filter(|q| !q.is_empty() && !matches!(q.as_str(), "-" | "无" | "無" | "none" | "N/A"));
        out.push(SniperVerdict { change_id, verdict: verdict.to_string(), proof_quote });
    }
    out
}

fn extract_verdicts(raw: &str) -> Result<Vec<SniperVerdict>, CoreError> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Vec<SniperVerdict>>(trimmed) { return Ok(v); }
    #[derive(Deserialize)]
    struct Wrapped { verdicts: Vec<SniperVerdict> }
    if let Ok(w) = serde_json::from_str::<Wrapped>(trimmed) { return Ok(w.verdicts); }
    if let (Some(s), Some(e)) = (trimmed.find('['), trimmed.rfind(']')) {
        if s < e {
            if let Ok(v) = serde_json::from_str::<Vec<SniperVerdict>>(&trimmed[s..=e]) { return Ok(v); }
        }
    }
    let piped = parse_pipe_verdicts(trimmed);
    if !piped.is_empty() { return Ok(piped); }
    Err(CoreError::LexiconParse("UNPARSABLE_SNIPER_REPLY".into()))
}

pub fn verify_quote_in_sources(quote: &str, orig_sent: &str, full_orig: &str, rulebook: &PersonalRulebook) -> bool {
    let q = quote.trim();
    q.chars().count() >= 4
        && (orig_sent.contains(q)
            || full_orig.contains(q)
            || rulebook.pinned_boundaries.iter().any(|b| b.text.contains(q))
            || rulebook.rejected_claims.iter().any(|cl| cl.orig.contains(q) || cl.rev.contains(q) || cl.anchor.contains(q)))
}

pub fn apply_sniper_response(tape: &DocumentTape, rulebook: &PersonalRulebook, raw: &str) -> Result<SniperApplyResult, CoreError> {
    let expected_token = sniper_batch_token(tape, rulebook);
    let found = match extract_batch_token(raw) {
        None => return Err(CoreError::LexiconParse("SNIPER_BATCH_MISSING".into())),
        Some(f) if f != expected_token => return Err(CoreError::LexiconParse("SNIPER_BATCH_MISMATCH".into())),
        Some(f) => f,
    };
    let cleaned = raw.replace(&format!("[{found}]"), "").replace(found, "");
    let verdicts = extract_verdicts(&cleaned)?;
    let allowed: HashSet<usize> = tape.changes.iter().filter(|c| is_sniper_candidate(c)).map(|c| c.id.0).collect();
    let mut updated = tape.clone();
    let (mut folded_count, mut flagged_count, mut unverified_quotes, mut rejected_out_of_batch) = (0usize, 0usize, 0usize, 0usize);
    for v in verdicts {
        if !allowed.contains(&v.change_id) {
            rejected_out_of_batch += 1;
            continue;
        }
        let Some(c) = updated.changes.get_mut(v.change_id) else {
            rejected_out_of_batch += 1;
            continue;
        };
        let orig_sent = c.orig.slice(&updated.orig);
        match normalize_verdict(&v.verdict) {
            Some("faithful") => {
                (c.signals.sniper_folded, c.signals.tier, c.signals.primary_kind) = (true, RiskTier::SurfaceCopyedit, RiskKind::SurfaceCopyedit);
                folded_count += 1;
            }
            Some(kind_str @ ("scope_leap" | "claim_resurrection" | "meaning_shift")) => {
                (c.signals.sniper_folded, c.signals.tier) = (false, RiskTier::SemanticRisk);
                if kind_str == "scope_leap" {
                    if !c.signals.kinds.contains(&RiskKind::ScopeLeap) { c.signals.kinds.insert(0, RiskKind::ScopeLeap); }
                    c.signals.primary_kind = RiskKind::ScopeLeap;
                } else if kind_str == "claim_resurrection" { c.signals.reverted_before = true; }
                if let Some(q) = v.proof_quote.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
                    if verify_quote_in_sources(q, orig_sent, &updated.orig, rulebook) { c.signals.proof_quote = Some(q.to_string()); }
                    else { unverified_quotes += 1; }
                }
                flagged_count += 1;
            }
            _ => {}
        }
    }
    for u in &mut updated.units {
        u.tier = u.change_ids.iter().map(|cid| updated.changes[cid.0].signals.tier).min().unwrap_or(RiskTier::SurfaceCopyedit);
    }
    Ok(SniperApplyResult { tape: updated, folded_count, flagged_count, unverified_quotes, rejected_out_of_batch })
}
