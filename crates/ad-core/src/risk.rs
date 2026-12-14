use crate::align::{par_map, sorted_intersection_len};
use crate::model::{
    AlignKind, AtomicDelta, Change, CoreError, DeltaKind, RelocationHit, RiskKind, RuleSignal,
    Sentence,
};
use aho_corasick::{AhoCorasick, AhoCorasickBuilder, AhoCorasickKind, MatchKind};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const DEFAULT_LEXICON_TOML: &str = include_str!("../resources/lexicon.toml");
const SUBSTANTIAL_DELETE_CHARS: usize = 6;
const RELOCATION_MIN_CHARS: usize = 8;
const RELOCATION_MIN_SIMILARITY: f64 = 0.55;
const ATOMIC_DP_LIMIT: usize = 16_384;

const NEG_CN_IGNORE: &str = "不可否认 不容否认 不难看出 不仅 不但 不过 无论 不管 不论 不断 不同 不尽 无比 无疑 毫无疑问 毋庸置疑 不可否認 不容否認 不難看出 不僅 不過 無論 不論 不斷 不盡 無比 無疑 毫無疑問";
const NEG_CN_ACTIVE: &str = "并非 绝非 没有 无法 未能 不能 不会 不可 不再 尚未 並非 絕非 沒有 無法 不會 不 未 无 無 非";
const NEG_EN_ACTIVE: &[&str] = &[
    "not", "never", "no", "none", "neither", "nor", "without", "cannot",
    "can't", "don't", "doesn't", "didn't", "won't", "isn't", "aren't", "wasn't", "weren't",
    "unlikely",
];
const CN_SUFFIX_MULTI: &str = "委员会 研究院 研究所 科学院 基金会 出版社 电视台 检察院 自治区 直辖市 大学 学院 医院 公司 集团 银行 协会 学会 政府 法院 中学 小学";
const CN_SUFFIX_SINGLE: &str = "市 省 县 区 局 院";
const GENERIC_NON_ENTITIES: &[&str] = &[
    "地区", "社区", "城区", "山区", "园区", "景区", "市区", "郊区", "盲区", "误区",
    "区县", "县区", "市县", "省市", "布局", "全局", "大局", "格局", "结局", "终局",
    "僵局", "残局", "破局", "变局", "出局", "入局", "当局", "书院", "庭院", "大院",
    "小院", "后院", "前院", "住院", "出院", "入院", "省份", "省会", "节省", "反省",
    "自省", "上市", "入市", "退市", "闹市", "夜市", "早市", "股市", "楼市", "车市",
    "汇市", "债市", "牛市", "熊市", "全市", "全省", "全县", "全区",
];
const CN_UNITS: &[&str] = &[
    "个小时", "小时", "分钟", "个人", "个月", "年", "月", "日", "天", "轮",
    "所", "个", "人", "名", "项", "篇", "次", "组", "例", "倍", "秒", "米", "克", "岁",
];
const ARABIC_UNITS: &str = "%％‰倍年月日个人名项篇次所万亿";
const SINGLE_SUFFIX_BLOCK_NEXT: &str = "面部限会份长士系校域内外际家民场间别分位势观度感性化率量值数格省市县区";
const ENTITY_STOP_CHARS: &str = "的了与和及或在为由从向将把被至于仅并更也都已未不无非很较最该本各全其这那某多他它我你有是着过到中内外上下前后里";
const EN_FUNC_WORDS: &[&str] = &[
    "a", "an", "the", "in", "on", "at", "to", "of", "for", "by", "with", "from", "as",
    "is", "are", "was", "were", "be", "been", "being", "that", "this", "these", "those",
    "they", "them", "their", "it", "its", "and", "or", "but", "before", "after", "into",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexCat { Qualifiers, Certainty, Correlation, Causal, Connective, Defensive, Slop, Attribution, Ignore }

#[derive(Deserialize)]
struct RawMatching { max_gap: usize, gap_stop: String }
#[derive(Deserialize)]
struct RawWords { words: Vec<String> }
#[derive(Deserialize)]
struct RawLexicon {
    matching: RawMatching,
    qualifiers: RawWords, certainty: RawWords, correlation: RawWords, causal: RawWords,
    connective: RawWords, defensive: RawWords, slop: RawWords, attribution: RawWords, ignore: RawWords,
}

pub type TextSpanHit = (usize, usize, String);

pub struct CompiledLexicon {
    ac_cjk: AhoCorasick, ac_cjk_meta: Vec<(LexCat, String)>,
    ac_ascii: OnceLock<AhoCorasick>, ac_ascii_meta: Vec<(LexCat, String)>,
    templates: Vec<(LexCat, String, Vec<String>)>, template_first_ac: AhoCorasick,
    max_gap: usize, gap_stop: Vec<char>,
    neg_cn_ac: AhoCorasick, neg_ignore_len: usize,
    entity_cn_suffix_ac: AhoCorasick, cn_multi_len: usize,
}

fn build_ac<I: IntoIterator<Item = P>, P: AsRef<[u8]>>(patterns: I, kind: MatchKind) -> Result<AhoCorasick, CoreError> {
    AhoCorasickBuilder::new().kind(Some(AhoCorasickKind::ContiguousNFA)).match_kind(kind).build(patterns)
        .map_err(|e| CoreError::LexiconParse(e.to_string()))
}

fn is_ascii_word_byte(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }

fn is_valid_match_boundary(text: &str, s: usize, e: usize, term: &str) -> bool {
    let (tb, bytes) = (term.as_bytes(), text.as_bytes());
    let left_ok = tb.first().is_none_or(|&b| !is_ascii_word_byte(b)) || s == 0 || !is_ascii_word_byte(bytes[s - 1]);
    let right_ok = tb.last().is_none_or(|&b| !is_ascii_word_byte(b)) || e == bytes.len() || !is_ascii_word_byte(bytes[e]);
    left_ok && right_ok
}

pub(crate) fn count_term_matches(text: &str, term: &str) -> usize {
    if term.is_empty() || text.len() < term.len() { return 0; }
    if !term.is_ascii() { return text.matches(term).count(); }
    let (tb, bytes, mut i, mut count) = (term.as_bytes(), text.as_bytes(), 0, 0);
    while i + tb.len() <= bytes.len() {
        if bytes[i..i + tb.len()].eq_ignore_ascii_case(tb) && is_valid_match_boundary(text, i, i + tb.len(), term) {
            (count, i) = (count + 1, i + tb.len());
        } else { i += 1; }
    }
    count
}

impl CompiledLexicon {
    pub fn default_compiled() -> &'static CompiledLexicon {
        static INSTANCE: OnceLock<CompiledLexicon> = OnceLock::new();
        INSTANCE.get_or_init(|| Self::from_toml(DEFAULT_LEXICON_TOML).expect("valid embedded lexicon"))
    }

    pub fn from_toml(src: &str) -> Result<Self, CoreError> {
        let raw: RawLexicon = toml::from_str(src).map_err(|e| CoreError::LexiconParse(e.to_string()))?;
        let (mut ac_cjk_meta, mut ac_ascii_meta, mut templates) = (Vec::new(), Vec::new(), Vec::new());
        for (cat, words) in [
            (LexCat::Qualifiers, raw.qualifiers.words), (LexCat::Certainty, raw.certainty.words), (LexCat::Correlation, raw.correlation.words),
            (LexCat::Causal, raw.causal.words), (LexCat::Connective, raw.connective.words), (LexCat::Defensive, raw.defensive.words),
            (LexCat::Slop, raw.slop.words), (LexCat::Attribution, raw.attribution.words), (LexCat::Ignore, raw.ignore.words),
        ] {
            for w in words {
                if w.contains('…') {
                    let parts: Vec<String> = w.split('…').map(str::to_ascii_lowercase).collect();
                    templates.push((cat, w, parts));
                } else if w.is_ascii() { ac_ascii_meta.push((cat, w.to_ascii_lowercase())); }
                else { ac_cjk_meta.push((cat, w)); }
            }
        }
        Ok(Self {
            ac_cjk: build_ac(ac_cjk_meta.iter().map(|(_, w)| w.as_str()), MatchKind::LeftmostLongest)?,
            ac_cjk_meta, ac_ascii: OnceLock::new(), ac_ascii_meta,
            template_first_ac: build_ac(templates.iter().map(|t| t.2[0].as_str()), MatchKind::Standard)?,
            templates, max_gap: raw.matching.max_gap, gap_stop: raw.matching.gap_stop.chars().collect(),
            neg_cn_ac: build_ac(NEG_CN_IGNORE.split(' ').chain(NEG_CN_ACTIVE.split(' ')), MatchKind::LeftmostLongest)?,
            neg_ignore_len: NEG_CN_IGNORE.split(' ').count(),
            entity_cn_suffix_ac: build_ac(CN_SUFFIX_MULTI.split(' ').chain(CN_SUFFIX_SINGLE.split(' ')), MatchKind::LeftmostLongest)?,
            cn_multi_len: CN_SUFFIX_MULTI.split(' ').count(),
        })
    }

    fn ascii_ac(&self) -> &AhoCorasick {
        self.ac_ascii.get_or_init(|| build_ac(self.ac_ascii_meta.iter().map(|(_, w)| w.as_str()), MatchKind::LeftmostLongest).expect("valid ascii lexicon"))
    }

    fn scan_hit_spans(&self, text: &str) -> Vec<(usize, usize, LexCat, &str)> {
        if text.is_empty() { return Vec::new(); }
        let mut cands = Vec::new();
        let mut sorted_disjoint = true;
        if !text.is_ascii() {
            cands.extend(self.ac_cjk.find_iter(text).map(|m| {
                let (cat, ref term) = self.ac_cjk_meta[m.pattern().as_usize()];
                (m.start(), m.end(), cat, term.as_str())
            }));
        }
        let has_ascii_alpha = text.bytes().any(|b| b.is_ascii_alphabetic());
        let scan_text: Cow<'_, str> = if has_ascii_alpha && text.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(text.to_ascii_lowercase())
        } else { Cow::Borrowed(text) };
        if has_ascii_alpha && !self.ac_ascii_meta.is_empty() {
            let (ac, mut pos, before) = (self.ascii_ac(), 0, cands.len());
            while let Some(m) = ac.find(&scan_text[pos..]) {
                let (s, e) = (pos + m.start(), pos + m.end());
                let (cat, ref term) = self.ac_ascii_meta[m.pattern().as_usize()];
                if is_valid_match_boundary(&scan_text, s, e, term) { cands.push((s, e, cat, term.as_str())); pos = e; }
                else { pos = next_pos(&scan_text, s); }
            }
            if before > 0 && cands.len() > before { sorted_disjoint = false; }
        }
        for tm in self.template_first_ac.find_overlapping_iter(scan_text.as_ref()) {
            let (cat, ref term, ref parts) = self.templates[tm.pattern().as_usize()];
            if !is_valid_match_boundary(&scan_text, tm.start(), tm.end(), &parts[0]) { continue; }
            let (mut cur, mut ok) = (tm.end(), true);
            for p in &parts[1..] {
                let (rest, mut best) = (&scan_text[cur..], None);
                for (gap, (rb, ch)) in rest.char_indices().enumerate() {
                    if rest[rb..].starts_with(p.as_str()) && is_valid_match_boundary(&scan_text, cur + rb, cur + rb + p.len(), p) {
                        best = Some(cur + rb + p.len());
                    }
                    if gap >= self.max_gap || self.gap_stop.contains(&ch) { break; }
                }
                match best { Some(b) => cur = b, None => { ok = false; break; } }
            }
            if ok {
                if !cands.is_empty() { sorted_disjoint = false; }
                cands.push((tm.start(), cur, cat, term.as_str()));
            }
        }
        if sorted_disjoint {
            cands.retain(|h| h.2 != LexCat::Ignore);
            return cands;
        }
        cands.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        let (mut out, mut cursor) = (Vec::with_capacity(cands.len()), 0);
        for (s, e, cat, term) in cands {
            if s >= cursor {
                cursor = e;
                if cat != LexCat::Ignore { out.push((s, e, cat, term)); }
            }
        }
        out
    }

    pub fn scan_lexicon_spans(&self, text: &str) -> Vec<TextSpanHit> {
        self.scan_hit_spans(text).into_iter().map(|(s, e, _, t)| (s, e, t.to_string())).collect()
    }

    pub fn extract_citations_and_numbers(&self, text: &str) -> (Vec<TextSpanHit>, Vec<TextSpanHit>) {
        if text.is_empty() { return (Vec::new(), Vec::new()); }
        let cits = scan_citations_borrowed(text);
        let nums = scan_numbers_borrowed(text, &cits);
        (
            cits.into_iter().map(|(s, e, t)| (s, e, t.to_string())).collect(),
            nums.into_iter().map(|(s, e, t)| (s, e, t.into_owned())).collect(),
        )
    }

    fn count_negations(&self, text: &str) -> usize {
        let cn = if text.is_ascii() { 0 } else {
            self.neg_cn_ac.find_iter(text).filter(|m| m.pattern().as_usize() >= self.neg_ignore_len).count()
        };
        if !text.bytes().any(|b| b.is_ascii_alphabetic()) { return cn; }
        let en = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '\'' | '\u{2019}')))
            .map(|w| w.trim_matches(|c| matches!(c, '\'' | '\u{2019}')))
            .filter(|w| !w.is_empty() && if w.contains('\u{2019}') {
                let norm = w.replace('\u{2019}', "'");
                NEG_EN_ACTIVE.iter().any(|k| norm.eq_ignore_ascii_case(k))
            } else { NEG_EN_ACTIVE.iter().any(|k| w.eq_ignore_ascii_case(k)) })
            .count();
        cn + en
    }

    fn find_entities<'a>(&self, text: &'a str) -> Vec<&'a str> {
        if text.is_empty() { return Vec::new(); }
        let mut out = Vec::new();
        let is_ascii = text.is_ascii();
        if !is_ascii {
            let mut i = 0;
            while let Some(rel) = text[i..].find(['「', '『', '“', '《']) {
                let open = text[i + rel..].chars().next().unwrap();
                let close = match open { '「' => '」', '『' => '』', '“' => '”', _ => '》' };
                let inner = i + rel + open.len_utf8();
                if let Some(r) = text[inner..].find(['「', '」', '『', '』', '“', '”', '《', '》', '\n']).filter(|&r| text[inner + r..].starts_with(close)) {
                    let trimmed = text[inner..inner + r].trim();
                    if (2..=30).contains(&trimmed.chars().count()) { out.push(trimmed); }
                    i = inner + r + close.len_utf8();
                } else {
                    i = inner;
                }
            }
        }
        if text.bytes().any(|b| b.is_ascii_uppercase()) {
            let take_word = |pos| take_while(text, pos, |c| c.is_ascii_alphanumeric() || c == '_');
            let is_title = |w: &str| {
                let b = w.as_bytes();
                b.len() >= 2 && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_lowercase)
            };
            let mut i = 0;
            while i < text.len() {
                let w_end = take_word(i);
                if w_end == i { i = next_pos(text, i); continue; }
                let first = &text[i..w_end];
                if is_title(first) {
                    let (mut end, mut words) = (w_end, 1usize);
                    loop {
                        let ws = skip_hspaces(text, end);
                        let q = take_word(ws);
                        if ws == end || q == ws || !is_title(&text[ws..q]) { break; }
                        (end, words) = (q, words + 1);
                    }
                    if words >= 2 { out.push(&text[i..end]); i = end; continue; }
                } else {
                    let up = first.bytes().take_while(u8::is_ascii_uppercase).count();
                    if up >= 2 && first.as_bytes()[up..].iter().all(u8::is_ascii_digit) { out.push(first); }
                }
                i = w_end;
            }
        }
        if !is_ascii {
            for m in self.entity_cn_suffix_ac.find_iter(text) {
                let is_multi = m.pattern().as_usize() < self.cn_multi_len;
                if !is_multi && text[m.end()..].chars().next().is_some_and(|c| SINGLE_SUFFIX_BLOCK_NEXT.contains(c)) { continue; }
                let (max_pref, mut start, mut pref) = (if is_multi { 6 } else { 4 }, m.start(), 0);
                for (idx, ch) in text[..m.start()].char_indices().rev() {
                    if !is_cjk(ch) || ENTITY_STOP_CHARS.contains(ch) || pref >= max_pref { break; }
                    (start, pref) = (idx, pref + 1);
                }
                let s = &text[start..m.end()];
                if pref >= 2 && (is_multi || !GENERIC_NON_ENTITIES.iter().any(|&g| s.ends_with(g))) {
                    out.push(s);
                }
            }
        }
        out
    }

    pub fn analyze_change(&self, orig: &str, rev: &str, kind: AlignKind, extra_intercept_terms: &[String]) -> RuleSignal {
        let (o_hits, r_hits) = (self.scan_hit_spans(orig), self.scan_hit_spans(rev));
        let present = o_hits.iter().chain(&r_hits).fold(0u16, |m, h| m | (1 << h.2 as u8));
        let cat_diff = |cat: LexCat| {
            if present & (1 << cat as u8) == 0 { return (Vec::new(), Vec::new()); }
            multiset_diff(
                o_hits.iter().filter(|h| h.2 == cat).map(|h| h.3),
                r_hits.iter().filter(|h| h.2 == cat).map(|h| h.3),
            )
        };
        let (mut hedge_added, mut hedge_removed) = cat_diff(LexCat::Qualifiers);
        if let Some(limit) = crate::facts::preserved_limit(orig, rev) {
            hedge_added.retain(|s| s != limit);
            hedge_removed.retain(|s| s != limit);
        }
        if (!hedge_removed.is_empty() || !hedge_added.is_empty()) && crate::facts::same_plot_feature(orig, rev) {
            hedge_removed.retain(|s| s != "indicates");
            hedge_added.retain(|s| s != "indicates");
        }
        let (certainty_added, corr_removed, causal_added) = (
            cat_diff(LexCat::Certainty).0, cat_diff(LexCat::Correlation).1, cat_diff(LexCat::Causal).0,
        );
        let causal_upgrade = !orig.is_empty() && !rev.is_empty() && !corr_removed.is_empty() && !causal_added.is_empty();
        let (defensive_added, mut slop_added, attribution_added) = (
            cat_diff(LexCat::Defensive).0, cat_diff(LexCat::Slop).0, cat_diff(LexCat::Attribution).0,
        );
        for term in extra_intercept_terms {
            if !term.is_empty() && !slop_added.contains(term)
                && count_term_matches(rev, term) > count_term_matches(orig, term)
            {
                slop_added.push(term.clone());
            }
        }

        let (o_cits, o_nums) = if orig.is_empty() { (Vec::new(), Vec::new()) } else {
            let c = scan_citations_borrowed(orig);
            let n = scan_numbers_borrowed(orig, &c);
            (c, n)
        };
        let (r_cits, r_nums) = if rev.is_empty() { (Vec::new(), Vec::new()) } else {
            let c = scan_citations_borrowed(rev);
            let n = scan_numbers_borrowed(rev, &c);
            (c, n)
        };
        let (citations_added, citations_removed) = multiset_diff(o_cits.iter().map(|x| x.2), r_cits.iter().map(|x| x.2));
        let (mut numbers_added, mut numbers_removed) = multiset_diff(o_nums.iter().map(|x| x.2.as_ref()), r_nums.iter().map(|x| x.2.as_ref()));
        let negation_flipped = (!orig.is_empty() && !rev.is_empty() && self.count_negations(orig) != self.count_negations(rev))
            || (matches!(kind, AlignKind::Insert) && self.count_negations(rev) > 0);

        let (o_ents, r_ents) = (self.find_entities(orig), self.find_entities(rev));
        let (ent_added, ent_removed) = multiset_diff(o_ents.into_iter(), r_ents.into_iter());
        let mut entities_changed = Vec::new();
        for e in ent_removed.into_iter().chain(ent_added) {
            if !entities_changed.contains(&e) { entities_changed.push(e); }
        }

        let deltas = extract_atomic_deltas(orig, rev);
        let substantial_deletion = (matches!(kind, AlignKind::Delete) && non_ws_chars(orig) >= SUBSTANTIAL_DELETE_CHARS)
            || (deltas.iter().any(|d| matches!(d.kind, DeltaKind::Delete) && non_ws_chars(&d.orig_text) >= SUBSTANTIAL_DELETE_CHARS)
                && !crate::facts::moved_adjunct(orig,rev) && !crate::facts::moved_adjunct(rev,orig));
        let (substantive_rewrite, broad_rewrite) = classify_rewrite(orig, rev, &deltas);
        let has_arabic_num_diff = numbers_added.iter().chain(&numbers_removed).any(|n| n.bytes().any(|b| b.is_ascii_digit()));
        let paired_num_diff = !numbers_added.is_empty() && !numbers_removed.is_empty();
        let incidental_cn_quantifier_only = substantive_rewrite && !has_arabic_num_diff && !paired_num_diff;

        use crate::facts::FactKind;
        // A hedge replaced in exactly the same slot is not a deleted hedge.
        if let [d] = deltas.as_slice() {
            // The number scanner includes 名 but not 位. Only cancel the
            // artifact for an isolated classifier swap after the same count.
            if matches!((d.orig_text.as_str(),d.rev_text.as_str()),("名","位")|("位","名"))
                && orig[..d.orig_start] == rev[..d.rev_start]
                && orig[..d.orig_start].ends_with(is_cn_digit)
                && orig[d.orig_end..].starts_with(is_cjk)
                && orig[d.orig_end..] == rev[d.rev_end..] {
                numbers_added.clear();
                numbers_removed.clear();
            }
            let same_modal = |x:&str| match x {
                "may" | "might" => Some(0),
                "可能" | "或可" => Some(1),
                _ => None,
            };
            if same_modal(&d.orig_text).is_some_and(|v| same_modal(&d.rev_text)==Some(v)) {
                hedge_added.clear();
                hedge_removed.clear();
            }
        }
        let mut facts = crate::facts::assess(orig,rev,&o_nums,&r_nums,&o_cits,&r_cits);
        crate::facts::contrasts(orig,rev,&deltas,&mut facts);
        let equivalent = !facts.is_empty() && facts.iter().all(|f| f.equivalent());
        let citation = facts.iter().any(|f| f.kind == FactKind::Source);
        let relation = !equivalent && !orig.is_empty() && !rev.is_empty() && (
            facts.iter().any(|f| matches!(f.kind, FactKind::Binding | FactKind::Comparison | FactKind::Unit
                | FactKind::Severity | FactKind::Effect | FactKind::TimeOrder | FactKind::Membership | FactKind::Collaboration | FactKind::Extremum))
            || (numbers_added.is_empty() && numbers_removed.is_empty()
            && (measurements(orig, &o_nums) != measurements(rev, &r_nums) || relation_changed(orig, rev, o_nums.len() >= 2))));
        let scope = facts.iter().any(|f| f.kind == FactKind::Population);
        let (numbers_added,numbers_removed) = if equivalent { (vec![],vec![]) } else { (numbers_added,numbers_removed) };
        let mut kinds: Vec<RiskKind> = [
            (relation, RiskKind::RelationChanged),
            (!numbers_added.is_empty() || !numbers_removed.is_empty(), RiskKind::NumberChanged),
            (citation || !citations_added.is_empty() || !citations_removed.is_empty(), RiskKind::CitationChanged),
            (negation_flipped, RiskKind::NegationFlip),
            (causal_upgrade, RiskKind::CausalUpgrade),
            (!hedge_removed.is_empty(), RiskKind::HedgeRemoved),
            (!certainty_added.is_empty(), RiskKind::CertaintyAdded),
            (!attribution_added.is_empty(), RiskKind::AttributionAdded),
            (!entities_changed.is_empty(), RiskKind::EntityChanged),
            (scope && !relation, RiskKind::RelationChanged),
            (substantial_deletion && !equivalent, RiskKind::SubstantialDeletion),
            (substantive_rewrite && !equivalent, RiskKind::SubstantiveRewrite),
            (!slop_added.is_empty(), RiskKind::AiSlop),
            (!defensive_added.is_empty(), RiskKind::DefensiveHedge),
        ].into_iter().filter_map(|(hit, k)| hit.then_some(k)).collect();
        if kinds.is_empty() {
            let insert_content_chars = rev.chars().filter(|c| c.is_alphanumeric() || is_cjk(*c)).count();
            if matches!(kind, AlignKind::Insert) && insert_content_chars >= 2 {
                kinds.push(RiskKind::SubstantiveRewrite);
            } else {
                kinds.push(RiskKind::SurfaceCopyedit);
            }
        }
        let promote_rewrite = !citation && !scope && !relation && substantive_rewrite
            && ((kinds[0] == RiskKind::NumberChanged && incidental_cn_quantifier_only)
                || (broad_rewrite
                    && !has_arabic_num_diff
                    && citations_added.is_empty()
                    && citations_removed.is_empty()
                    && !negation_flipped
                    && !causal_upgrade));
        if promote_rewrite {
            if let Some(pos) = kinds.iter().position(|&k| k == RiskKind::SubstantiveRewrite) {
                kinds.remove(pos);
                kinds.insert(0, RiskKind::SubstantiveRewrite);
            }
        }
        let primary_kind = kinds[0];

        RuleSignal {
            facts, adoption: None, tier: primary_kind.tier(), primary_kind, kinds, deltas, relocation: None,
            numbers_added, numbers_removed, citations_added, citations_removed,
            hedge_removed, hedge_added, certainty_added, causal_upgrade, negation_flipped,
            entities_changed, slop_added, defensive_added, attribution_added,
            reverted_before: false, reverted_trigger: None, sniper_folded: false, proof_quote: None,
        }
    }
}

