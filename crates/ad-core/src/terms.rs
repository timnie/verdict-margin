use crate::model::{ChangeId, DocumentTape};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinedTerm {
    pub full_name: String,
    pub abbr: String,
    pub defined_at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermReminder {
    pub change_id: ChangeId,
    pub full_name: String,
    pub abbr: String,
    pub missing_in_rev: String,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF)
}

fn is_ascii_abbr(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 2 || chars.len() > 14 {
        return false;
    }
    if !chars[0].is_ascii_alphabetic() {
        return false;
    }
    if chars.iter().any(|&c| c.is_whitespace() || matches!(c, '=' | '<' | '>' | ',' | ';' | ':')) {
        return false;
    }
    let upper = chars.iter().filter(|c| c.is_ascii_uppercase()).count();
    let has_digit_or_sym = chars.iter().any(|c| c.is_ascii_digit() || matches!(c, '-' | '_' | 'α' | 'β' | 'γ'));
    upper >= 2 || (upper >= 1 && has_digit_or_sym)
}

fn strip_prefix_label(inner: &str) -> Option<&str> {
    for p in ["以下简称", "以下簡稱", "简称", "簡稱", "缩写", "縮寫", "abbr.", "abbr:"] {
        if let Some(rest) = inner.strip_prefix(p) {
            let trimmed = rest.trim().trim_matches(|c| matches!(c, '“' | '”' | '「' | '」' | '"' | '\'' | '：' | ':'));
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn extract_preceding_full_name(prefix: &str, ascii_abbr: bool) -> String {
    let trimmed = prefix.trim_end();
    if trimmed.is_empty() {
        return String::new();
    }
    if ascii_abbr {
        // Check if immediately preceded by English words (e.g. "Difference-in-Differences")
        let last_ch = trimmed.chars().last().unwrap_or(' ');
        if last_ch.is_ascii_alphabetic() {
            let start = trimmed
                .rfind(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, ' ' | '-' | '/'))
                .map_or(0, |i| i + 1);
            let chunk = trimmed[start..].trim();
            let words: Vec<&str> = chunk.split_whitespace().collect();
            let take = words.len().min(5);
            let tail: Vec<&str> = words[words.len() - take..].to_vec();
            // Strip leading lowercase stop words ("the", "a", "of", "in", "by", "using", "for")
            let mut idx = 0;
            while idx < tail.len()
                && matches!(
                    tail[idx].to_ascii_lowercase().as_str(),
                    "the" | "a" | "an" | "of" | "in" | "by" | "using" | "for" | "with" | "to" | "and"
                )
            {
                idx += 1;
            }
            return tail[idx..].join(" ");
        }
    }
    // CJK full name immediately before '(' / '（'
    let start = trimmed
        .rfind(|c: char| {
            matches!(
                c,
                '。' | '，' | '、' | '；' | '：' | '！' | '？' | '\n' | '.' | ',' | ';' | ':' | '（' | '）' | '(' | ')' | '“' | '”' | '「' | '」'
            )
        })
        .map_or(0, |i| i + trimmed[i..].chars().next().map_or(1, char::len_utf8));
    let raw = trimmed[start..].trim();
    // Trim common Chinese intro verbs ("采用", "利用", "基于", "通过", "针对", "提出", "建立", "构建", "名为", "称为")
    let mut candidate = raw;
    for verb in [
        "本研究采用", "本文采用", "我们采用", "采用", "利用", "基于", "通过", "针对", "提出", "建立", "构建", "测定", "分析", "使用", "引入", "称为", "名为", "即",
    ] {
        if let Some(pos) = candidate.rfind(verb) {
            let after = &candidate[pos + verb.len()..];
            if after.chars().count() >= 2 {
                candidate = after;
                break;
            }
        }
    }
    let count = candidate.chars().count();
    if (2..=16).contains(&count) {
        candidate.to_string()
    } else {
        String::new()
    }
}

/// Extract explicitly defined terms/abbreviations from original manuscript text.
/// Zero external dictionaries; relies strictly on intra-document definition syntax.
pub fn extract_defined_terms(orig: &str) -> Vec<DefinedTerm> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let chars: Vec<(usize, char)> = orig.char_indices().collect();

    for i in 0..chars.len() {
        let (open_byte, open_ch) = chars[i];
        let close_ch = match open_ch {
            '（' => '）',
            '(' => ')',
            _ => continue,
        };
        let mut close_byte = None;
        for &(b, c) in &chars[i + 1..chars.len().min(i + 40)] {
            if c == close_ch {
                close_byte = Some(b);
                break;
            }
            if c == '\n' || c == open_ch {
                break;
            }
        }
        let Some(cb) = close_byte else { continue };
        let inner = orig[open_byte + open_ch.len_utf8()..cb].trim();
        if inner.is_empty() {
            continue;
        }
        let (abbr, is_ascii) = if let Some(explicit) = strip_prefix_label(inner) {
            let ccount = explicit.chars().count();
            if !(2..=12).contains(&ccount) {
                continue;
            }
            (explicit.to_string(), is_ascii_abbr(explicit))
        } else if is_ascii_abbr(inner) {
            (inner.to_string(), true)
        } else {
            continue;
        };
        let full_name = extract_preceding_full_name(&orig[..open_byte], is_ascii);
        if full_name.is_empty() && !is_ascii {
            continue;
        }
        let key = format!("{}|{}", abbr.to_ascii_lowercase(), full_name);
        if seen.insert(key) {
            out.push(DefinedTerm { full_name, abbr, defined_at: open_byte });
        }
    }

    // Explicit inline short-form definitions outside parentheses: 简称“XXX” / 以下简称“XXX”
    for marker in ["以下简称“", "以下簡稱「", "简称“", "簡稱「"] {
        let close_quote = if marker.ends_with('“') { '”' } else { '」' };
        let mut offset = 0;
        while let Some(pos) = orig[offset..].find(marker) {
            let abs = offset + pos;
            let start = abs + marker.len();
            if let Some(end_rel) = orig[start..].find(close_quote) {
                let term = orig[start..start + end_rel].trim();
                let count = term.chars().count();
                if (2..=10).contains(&count) && term.chars().any(|c| is_cjk(c) || c.is_ascii_alphanumeric()) {
                    let full_name = extract_preceding_full_name(&orig[..abs], false);
                    let key = format!("{}|{}", term.to_ascii_lowercase(), full_name);
                    if seen.insert(key) {
                        out.push(DefinedTerm { full_name, abbr: term.to_string(), defined_at: abs });
                    }
                }
                offset = start + end_rel + close_quote.len_utf8();
            } else {
                break;
            }
        }
    }

    out
}

fn contains_term(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    if !needle.is_ascii() {
        return haystack.contains(needle);
    }
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let end = pos + needle.len();
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Attach definition and usage evidence before review groups are formed.
pub(crate) fn annotate_changes(orig: &str, rev: &str, changes: &mut [crate::Change]) {
    use crate::facts::{Fact,FactKind};
    use crate::RiskKind;
    let terms = extract_defined_terms(orig);
    if terms.is_empty() {return;}
    let revised = extract_defined_terms(rev);
    for c in changes.iter_mut().filter(|c| !c.in_toc && c.orig.start<c.orig.end) {
        let a=c.orig.slice(orig);
        let b=c.rev.slice(rev);
        for term in &terms {
            if c.orig.end<=term.defined_at {continue;}
            let name=&term.full_name;
            let abbr=&term.abbr;
            let definition=c.orig.start<=term.defined_at;
            // Only suppress artifacts of an exact alias replacement. A changed,
            // ambiguous or later definition cannot vouch for this occurrence.
            let signal=&mut c.signals;
            if !definition && matches!(&signal.deltas[..], [d] if
                (d.orig_text==*abbr && d.rev_text==*name || d.orig_text==*name && d.rev_text==*abbr))
                && terms.iter().filter(|t| t.abbr==*abbr).count()==1
                && revised.iter().filter(|t| t.abbr==*abbr).count()==1
                && revised.iter().any(|t| t.defined_at<c.rev.start && t.abbr==*abbr && t.full_name==*name)
                && contains_term(a,abbr) != contains_term(b,abbr)
            {
                signal.entities_changed.retain(|e| e!=abbr && e!=name);
                signal.certainty_added.retain(|e| !name.contains(e.as_str()));
                signal.kinds.retain(|k| match k {
                    RiskKind::EntityChanged => !signal.entities_changed.is_empty(),
                    RiskKind::CertaintyAdded => !signal.certainty_added.is_empty(),
                    _ => true,
                });
                if signal.kinds.is_empty() { signal.kinds.push(RiskKind::SurfaceCopyedit); }
                signal.primary_kind=signal.kinds[0];
                signal.tier=signal.primary_kind.tier();
                continue;
            }
            let evidence=if definition {
                if revised.iter().any(|r| r.abbr==*abbr && r.full_name==*name && (c.rev.start..c.rev.end).contains(&r.defined_at)) {continue;}
                FactKind::Definition
            } else {
                if !(contains_term(a,abbr)||contains_term(a,name)) || contains_term(b,abbr)||contains_term(b,name) {continue;}
                FactKind::TermUse
            };
            signal.facts.push(Fact::new(evidence,&format!("{name}（{abbr}）"),b));
            signal.kinds.retain(|k| !matches!(k,RiskKind::SurfaceCopyedit|RiskKind::RelationChanged));
            signal.kinds.insert(0,RiskKind::RelationChanged);
            signal.primary_kind=RiskKind::RelationChanged;
            signal.tier=signal.primary_kind.tier();
        }
    }
}

/// Read-only helper: flag changes where an explicitly defined original term/abbreviation
/// disappears in the revision without being replaced by its paired full name or abbreviation.
/// Never auto-decides; returns verifiable reminders only.
pub fn detect_term_conservation_reminders(tape: &DocumentTape) -> Vec<TermReminder> {
    let defined = extract_defined_terms(&tape.orig);
    if defined.is_empty() {
        return Vec::new();
    }
    let mut reminders = Vec::new();
    for c in &tape.changes {
        let orig_s = c.orig.slice(&tape.orig);
        let rev_s = c.rev.slice(&tape.rev);
        if orig_s.trim().is_empty() || rev_s.trim().is_empty() {
            continue;
        }
        for term in &defined {
            let orig_has_abbr = contains_term(orig_s, &term.abbr);
            let orig_has_full = !term.full_name.is_empty() && contains_term(orig_s, &term.full_name);
            if !orig_has_abbr && !orig_has_full {
                continue;
            }
            let rev_has_abbr = contains_term(rev_s, &term.abbr);
            let rev_has_full = !term.full_name.is_empty() && contains_term(rev_s, &term.full_name);
            if !rev_has_abbr && !rev_has_full {
                reminders.push(TermReminder {
                    change_id: c.id,
                    full_name: term.full_name.clone(),
                    abbr: term.abbr.clone(),
                    missing_in_rev: if orig_has_abbr { term.abbr.clone() } else { term.full_name.clone() },
                });
            }
        }
    }
    reminders
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_tape, RiskTier};
    use std::time::Instant;

    #[test]
    fn benchmark_term_conservation_prototype_vs_baseline() {
        // 8 positive cases (defined term/abbr silently replaced or dropped in rev)
        // 8 negative cases (preserved, valid abbr<->full_name swap, or non-term parenthetical)
        let cases: Vec<(&str, bool, &str, &str)> = vec![
            // --- Positives (expect reminder) ---
            (
                "P1_cjk_abbr_replaced",
                true,
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果表明DID估计值保持稳健。",
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果表明常规回归估计值保持稳健。",
            ),
            (
                "P2_bio_code_generalized",
                true,
                "实验测定了转化生长因子（TGF-β1）的表达水平。\n\n干预后TGF-β1浓度出现回落。",
                "实验测定了转化生长因子（TGF-β1）的表达水平。\n\n干预后生长因子浓度出现回落。",
            ),
            (
                "P3_en_acronym_dropped",
                true,
                "We ran a Randomized Controlled Trial (RCT) across clinics.\n\nThe RCT protocol prevented selection bias.",
                "We ran a Randomized Controlled Trial (RCT) across clinics.\n\nThe clinical study protocol prevented selection bias.",
            ),
            (
                "P4_cjk_shortform_quoted",
                true,
                "国家推行义务教育阶段减负政策，以下简称“双减”。\n\n调研重点关注“双减”在县域学校的落实。",
                "国家推行义务教育阶段减负政策，以下简称“双减”。\n\n调研重点关注减负举措在县域学校的落实。",
            ),
            (
                "P5_cjk_paren_jiancheng",
                true,
                "本文分析城乡居民基本医疗保险（简称城乡医保）的筹资结构。\n\n数据显示城乡医保报销比例较为平稳。",
                "本文分析城乡居民基本医疗保险（简称城乡医保）的筹资结构。\n\n数据显示基本保险报销比例较为平稳。",
            ),
            (
                "P6_full_name_replaced_without_abbr",
                true,
                "系统引入零信任架构（ZTA）管控内网访问。\n\n部署零信任架构提升了横向移动拦截能力。",
                "系统引入零信任架构（ZTA）管控内网访问。\n\n部署边界防火墙提升了横向移动拦截能力。",
            ),
            (
                "P7_case_mangled_acronym",
                true,
                "模型使用多模态大语言模型（MLLM）提取特征。\n\n微调后的MLLM在长文档上表现稳定。",
                "模型使用多模态大语言模型（MLLM）提取特征。\n\n微调后的通用模型在长文档上表现稳定。",
            ),
            (
                "P8_finance_term_swapped",
                true,
                "报告核算了净息差（NIM）的季度波动。\n\n中小银行NIM承压较为集中。",
                "报告核算了净息差（NIM）的季度波动。\n\n中小银行利润率承压较为集中。",
            ),
            // --- Negatives (expect NO reminder) ---
            (
                "N1_valid_abbr_to_full_swap",
                false,
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果表明DID估计值保持稳健。",
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果表明双重差分模型估计值保持稳健。",
            ),
            (
                "N2_valid_full_to_abbr_swap",
                false,
                "系统引入零信任架构（ZTA）管控内网访问。\n\n部署零信任架构提升了横向移动拦截能力。",
                "系统引入零信任架构（ZTA）管控内网访问。\n\n部署ZTA提升了横向移动拦截能力。",
            ),
            (
                "N3_term_preserved_polish",
                false,
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果表明DID估计值保持稳健。",
                "本文采用双重差分模型（DID）评估政策效应。\n\n结果显示DID估计值较为稳健。",
            ),
            (
                "N4_year_parenthetical_not_term",
                false,
                "此前研究（2023）梳理了样本分布。\n\n该文在2023年补充了田野记录。",
                "此前研究（2023）梳理了样本分布。\n\n该文随后补充了田野记录。",
            ),
            (
                "N5_stat_parenthetical_not_term",
                false,
                "试验纳入患者（n=120）进行随访。\n\n随访期间记录了常规体征。",
                "试验纳入患者（n=120）进行随访。\n\n随访期间整理了常规体征。",
            ),
            (
                "N6_ascii_word_boundary_no_substring_fp",
                false,
                "本文分析人工智能（AI）辅助诊断流程。\n\nThe panel said the workflow remained clear.",
                "本文分析人工智能（AI）辅助诊断流程。\n\nThe panel noted the workflow remained clear.",
            ),
            (
                "N7_chinese_note_parenthetical_not_term",
                false,
                "问卷回收情况（见表一）汇总如下。\n\n整体作答质量符合预期。",
                "问卷回收情况（见表一）汇总如下。\n\n整体填答质量符合预期。",
            ),
            (
                "N8_en_term_preserved",
                false,
                "We ran a Randomized Controlled Trial (RCT) across clinics.\n\nThe RCT protocol prevented selection bias.",
                "We ran a Randomized Controlled Trial (RCT) across clinics.\n\nThe RCT design prevented selection bias.",
            ),
        ];

        let mut base_tp = 0usize;
        let mut base_fp = 0usize;
        let mut proto_tp = 0usize;
        let mut proto_fn = 0usize;
        let mut proto_fp = 0usize;
        let mut newly_caught = 0usize;

        let t0 = Instant::now();
        for (name, expect_pos, orig, rev) in &cases {
            let tape = build_tape(orig, rev);
            let production = tape.changes.iter().any(|c| {
                c.signals.facts.iter().any(|f| matches!(f.kind, crate::facts::FactKind::Definition | crate::facts::FactKind::TermUse))
                && c.signals.adoption == Some(crate::Adoption::Review)
            });
            assert_eq!(production, *expect_pos, "term evidence in production tape for {name}");
            let base_flagged = tape.changes.iter().any(|c| c.signals.tier == RiskTier::SemanticRisk);
            let reminders = detect_term_conservation_reminders(&tape);
            let proto_flagged = !reminders.is_empty();

            if *expect_pos {
                if base_flagged { base_tp += 1; }
                if proto_flagged {
                    proto_tp += 1;
                    if !base_flagged { newly_caught += 1; }
                } else {
                    proto_fn += 1;
                }
            } else {
                if base_flagged { base_fp += 1; }
                if proto_flagged { proto_fp += 1; }
            }
            assert_eq!(
                proto_flagged, *expect_pos,
                "case {name}: expected reminder={expect_pos}, got reminders={reminders:?}"
            );
        }
        let elapsed_us = t0.elapsed().as_micros();

        // Also time pure reminder pass on 50k synthetic text
        let big_orig = format!(
            "本文采用双重差分模型（DID）评估政策效应。\n\n{}",
            "结果表明DID估计值保持稳健。".repeat(2500)
        );
        let big_rev = format!(
            "本文采用双重差分模型（DID）评估政策效应。\n\n{}",
            "结果表明常规回归估计值保持稳健。".repeat(2500)
        );
        let big_tape = build_tape(&big_orig, &big_rev);
        let t_pass = Instant::now();
        let big_rem = detect_term_conservation_reminders(&big_tape);
        let pass_us = t_pass.elapsed().as_micros();
        assert!(!big_rem.is_empty());

        eprintln!(
            "[TERM_PROTO_BENCH] cases=16 (8 pos / 8 neg) | baseline(SemanticRisk): TP={base_tp}/8 FP={base_fp}/8 | prototype: TP={proto_tp}/8 FN={proto_fn}/8 FP={proto_fp}/8 newly_caught_over_baseline={newly_caught} | 16-case total={elapsed_us}us | 50k-char pass={pass_us}us"
        );
    }
}