fn is_arabic_digit(c: char) -> bool { c.is_ascii_digit() || ('０'..='９').contains(&c) }
fn is_cn_digit(c: char) -> bool { matches!(c, '零' | '〇' | '一' | '二' | '两' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '百' | '千' | '万' | '亿') }
fn take_while(s: &str, pos: usize, pred: impl Fn(char) -> bool) -> usize { pos + s[pos..].find(|c| !pred(c)).unwrap_or(s.len() - pos) }
fn skip_hspaces(s: &str, pos: usize) -> usize { take_while(s, pos, |c| matches!(c, ' ' | '\t')) }
fn take_char_if(s: &str, pos: usize, pred: impl FnOnce(char) -> bool) -> Option<usize> { s[pos..].chars().next().filter(|&c| pred(c)).map(|c| pos + c.len_utf8()) }
fn next_pos(s: &str, pos: usize) -> usize { pos + s[pos..].chars().next().map_or(0, char::len_utf8) }
fn overlaps_spans<T>(spans: &[(usize, usize, T)], s: usize, e: usize) -> bool { spans.iter().any(|(cs, ce, _)| s < *ce && *cs < e) }

fn scan_citations_borrowed(text: &str) -> Vec<(usize, usize, &str)> {
    let (b, mut out) = (text.as_bytes(), Vec::new());
    let mut push = |s, e| if !overlaps_spans(&out, s, e) { out.push((s, e, &text[s..e])); };

    let mut i = 0;
    while let Some(rel) = text[i..].find('[') {
        let start = i + rel;
        let mut p = take_while(text, start + 1, |c| c.is_ascii_digit());
        if p == start + 1 { i = start + 1; continue; }
        while let Some(after) = take_char_if(text, skip_hspaces(text, p), |c| matches!(c, ',' | '，' | '-' | '–')) {
            let a = skip_hspaces(text, after);
            let next = take_while(text, a, |c| c.is_ascii_digit());
            if next == a { break; }
            p = next;
        }
        if b.get(p) == Some(&b']') { push(start, p + 1); i = p + 1; } else { i = start + 1; }
    }

    i = 0;
    while let Some(rel) = text[i..].find(['（', '(']) {
        let start = i + rel;
        let body = next_pos(text, start);
        let mut matched_end = None;
        for (n_chars, (r, ch)) in text[body..].char_indices().enumerate() {
            if matches!(ch, '（' | '）' | '(' | ')' | '\n') || n_chars > 30 { break; }
            if matches!(ch, ',' | '，') && n_chars >= 1 {
                let y = skip_hspaces(text, body + r + ch.len_utf8());
                if y + 4 <= b.len() && b[y..y + 4].iter().all(u8::is_ascii_digit) {
                    let p = y + 4 + usize::from(b.get(y + 4).is_some_and(u8::is_ascii_lowercase));
                    if let Some(end) = take_char_if(text, p, |c| matches!(c, '）' | ')')) {
                        matched_end = Some(end);
                        break;
                    }
                }
            }
        }
        if let Some(end) = matched_end { push(start, end); i = end; } else { i = body; }
    }
    if out.len() > 1 { out.sort_unstable_by_key(|x| x.0); }
    out
}

fn has_arabic_or_fullwidth_digit(bytes: &[u8]) -> bool {
    bytes.iter().any(u8::is_ascii_digit)
        || bytes.windows(3).any(|w| w[0] == 0xEF && w[1] == 0xBC && (0x90..=0x99).contains(&w[2]))
}

// Keep the order and immediate unit of each measurement, which a bag of
// normalized numbers loses. Short alphabetic suffixes may be SI symbols.
fn measurements<'a>(text: &'a str, nums: &'a [(usize, usize, Cow<'_, str>)]) -> Vec<(&'a str, &'a str)> {
    nums.iter().filter(|(_, _, n)| n.chars().any(is_arabic_digit)).map(|(_, end, n)| {
        let rest = text[*end..].trim_start();
        let unit = rest.split(|c: char| !(c.is_ascii_alphabetic() || "μµ°²³/·".contains(c))).next().unwrap_or("");
        // A slash between numeric tokens belongs to a fraction, not an SI unit.
        let fraction = unit == "/" && rest[1..].trim_start().starts_with(is_arabic_digit);
        (n.as_ref(), if !fraction && unit.len() <= 8 { unit } else { "" })
    }).collect()
}

fn relation_changed(a: &str, b: &str, multiple_values: bool) -> bool {
    let operators = |s: &str| s.chars().filter(|&c| "<>≤≥≠=".contains(c)).collect::<String>();
    let ops = operators(a);
    if ops != operators(b) { return true; }
    let terms = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    if !ops.is_empty() { return terms(a) != terms(b); }

    // Compare the predicate immediately before a shared comparison marker.
    // A preposition appearing on only one side is not a comparison.
    let predicate = |s: &str| {
        if let Some((lhs, _)) = s.split_once(" than ") {
            return lhs.split_whitespace().next_back().map(str::to_owned);
        }
        let (lhs, _) = s.split_once(['于', '於'])?;
        lhs.chars().next_back().map(|c| c.to_string())
    };
    let (left, right) = (predicate(a), predicate(b));
    let comparison = left.is_some() && right.is_some();
    if comparison && left != right { return true; }
    // Reordered subjects around stable predicates or values change their bindings.
    if !multiple_values && !comparison { return false; }
    let (a, b) = (terms(a), terms(b));
    if a == b { return false; }
    let signature = |s: &str| {
        let mut chars: Vec<_> = s.chars().collect();
        chars.sort_unstable();
        chars
    };
    signature(&a) == signature(&b)
}

fn scan_numbers_borrowed<'a>(text: &'a str, cits: &[(usize, usize, &str)]) -> Vec<(usize, usize, Cow<'a, str>)> {
    let (bytes, mut out) = (text.as_bytes(), Vec::new());
    if has_arabic_or_fullwidth_digit(bytes) {
        let mut i = 0;
        while i < text.len() {
            let start = i;
            let b0 = bytes[i];
            let d_start = if matches!(b0, b'-' | b'+') { i + 1 }
                else if matches!(b0, 0xE2 | 0xEF) { take_char_if(text, i, |c| matches!(c, '−' | '－' | '＋' | '﹣')).unwrap_or(i) }
                else if b0.is_ascii_digit() { i }
                else {
                    i += if b0 < 0x80 { 1 } else if b0 < 0xE0 { 2 } else if b0 < 0xF0 { 3 } else { 4 };
                    continue;
                };
            let mut p = if d_start < bytes.len() && (bytes[d_start].is_ascii_digit() || bytes[d_start] == 0xEF) {
                take_while(text, d_start, is_arabic_digit)
            } else { d_start };
            if p == d_start { i = next_pos(text, i); continue; }
            while p + 4 <= bytes.len() && bytes[p] == b',' && bytes[p + 1..p + 4].iter().all(u8::is_ascii_digit) { p += 4; }
            if let Some(a) = take_char_if(text, p, |c| matches!(c, '.' | '．')) {
                let q = take_while(text, a, is_arabic_digit);
                if q > a { p = q; }
            }
            let exp = take_char_if(text, p, |c| matches!(c, 'e' | 'E')).or_else(|| {
                let a = skip_hspaces(text, take_char_if(text, skip_hspaces(text, p), |c| matches!(c, '×' | 'x' | 'X'))?);
                text[a..].starts_with("10^").then_some(a + 3)
            });
            if let Some(ep) = exp {
                let q = take_char_if(text, ep, |c| matches!(c, '-' | '+' | '−')).unwrap_or(ep);
                let e = take_while(text, q, |c| c.is_ascii_digit());
                if e > q { p = e; }
            }
            p = take_char_if(text, skip_hspaces(text, p), |c| ARABIC_UNITS.contains(c)).unwrap_or(p);
            i = p;
            if overlaps_spans(cits, start, p) { continue; }
            let raw = &text[start..p];
            let needs_norm = raw.bytes().any(|b| b.is_ascii_whitespace() || b >= 0x80);
            let mut s_norm: Cow<'a, str> = if !needs_norm {
                Cow::Borrowed(raw)
            } else {
                Cow::Owned(raw.chars().filter(|c| !c.is_whitespace()).map(|c| match c {
                    '０'..='９' => char::from_u32('0' as u32 + (c as u32 - '０' as u32)).unwrap(),
                    '％' => '%', '．' => '.', '−' | '－' | '﹣' => '-', '＋' => '+', _ => c,
                }).collect())
            };
            if (s_norm.starts_with('-') || s_norm.starts_with('+'))
                && text[..start].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '．'))
            {
                s_norm = match s_norm {
                    Cow::Borrowed(s) => Cow::Borrowed(&s[1..]),
                    Cow::Owned(mut s) => { s.remove(0); Cow::Owned(s) }
                };
            }
            if !s_norm.is_empty() && !is_arabic_list_marker(text, start, p, &s_norm) { out.push((start, p, s_norm)); }
        }
    }

    if !text.is_ascii() {
        let mut skip_until = 0usize;
        for (start, ch) in text.char_indices() {
            if start < skip_until { continue; }
            let d_start = if matches!(ch, '负' | '正') { start + ch.len_utf8() }
                else if is_cn_digit(ch) { start }
                else { continue; };
            let p = take_while(text, d_start, is_cn_digit);
            if p == d_start { continue; }
            let ws = skip_hspaces(text, p);
            let Some(&u) = CN_UNITS.iter().find(|&&u| text[ws..].starts_with(u)) else { skip_until = p; continue; };
            let end = ws + u.len();
            skip_until = end;
            if overlaps_spans(cits, start, end)
                || text[..start].chars().next_back().is_some_and(|c| matches!(c, '点' | '之'))
                || (text[..start].ends_with('第') && text[end..].chars().next().is_some_and(|c| matches!(c, '，' | '：' | '、' | ',' | ':')))
            { continue; }
            let raw = &text[start..end];
            let s: Cow<'a, str> = if ws == p {
                Cow::Borrowed(raw)
            } else {
                Cow::Owned(raw.chars().filter(|c| !c.is_whitespace()).collect())
            };
            if !s.starts_with('一') || s.chars().nth(1).is_some_and(is_cn_digit) { out.push((start, end, s)); }
        }
    }
    out
}

fn is_clause_boundary_before(text: &str, pos: usize) -> bool {
    pos == 0 || text[..pos].chars().next_back().is_some_and(|c| {
        c.is_whitespace() || matches!(c, '。' | '；' | '：' | '！' | '？' | '，' | '.' | ';' | ':' | '!' | '?' | ',')
    })
}

fn is_arabic_list_marker(text: &str, start: usize, end: usize, s_norm: &str) -> bool {
    if !s_norm.bytes().all(|b| b.is_ascii_digit()) || !matches!(s_norm.parse::<u32>(), Ok(1..=99)) {
        return false;
    }
    let prev = text[..start].chars().next_back();
    let next = text[end..].chars().next();
    if matches!((prev, next), (Some('('), Some(')')) | (Some('（'), Some('）'))) {
        let before_open = start - prev.unwrap().len_utf8();
        return is_clause_boundary_before(text, before_open);
    }
    if !is_clause_boundary_before(text, start) { return false; }
    match next {
        Some('、' | ')' | '）') => true,
        Some('.') => text[end + 1..].chars().next().is_none_or(|c| c.is_whitespace() || is_cjk(c)),
        _ => false,
    }
}

fn non_ws_chars(s: &str) -> usize { s.chars().filter(|c| !c.is_whitespace()).count() }

fn multiset_diff<'a>(
    orig: impl Iterator<Item = &'a str>,
    rev: impl Iterator<Item = &'a str>,
) -> (Vec<String>, Vec<String>) {
    let mut o_vec: Vec<&'a str> = orig.collect();
    let mut r_vec: Vec<&'a str> = rev.collect();
    if o_vec.is_empty() && r_vec.is_empty() { return (Vec::new(), Vec::new()); }
    if o_vec == r_vec { return (Vec::new(), Vec::new()); }
    if o_vec.is_empty() { return (r_vec.into_iter().map(str::to_string).collect(), Vec::new()); }
    if r_vec.is_empty() { return (Vec::new(), o_vec.into_iter().map(str::to_string).collect()); }
    if o_vec.len() + r_vec.len() <= 24 {
        let mut counts: Vec<(&'a str, i32)> = Vec::with_capacity(o_vec.len() + r_vec.len());
        let mut bump = |s: &'a str, delta: i32| {
            if let Some(entry) = counts.iter_mut().find(|(k, _)| *k == s) { entry.1 += delta; }
            else { counts.push((s, delta)); }
        };
        for &s in &r_vec { bump(s, 1); }
        for &s in &o_vec { bump(s, -1); }
        if counts.iter().all(|&(_, c)| c == 0) { return (Vec::new(), Vec::new()); }
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for (s, c) in counts {
            if c > 0 { added.extend((0..c).map(|_| s.to_string())); }
            else if c < 0 { removed.extend((0..-c).map(|_| s.to_string())); }
        }
        return (added, removed);
    }
    let mut counts: HashMap<&'a str, i32> = HashMap::with_capacity(o_vec.len() + r_vec.len());
    for &s in &r_vec { *counts.entry(s).or_insert(0) += 1; }
    for &s in &o_vec { *counts.entry(s).or_insert(0) -= 1; }
    if counts.values().all(|&c| c == 0) { return (Vec::new(), Vec::new()); }
    let expand = |items: &mut Vec<&'a str>, sign: i32| {
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        for s in items.drain(..) {
            if seen.insert(s) { out.extend((0..(counts[s] * sign).max(0)).map(|_| s.to_string())); }
        }
        out
    };
    (expand(&mut r_vec, 1), expand(&mut o_vec, -1))
}

fn tokenize_for_delta(s: &str) -> Vec<(usize, usize, &str)> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len() / 2 + 1), 0);
    while i < b.len() {
        let byte = b[i];
        let end = if byte < 0x80 {
            if byte.is_ascii_digit() {
                let mut p = i + 1;
                while p < b.len() {
                    let nb = b[p];
                    if nb.is_ascii_digit() || matches!(nb, b'.' | b',' | b'%') { p += 1; }
                    else if nb == 0xEF { p = take_while(s, p, |c| is_arabic_digit(c) || matches!(c, '.' | '．' | ',' | '%' | '％')); break; }
                    else { break; }
                }
                p
            } else if byte.is_ascii_alphabetic() {
                let mut p = i + 1;
                while p < b.len() && b[p].is_ascii_alphanumeric() { p += 1; }
                p
            } else {
                i + 1
            }
        } else if byte == 0xEF {
            let ch = s[i..].chars().next().unwrap();
            let next = i + ch.len_utf8();
            if is_arabic_digit(ch) { take_while(s, next, |c| is_arabic_digit(c) || matches!(c, '.' | '．' | ',' | '%' | '％')) }
            else { next }
        } else if byte < 0xE0 {
            i + 2
        } else if byte < 0xF0 {
            i + 3
        } else {
            i + 4
        };
        out.push((i, end, &s[i..end]));
        i = end;
    }
    out
}

pub fn extract_atomic_deltas(orig: &str, rev: &str) -> Vec<AtomicDelta> {
    if orig == rev { return Vec::new(); }
    let make = |id, os, oe, rs, re| AtomicDelta {
        id, orig_start: os, orig_end: oe, rev_start: rs, rev_end: re,
        orig_text: orig[os..oe].to_string(), rev_text: rev[rs..re].to_string(),
        kind: if os == oe { DeltaKind::Insert } else if rs == re { DeltaKind::Delete } else { DeltaKind::Replace },
    };
    if orig.is_empty() || rev.is_empty() { return vec![make(0, 0, orig.len(), 0, rev.len())]; }

    let (o_toks, r_toks) = (tokenize_for_delta(orig), tokenize_for_delta(rev));
    let pref = o_toks.iter().zip(&r_toks).take_while(|(a, b)| a.2 == b.2).count();
    let suff = o_toks[pref..].iter().rev().zip(r_toks[pref..].iter().rev()).take_while(|(a, b)| a.2 == b.2).count();
    let (o_mid, r_mid) = (&o_toks[pref..o_toks.len() - suff], &r_toks[pref..r_toks.len() - suff]);
    if o_mid.is_empty() && r_mid.is_empty() { return Vec::new(); }

    let bounds = |toks: &[(usize, usize, &str)], mid: &[(usize, usize, &str)], full: usize| {
        let s = mid.first().map_or_else(|| toks.get(pref).map_or(full, |t| t.0), |t| t.0);
        (s, mid.last().map_or(s, |t| t.1))
    };
    let ((o_start, o_end), (r_start, r_end)) = (bounds(&o_toks, o_mid, orig.len()), bounds(&r_toks, r_mid, rev.len()));
    if o_mid.is_empty() || r_mid.is_empty() || o_mid.len() * r_mid.len() > ATOMIC_DP_LIMIT {
        return vec![make(0, o_start, o_end, r_start, r_end)];
    }

    let (n, m, cols) = (o_mid.len(), r_mid.len(), r_mid.len() + 1);
    let mut dp = vec![0u16; (n + 1) * cols];
    for i in (0..n).rev() {
        let oi = o_mid[i].2.as_bytes();
        let (head, tail) = dp.split_at_mut((i + 1) * cols);
        let cur = &mut head[i * cols..];
        let next = &tail[..cols];
        for j in (0..m).rev() {
            cur[j] = if oi == r_mid[j].2.as_bytes() { next[j + 1] + 1 }
                else { next[j].max(cur[j + 1]) };
        }
    }

    let (mut deltas, mut i, mut j) = (Vec::new(), 0, 0);
    let (mut co_s, mut co_e, mut cr_s, mut cr_e) = (None, o_start, None, r_start);
    let flush = |deltas: &mut Vec<AtomicDelta>, co_s: &mut Option<usize>, co_e, cr_s: &mut Option<usize>, cr_e| {
        if co_s.is_some() || cr_s.is_some() {
            let (os, rs) = (co_s.unwrap_or(co_e), cr_s.unwrap_or(cr_e));
            if os != co_e || rs != cr_e { deltas.push(make(deltas.len(), os, co_e, rs, cr_e)); }
            (*co_s, *cr_s) = (None, None);
        }
    };
    while i < n || j < m {
        if i < n && j < m && o_mid[i].2 == r_mid[j].2 {
            flush(&mut deltas, &mut co_s, co_e, &mut cr_s, cr_e);
            (co_e, cr_e, i, j) = (o_mid[i].1, r_mid[j].1, i + 1, j + 1);
        } else if i < n && (j == m || dp[(i + 1) * cols + j] >= dp[i * cols + j + 1]) {
            co_s.get_or_insert(o_mid[i].0);
            (co_e, i) = (o_mid[i].1, i + 1);
        } else {
            cr_s.get_or_insert(r_mid[j].0);
            (cr_e, j) = (r_mid[j].1, j + 1);
        }
    }
    flush(&mut deltas, &mut co_s, co_e, &mut cr_s, cr_e);
    coalesce_phrase_deltas(orig, rev, deltas)
}

fn delta_has_digit(d: &AtomicDelta) -> bool {
    d.orig_text.chars().any(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
        || d.rev_text.chars().any(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
}

fn is_short_phrase_bridge(bridge: &str) -> bool {
    if bridge.is_empty() { return false; }
    if bridge.chars().any(|c| {
        c.is_whitespace()
            || matches!(c, '，' | '。' | '；' | '：' | '！' | '？' | '、' | ',' | ';' | ':' | '.' | '!' | '?' | '(' | ')' | '（' | '）' | '[' | ']' | '【' | '】')
    }) {
        return false;
    }
    let count = bridge.chars().count();
    if bridge.is_ascii() { count <= 3 } else { count <= 2 }
}

fn modal_pair(a: &str, b: &str) -> bool {
    let lex = CompiledLexicon::default_compiled();
    let modal = |s: &str| lex.scan_hit_spans(s).into_iter()
        .any(|(start, _, cat, _)| start == 0 && matches!(cat, LexCat::Qualifiers | LexCat::Certainty));
    modal(a) && modal(b)
}

// A short isolated contrast can lack enough shared bigrams for the aligner.
pub(crate) fn short_claim_pair(a: &str, b: &str) -> bool {
    if a.is_ascii() || b.is_ascii() || a.len().max(b.len()) > 96 { return false; }
    let mut pairs = a.char_indices().zip(b.char_indices());
    if pairs.any(|((i, x), (j, y))| x == y && !x.is_ascii() && i > 0 && j > 0
        && modal_pair(&a[i + x.len_utf8()..], &b[j + y.len_utf8()..])) { return true; }
    let lex = CompiledLexicon::default_compiled();
    lex.count_negations(a) > lex.count_negations(b)
        && lex.scan_hit_spans(b).iter().any(|h| h.2 == LexCat::Certainty)
        && a.chars().zip(a.chars().skip(1)).any(|(x, y)| ('一'..='鿿').contains(&x)
            && ('一'..='鿿').contains(&y) && b.contains(&format!("{x}{y}")))
}

fn coalesce_phrase_deltas(orig: &str, rev: &str, deltas: Vec<AtomicDelta>) -> Vec<AtomicDelta> {
    if deltas.len() <= 1 { return deltas; }
    let mut merged: Vec<AtomicDelta> = Vec::with_capacity(deltas.len());
    for next in deltas {
        let should_merge = merged.last().is_some_and(|prev| {
            !delta_has_digit(prev)
                && !delta_has_digit(&next)
                && prev.orig_end <= next.orig_start
                && prev.rev_end <= next.rev_start
                && orig[prev.orig_end..next.orig_start] == rev[prev.rev_end..next.rev_start]
                // Two substitutions across a shared noun suffix can stand alone
                // (甲组可能 → 乙组必然). Keep deletion + replacement phrases intact.
                && !(matches!(prev.kind, DeltaKind::Replace)
                    && matches!(next.kind, DeltaKind::Replace)
                    && modal_pair(&next.orig_text, &next.rev_text))
                && is_short_phrase_bridge(&orig[prev.orig_end..next.orig_start])
        });
        if should_merge {
            let prev = merged.last_mut().unwrap();
            prev.orig_end = next.orig_end;
            prev.rev_end = next.rev_end;
            prev.orig_text = orig[prev.orig_start..prev.orig_end].to_string();
            prev.rev_text = rev[prev.rev_start..prev.rev_end].to_string();
            prev.kind = if prev.orig_start == prev.orig_end {
                DeltaKind::Insert
            } else if prev.rev_start == prev.rev_end {
                DeltaKind::Delete
            } else {
                DeltaKind::Replace
            };
        } else {
            merged.push(next);
        }
    }
    for (idx, d) in merged.iter_mut().enumerate() { d.id = idx; }
    merged
}

pub fn apply_partial_revert(orig: &str, rev: &str, deltas: &[AtomicDelta], reverted_ids: &[usize]) -> String {
    if deltas.is_empty() || reverted_ids.is_empty() { return rev.to_string(); }
    let (mut out, mut cur) = (String::with_capacity(orig.len().max(rev.len())), 0);
    for d in deltas {
        if d.rev_start < cur || d.rev_end > rev.len() || d.orig_end > orig.len() { continue; }
        out.push_str(&rev[cur..d.rev_start]);
        out.push_str(if reverted_ids.contains(&d.id) { &orig[d.orig_start..d.orig_end] } else { &rev[d.rev_start..d.rev_end] });
        cur = d.rev_end;
    }
    out.push_str(&rev[cur..]);
    out
}

fn for_each_trigram(s: &str, mut f: impl FnMut(u64)) {
    let (mut c0, mut c1) = (None, None);
    for ch in s.chars().filter(|c| !c.is_whitespace()) {
        if let (Some(a), Some(b)) = (c0, c1) { f(((a as u64) << 42) | ((b as u64) << 21) | (ch as u64)); }
        (c0, c1) = (c1, Some(ch));
    }
}

fn char_trigrams(s: &str) -> Vec<u64> {
    let mut grams = Vec::with_capacity(s.len() / 3);
    for_each_trigram(s, |g| grams.push(g));
    grams.sort_unstable();
    grams.dedup();
    grams
}

pub(crate) fn anchor_similarity(a: &str, b: &str) -> f64 {
    let (ga, gb) = (char_trigrams(a), char_trigrams(b));
    let denom = ga.len().min(gb.len());
    if denom < 4 { return 0.0; }
    sorted_intersection_len(&ga, &gb) as f64 / denom as f64
}

fn is_cjk(c: char) -> bool { ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c) }
fn count_cjk(s: &str) -> usize { s.chars().filter(|&c| is_cjk(c)).count() }

fn sorted_multiset_diff<T: Ord>(a: &[T], b: &[T]) -> (usize, usize) {
    let (mut i, mut j, mut rem, mut add) = (0, 0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => { i += 1; j += 1; }
            std::cmp::Ordering::Less => { rem += 1; i += 1; }
            std::cmp::Ordering::Greater => { add += 1; j += 1; }
        }
    }
    (rem + (a.len() - i), add + (b.len() - j))
}

fn cjk_multiset_diff_deltas(deltas: &[AtomicDelta]) -> (usize, usize) {
    let (mut oc, mut rc) = (Vec::new(), Vec::new());
    for d in deltas {
        oc.extend(d.orig_text.chars().filter(|&c| is_cjk(c)).map(|c| c as u32));
        rc.extend(d.rev_text.chars().filter(|&c| is_cjk(c)).map(|c| c as u32));
    }
    if oc.len() < 4 || rc.len() < 4 { return (oc.len(), rc.len()); }
    oc.sort_unstable();
    rc.sort_unstable();
    sorted_multiset_diff(&oc, &rc)
}

fn en_stem(w: &str) -> &str {
    if w.len() > 5 && w.ends_with("ing") {
        let base = &w[..w.len() - 3];
        if base.len() >= 3 && base.as_bytes()[base.len() - 1] == base.as_bytes()[base.len() - 2] {
            return &base[..base.len() - 1];
        }
        return base;
    }
    if w.len() > 4 && w.ends_with("ed") { return &w[..w.len() - 2]; }
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") { return &w[..w.len() - 1]; }
    w
}

fn en_content_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| w.len() >= 2)
        .map(str::to_ascii_lowercase)
        .filter(|w| !EN_FUNC_WORDS.contains(&w.as_str()))
        .map(|w| en_stem(&w).to_string())
        .collect()
}

fn classify_rewrite(orig: &str, rev: &str, deltas: &[AtomicDelta]) -> (bool, bool) {
    if orig.is_empty() || rev.is_empty() || deltas.is_empty() { return (false, false); }
    if (!orig.is_ascii() && orig.chars().any(is_cjk)) || (!rev.is_ascii() && rev.chars().any(is_cjk)) {
        let (rem, add) = cjk_multiset_diff_deltas(deltas);
        if rem < 4 || add < 4 { return (false, false); }
        let substantive = if rem >= 6 && add >= 6 && rem + add >= 14 {
            true
        } else {
            let (mut oc, mut rc, mut prev_oe, mut prev_re, mut hit) = (0usize, 0usize, 0usize, 0usize, false);
            for d in deltas {
                let bridged = (oc > 0 || rc > 0)
                    && orig[prev_oe..d.orig_start].chars().filter(|&c| is_cjk(c)).count() <= 1
                    && rev[prev_re..d.rev_start].chars().filter(|&c| is_cjk(c)).count() <= 1;
                if !bridged { (oc, rc) = (0, 0); }
                (oc, rc) = (oc + count_cjk(&d.orig_text), rc + count_cjk(&d.rev_text));
                (prev_oe, prev_re) = (d.orig_end, d.rev_end);
                if oc >= 4 && rc >= 4 && oc + rc >= 10 { hit = true; break; }
            }
            hit
        };
        let broad = substantive && (rem >= 8 || add >= 8) && (rem + add) >= count_cjk(orig).max(count_cjk(rev)).max(1);
        return (substantive, broad);
    }
    let (mut ow, mut rw) = (en_content_words(orig), en_content_words(rev));
    let denom = ow.len().max(rw.len()).max(1);
    ow.sort_unstable();
    rw.sort_unstable();
    let (rem, add) = sorted_multiset_diff(&ow, &rw);
    let substantive = rem >= 3 && add >= 3;
    let broad = substantive && (rem >= 5 || add >= 5) && (rem + add) >= denom;
    (substantive, broad)
}

fn trigram_slot(g: u64) -> (usize, u64) {
    let h = (g.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 51) as usize;
    (h >> 6, 1u64 << (h & 63))
}

pub(crate) fn detect_relocations(changes: &mut [Change], orig: &str, rev: &str, r_paras: &[(usize, usize)], r_groups: &[Vec<Sentence>]) {
    if r_paras.len() < 2 { return; }
    let candidates: Vec<(usize, Vec<u64>)> = changes.iter().enumerate().filter_map(|(idx, c)| {
        let text = if matches!(c.kind, AlignKind::Delete) {
            Some(c.orig.slice(orig)).filter(|t| non_ws_chars(t) >= RELOCATION_MIN_CHARS)
        } else {
            c.signals.deltas.iter().find(|d| matches!(d.kind, DeltaKind::Delete) && non_ws_chars(&d.orig_text) >= RELOCATION_MIN_CHARS).map(|d| d.orig_text.as_str())
        }?;
        let grams = char_trigrams(text);
        (grams.len() >= 6).then_some((idx, grams))
    }).collect();
    if candidates.is_empty() { return; }

    let (mut filter, mut q_index) = ([0u64; 128], HashMap::<u64, Vec<usize>>::with_capacity(candidates.len() * 16));
    for (ci, (_, grams)) in candidates.iter().enumerate() {
        for &g in grams {
            let (w, bit) = trigram_slot(g);
            filter[w] |= bit;
            q_index.entry(g).or_default().push(ci);
        }
    }

    let para_hits = par_map(r_paras, 64, |&(ps, pe)| {
        let mut matched = Vec::new();
        for_each_trigram(&rev[ps..pe], |g| {
            let (w, bit) = trigram_slot(g);
            if filter[w] & bit != 0 && q_index.contains_key(&g) { matched.push(g); }
        });
        if matched.is_empty() { return Vec::new(); }
        matched.sort_unstable();
        matched.dedup();
        let mut hits = Vec::with_capacity(matched.len());
        for g in matched { hits.extend_from_slice(&q_index[&g]); }
        hits.sort_unstable();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < hits.len() {
            let (ci, start) = (hits[i], i);
            while i < hits.len() && hits[i] == ci { i += 1; }
            let sc = (i - start) as f64 / candidates[ci].1.len() as f64;
            if sc >= RELOCATION_MIN_SIMILARITY { out.push((ci, sc)); }
        }
        out
    });

    let mut best_per_cand: Vec<Option<(usize, f64)>> = vec![None; candidates.len()];
    for (p_idx, hits) in para_hits.into_iter().enumerate() {
        for (ci, sc) in hits {
            if changes[candidates[ci].0].rev.paragraph != Some(p_idx) && best_per_cand[ci].is_none_or(|(_, prev)| sc > prev) {
                best_per_cand[ci] = Some((p_idx, sc));
            }
        }
    }

    for ((c_idx, q_grams), best) in candidates.into_iter().zip(best_per_cand) {
        let Some((target_p, mut best_score)) = best else { continue; };
        let mut best_sent = &rev[r_paras[target_p].0..r_paras[target_p].1];
        for sent in &r_groups[target_p] {
            let stext = &rev[sent.start..sent.end];
            let sc = sorted_intersection_len(&q_grams, &char_trigrams(stext)) as f64 / q_grams.len() as f64;
            if sc >= best_score { (best_score, best_sent) = (sc, stext); }
        }
        let mut chars = best_sent.chars();
        let mut target_preview: String = chars.by_ref().take(48).collect();
        if chars.next().is_some() { target_preview.push('…'); }
        let sig = &mut changes[c_idx].signals;
        sig.relocation = Some(RelocationHit { target_paragraph: target_p, target_preview, similarity: (best_score * 1000.0).round() / 1000.0 });
        mark_relocated(sig);
    }
}

pub(crate) fn mark_relocated(sig: &mut RuleSignal) {
    if !sig.kinds.contains(&RiskKind::RelocatedCaveat) {
        if sig.kinds == [RiskKind::SurfaceCopyedit] { sig.kinds[0] = RiskKind::RelocatedCaveat; }
        else { sig.kinds.push(RiskKind::RelocatedCaveat); }
    }
    (sig.primary_kind, sig.tier) = (sig.kinds[0], sig.kinds[0].tier());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RiskTier;

    #[test]
    fn atomic_deltas_and_partial_revert() {
        let orig = "样本量共412例，结果可能与基层转诊相关[1]。";
        let rev = "样本量共421例，结果直接导致基层转诊改变[2]。";
        let deltas = extract_atomic_deltas(orig, rev);
        assert!(!deltas.is_empty());
        assert_eq!(apply_partial_revert(orig, rev, &deltas, &[]), rev);
        let all_ids: Vec<usize> = deltas.iter().map(|d| d.id).collect();
        assert_eq!(apply_partial_revert(orig, rev, &deltas, &all_ids), orig);

        // Semantic phrase coalescing: "尚不足以推断 -> 足以证明" stays ONE delta while independent "68.4% -> 74.2%" stays separate
        let c_orig = "试验组有效率达到68.4%，现有证据尚不足以推断因果机制。";
        let c_rev = "试验组有效率达到74.2%，现有证据足以证明因果机制。";
        let c_deltas = extract_atomic_deltas(c_orig, c_rev);
        assert_eq!(c_deltas.len(), 2, "expected 2 semantic deltas, got {c_deltas:?}");
        assert_eq!((c_deltas[0].orig_text.as_str(), c_deltas[0].rev_text.as_str()), ("68.4%", "74.2%"));
        assert_eq!((c_deltas[1].orig_text.as_str(), c_deltas[1].rev_text.as_str()), ("尚不足以推断", "足以证明"));
        assert_eq!(
            apply_partial_revert(c_orig, c_rev, &c_deltas, &[1]),
            "试验组有效率达到74.2%，现有证据尚不足以推断因果机制。"
        );
        assert_eq!(apply_partial_revert(c_orig, c_rev, &c_deltas, &[0, 1]), c_orig);
    }

    #[test]
    fn lexicon_leftmost_longest_citation_exclusion_and_entity_precision() {
        let lex = CompiledLexicon::default_compiled();
        let spans = lex.scan_lexicon_spans("在一定程度上，相关研究尚未证明。");
        for w in spans.windows(2) {
            assert!(w[0].1 <= w[1].0, "overlapping lexicon spans: {spans:?}");
        }
        assert!(spans.iter().any(|(_, _, t)| t == "在一定程度上"));
        assert!(!spans.iter().any(|(_, _, t)| t == "一定"));
        assert!(!spans.iter().any(|(_, _, t)| t == "相关"));

        let (cits, nums) = lex.extract_citations_and_numbers("共412例（王明，2022）见[1, 2]。");
        assert_eq!(cits.len(), 2);
        assert_eq!(nums.len(), 1);
        assert_eq!(nums[0].2, "412");
        for &(cs, ce, _) in &cits {
            for &(ns, ne, _) in &nums {
                assert!(ne <= cs || ns >= ce, "number overlapped citation");
            }
        }

        let copyedit = lex.analyze_change(
            "医生普遍面临排班压力与病历录入耗时并存的局面。",
            "医生普遍面临排班压力与病历录入耗时叠加的局面。",
            AlignKind::OneToOne,
            &[],
        );
        assert_eq!(copyedit.tier, RiskTier::SurfaceCopyedit);

        let slop_insert = lex.analyze_change(
            "",
            "值得注意的是，随着数字化转型的不断发展，这一方案为全局布局注入了新的活力。",
            AlignKind::Insert,
            &[],
        );
        assert_eq!(slop_insert.tier, RiskTier::VoiceSlop);
        assert_eq!(slop_insert.primary_kind, RiskKind::AiSlop);

        let real_entity = lex.analyze_change(
            "北京大学团队收集了数据。",
            "清华大学团队收集了数据。",
            AlignKind::OneToOne,
            &[],
        );
        assert_eq!(real_entity.tier, RiskTier::SemanticRisk);
        assert!(real_entity.kinds.contains(&RiskKind::EntityChanged));
    }
}
