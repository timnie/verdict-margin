use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlobHash(pub String);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChangeId(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnitId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "en")]
    En,
}

impl Locale {
    pub(crate) fn pick<T>(self, [cn, tw, en]: [T; 3]) -> T {
        match self { Self::ZhCn => cn, Self::ZhTw => tw, Self::En => en }
    }
}

impl FromStr for Locale {
    type Err = CoreError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "zh-cn" | "zh_cn" | "zh" | "cn" => Ok(Self::ZhCn),
            "zh-tw" | "zh_tw" | "tw" | "zh-hk" => Ok(Self::ZhTw),
            "en" | "en-us" | "en-gb" => Ok(Self::En),
            other => Err(CoreError::InvalidLocale(other.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    InvalidSpan { start: usize, end: usize, len: usize },
    InvalidChangeId { id: usize, len: usize },
    DecisionCountMismatch { expected: usize, actual: usize },
    InvalidDeltaId { change_id: usize, delta_id: usize, total: usize },
    InvalidLocale(String),
    DocxZip(String),
    DocxXml(String),
    DocxTooLarge { size: u64, limit: u64 },
    LexiconParse(String),
    Unsupported(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSpan { start, end, len } => write!(f, "invalid byte span {start}..{end} for text length {len}"),
            Self::InvalidChangeId { id, len } => write!(f, "change id {id} out of range (len={len})"),
            Self::DecisionCountMismatch { expected, actual } => write!(f, "decision count mismatch: expected {expected}, got {actual}"),
            Self::InvalidDeltaId { change_id, delta_id, total } => write!(f, "delta id {delta_id} out of range for change {change_id} (total={total})"),
            Self::InvalidLocale(s) => write!(f, "invalid locale: {s}"),
            Self::DocxZip(s) => write!(f, "docx zip error: {s}"),
            Self::DocxXml(s) => write!(f, "docx xml error: {s}"),
            Self::DocxTooLarge { size, limit } => write!(f, "docx part size {size} exceeds limit {limit}"),
            Self::LexiconParse(s) => write!(f, "lexicon parse error: {s}"),
            Self::Unsupported(s) => write!(f, "unsupported operation: {s}"),
        }
    }
}

impl std::error::Error for CoreError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteSpan { pub start: usize, pub end: usize, pub paragraph: Option<usize> }

impl ByteSpan {
    pub fn new_checked(text: &str, start: usize, end: usize, paragraph: Option<usize>) -> Result<Self, CoreError> {
        if start <= end && end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end) {
            Ok(Self { start, end, paragraph })
        } else {
            Err(CoreError::InvalidSpan { start, end, len: text.len() })
        }
    }
    pub fn slice<'a>(&self, text: &'a str) -> &'a str { &text[self.start..self.end] }
    pub fn is_empty(&self) -> bool { self.start == self.end }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence { pub start: usize, pub end: usize, pub paragraph: usize }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignKind { Equal, OneToOne, OneToTwo, TwoToOne, Insert, Delete }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RiskTier { SemanticRisk, VoiceSlop, SurfaceCopyedit }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RiskKind {
    RelationChanged, NumberChanged, CitationChanged, CausalUpgrade, HedgeRemoved, CertaintyAdded, NegationFlip,
    EntityChanged, SubstantialDeletion, AttributionAdded, RelocatedCaveat, ScopeLeap,
    SubstantiveRewrite, AiSlop, DefensiveHedge, SurfaceCopyedit,
}

impl RiskKind {
    pub fn label(self, locale: Locale) -> &'static str {
        locale.pick(match self {
            Self::RelationChanged => ["事实关系变动", "事實關係變動", "Factual relation"],
            Self::NumberChanged => ["数字变动", "數字變動", "Number"],
            Self::CitationChanged => ["引文变动", "引文變動", "Citation"],
            Self::CausalUpgrade => ["因果升级", "因果升級", "Causal"],
            Self::HedgeRemoved => ["删去限定", "刪去限定", "Hedge cut"],
            Self::CertaintyAdded => ["语气强化", "語氣強化", "Certainty"],
            Self::NegationFlip => ["否定反转", "否定反轉", "Negation"],
            Self::EntityChanged => ["实体变动", "實體變動", "Entity"],
            Self::SubstantialDeletion => ["内容删减", "內容刪減", "Deletion"],
            Self::AttributionAdded => ["新增归因", "新增歸因", "Attribution"],
            Self::RelocatedCaveat => ["跨段挪移", "跨段挪移", "Relocated"],
            Self::ScopeLeap => ["范围外推", "範圍外推", "Scope leap"],
            Self::SubstantiveRewrite => ["段落改写", "段落改寫", "Paragraph rewrite"],
            Self::AiSlop => ["AI套话", "AI套話", "AI cliché"],
            Self::DefensiveHedge => ["防御套话", "防禦套話", "Defensive"],
            Self::SurfaceCopyedit => ["表层润色", "表層潤色", "Copyedit"],
        })
    }

    pub fn tier(self) -> RiskTier {
        match self {
            Self::AiSlop | Self::DefensiveHedge => RiskTier::VoiceSlop,
            Self::SurfaceCopyedit => RiskTier::SurfaceCopyedit,
            _ => RiskTier::SemanticRisk,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeltaKind { Replace, Insert, Delete }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomicDelta {
    pub id: usize, pub orig_start: usize, pub orig_end: usize, pub rev_start: usize, pub rev_end: usize,
    pub orig_text: String, pub rev_text: String, pub kind: DeltaKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelocationHit { pub target_paragraph: usize, pub target_preview: String, pub similarity: f64 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Adoption {
    Review,
    Keep,
    Typography,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleSignal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<crate::facts::Fact>,
    #[serde(default)]
    pub adoption: Option<Adoption>,
    pub tier: RiskTier, pub primary_kind: RiskKind, pub kinds: Vec<RiskKind>,
    pub deltas: Vec<AtomicDelta>, pub relocation: Option<RelocationHit>,
    pub numbers_added: Vec<String>, pub numbers_removed: Vec<String>,
    pub citations_added: Vec<String>, pub citations_removed: Vec<String>,
    pub hedge_removed: Vec<String>, pub hedge_added: Vec<String>,
    pub certainty_added: Vec<String>, pub causal_upgrade: bool, pub negation_flipped: bool,
    pub entities_changed: Vec<String>, pub slop_added: Vec<String>,
    pub defensive_added: Vec<String>, pub attribution_added: Vec<String>,
    #[serde(default)]
    pub reverted_before: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted_trigger: Option<String>,
    #[serde(default)]
    pub sniper_folded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_quote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision { Pending, Accepted, Rejected, PartialRevert(Vec<usize>), Edited(String) }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub id: ChangeId, pub kind: AlignKind, pub orig: ByteSpan, pub rev: ByteSpan,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_toc: bool,
    pub signals: RuleSignal, pub unit_id: UnitId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub change_id: Option<ChangeId>, pub orig_gap: Option<ByteSpan>, pub rev_gap: Option<ByteSpan>,
    pub orig_span: Option<ByteSpan>, pub rev_span: Option<ByteSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewUnit { pub id: UnitId, pub change_ids: Vec<ChangeId>, pub one_sided: bool, pub tier: RiskTier }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StructuralPartKind { Footnote, Endnote, Media, HeaderFooter, Embedded }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralChange {
    pub id: String,
    pub kind: StructuralPartKind,
    pub part_name: String,
    pub orig_text: String,
    pub rev_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_kind: Option<RiskKind>,
    #[serde(default)]
    pub patchable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentTape {
    pub orig_hash: BlobHash, pub rev_hash: BlobHash, pub orig: String, pub rev: String,
    pub segments: Vec<Segment>, pub tail_orig: ByteSpan, pub tail_rev: ByteSpan,
    pub changes: Vec<Change>, pub units: Vec<ReviewUnit>,
    #[serde(default)]
    pub structural_changes: Vec<StructuralChange>,
}

type UndoBatch = Vec<(ChangeId, Decision)>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionState {
    pub decisions: Vec<Decision>,
    pub notes: BTreeMap<ChangeId, String>,
    undo: Vec<UndoBatch>,
    redo: Vec<UndoBatch>,
}

impl SessionState {
    pub fn new(num_changes: usize) -> Self {
        Self { decisions: vec![Decision::Pending; num_changes], ..Self::default() }
    }

    fn check_id(&self, id: ChangeId) -> Result<usize, CoreError> {
        (id.0 < self.decisions.len())
            .then_some(id.0)
            .ok_or(CoreError::InvalidChangeId { id: id.0, len: self.decisions.len() })
    }

    pub fn decide(&mut self, change_id: ChangeId, decision: Decision) -> Result<(), CoreError> {
        let idx = self.check_id(change_id)?;
        let normalized = normalize_decision(decision);
        if self.decisions[idx] != normalized {
            let prev = std::mem::replace(&mut self.decisions[idx], normalized);
            self.undo.push(vec![(change_id, prev)]);
            self.redo.clear();
        }
        Ok(())
    }

    pub fn batch_decide(&mut self, updates: &[(ChangeId, Decision)]) -> Result<(), CoreError> {
        for &(cid, _) in updates { self.check_id(cid)?; }
        let mut applied = Vec::new();
        for (cid, dec) in updates {
            let normalized = normalize_decision(dec.clone());
            if self.decisions[cid.0] != normalized {
                applied.push((*cid, std::mem::replace(&mut self.decisions[cid.0], normalized)));
            }
        }
        if !applied.is_empty() {
            self.undo.push(applied);
            self.redo.clear();
        }
        Ok(())
    }

    pub fn toggle_atomic_revert(&mut self, change_id: ChangeId, delta_id: usize, total_deltas: usize) -> Result<(), CoreError> {
        let idx = self.check_id(change_id)?;
        if delta_id >= total_deltas {
            return Err(CoreError::InvalidDeltaId { change_id: idx, delta_id, total: total_deltas });
        }
        let mut reverted: Vec<usize> = match &self.decisions[idx] {
            Decision::Rejected => (0..total_deltas).collect(),
            Decision::PartialRevert(ids) => ids.iter().copied().filter(|&i| i < total_deltas).collect(),
            _ => Vec::new(),
        };
        sort_and_dedup_usize(&mut reverted);
        if let Some(pos) = reverted.iter().position(|&x| x == delta_id) { reverted.remove(pos); }
        else { reverted.push(delta_id); }
        let next = match reverted.len() {
            0 => Decision::Accepted,
            n if n == total_deltas => Decision::Rejected,
            _ => Decision::PartialRevert(reverted),
        };
        self.decide(change_id, next)
    }

    pub fn set_note(&mut self, change_id: ChangeId, note: Option<String>) -> Result<(), CoreError> {
        self.check_id(change_id)?;
        match note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            Some(clean) => { self.notes.insert(change_id, clean); }
            None => { self.notes.remove(&change_id); }
        }
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        let Some(mut entry) = self.undo.pop() else { return false };
        for (cid, slot) in entry.iter_mut().rev() {
            let prev = std::mem::replace(slot, Decision::Pending);
            *slot = std::mem::replace(&mut self.decisions[cid.0], prev);
        }
        self.redo.push(entry);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(mut entry) = self.redo.pop() else { return false };
        for (cid, slot) in entry.iter_mut() {
            let next = std::mem::replace(slot, Decision::Pending);
            *slot = std::mem::replace(&mut self.decisions[cid.0], next);
        }
        self.undo.push(entry);
        true
    }

    pub fn restore_decisions(&mut self, snapshot: Vec<Decision>) -> Result<(), CoreError> {
        if snapshot.len() != self.decisions.len() {
            return Err(CoreError::DecisionCountMismatch { expected: self.decisions.len(), actual: snapshot.len() });
        }
        self.decisions = snapshot.into_iter().map(normalize_decision).collect();
        self.undo.clear();
        self.redo.clear();
        Ok(())
    }

    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }
}

fn sort_and_dedup_usize(ids: &mut Vec<usize>) {
    for i in 1..ids.len() {
        let (key, mut j) = (ids[i], i);
        while j > 0 && ids[j - 1] > key { ids[j] = ids[j - 1]; j -= 1; }
        ids[j] = key;
    }
    let mut write = 0usize;
    for read in 0..ids.len() {
        if write == 0 || ids[read] != ids[write - 1] { ids[write] = ids[read]; write += 1; }
    }
    ids.truncate(write);
}

fn normalize_decision(dec: Decision) -> Decision {
    match dec {
        Decision::PartialRevert(mut ids) if !ids.is_empty() => {
            if ids.len() > 1 { sort_and_dedup_usize(&mut ids); }
            Decision::PartialRevert(ids)
        }
        Decision::PartialRevert(_) => Decision::Accepted,
        other => other,
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    fn decision_from_tag(tag: u8) -> Decision {
        match tag {
            0 => Decision::Pending,
            1 => Decision::Accepted,
            _ => Decision::Rejected,
        }
    }

    fn decision_tag(d: &Decision) -> u8 {
        match d {
            Decision::Pending => 0,
            Decision::Accepted => 1,
            Decision::Rejected => 2,
            Decision::PartialRevert(_) => 3,
            Decision::Edited(_) => 4,
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn kani_session_undo_redo_idempotent() {
        let mut s = SessionState::new(2);
        let id = ChangeId(kani::any::<usize>() % 2);
        let t1 = kani::any::<u8>() % 3;
        let t2 = kani::any::<u8>() % 3;
        s.decisions[0] = decision_from_tag(t1);
        let before = [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])];
        let _ = s.decide(id, decision_from_tag(t2));
        let after = [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])];
        if before != after {
            assert!(s.undo());
            assert_eq!(
                [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])],
                before
            );
            assert!(s.redo());
            assert_eq!(
                [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])],
                after
            );
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn kani_decision_order_commutative() {
        let t0 = kani::any::<u8>() % 3;
        let t1 = kani::any::<u8>() % 3;

        let mut a = SessionState::new(2);
        let _ = a.decide(ChangeId(0), decision_from_tag(t0));
        let _ = a.decide(ChangeId(1), decision_from_tag(t1));

        let mut b = SessionState::new(2);
        let _ = b.decide(ChangeId(1), decision_from_tag(t1));
        let _ = b.decide(ChangeId(0), decision_from_tag(t0));

        assert_eq!(decision_tag(&a.decisions[0]), decision_tag(&b.decisions[0]));
        assert_eq!(decision_tag(&a.decisions[1]), decision_tag(&b.decisions[1]));
    }

    #[kani::proof]
    fn kani_bytespan_checked_bounds() {
        let sample = "ab中";
        let start: usize = kani::any();
        let end: usize = kani::any();
        kani::assume(start <= 8 && end <= 8);
        match ByteSpan::new_checked(sample, start, end, Some(0)) {
            Ok(sp) => {
                assert!(sp.start <= sp.end);
                assert!(sp.end <= sample.len());
                let _ = sp.slice(sample);
            }
            Err(_) => {
                assert!(
                    start > end
                        || end > sample.len()
                        || !sample.is_char_boundary(start)
                        || !sample.is_char_boundary(end)
                );
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn kani_restore_decisions_atomic_on_mismatch() {
        let mut s = SessionState::new(2);
        let t0 = kani::any::<u8>() % 3;
        let _ = s.decide(ChangeId(0), decision_from_tag(t0));
        let before = [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])];
        let can_undo_before = s.can_undo();
        let bad = vec![Decision::Rejected];
        assert!(s.restore_decisions(bad).is_err());
        assert_eq!(
            [decision_tag(&s.decisions[0]), decision_tag(&s.decisions[1])],
            before
        );
        assert_eq!(s.can_undo(), can_undo_before);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn kani_toggle_atomic_revert_bounds_and_roundtrip() {
        let mut s = SessionState::new(1);
        let total: usize = 2;
        let delta_id: usize = kani::any();
        kani::assume(delta_id <= 3);
        let res = s.toggle_atomic_revert(ChangeId(0), delta_id, total);
        if delta_id >= total {
            assert!(res.is_err());
            assert!(matches!(s.decisions[0], Decision::Pending));
        } else {
            assert!(res.is_ok());
            assert!(matches!(
                s.decisions[0],
                Decision::PartialRevert(ref ids) if ids.len() == 1 && ids[0] == delta_id
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_state_and_locale_paths() {
        assert_eq!(Locale::from_str("zh-CN").unwrap(), Locale::ZhCn);
        assert_eq!(Locale::from_str("zh-TW").unwrap(), Locale::ZhTw);
        assert_eq!(Locale::from_str("en").unwrap(), Locale::En);
        assert!(Locale::from_str("fr").is_err());

        for kind in [
            RiskKind::NumberChanged,
            RiskKind::CitationChanged,
            RiskKind::CausalUpgrade,
            RiskKind::HedgeRemoved,
            RiskKind::CertaintyAdded,
            RiskKind::NegationFlip,
            RiskKind::EntityChanged,
            RiskKind::SubstantialDeletion,
            RiskKind::AttributionAdded,
            RiskKind::RelocatedCaveat,
            RiskKind::AiSlop,
            RiskKind::DefensiveHedge,
            RiskKind::SurfaceCopyedit,
        ] {
            assert!(!kind.label(Locale::ZhCn).is_empty());
            assert!(!kind.label(Locale::ZhTw).is_empty());
            assert!(!kind.label(Locale::En).is_empty());
        }

        assert!(ByteSpan::new_checked("中文", 0, 3, Some(0)).is_ok());
        assert!(ByteSpan::new_checked("中文", 1, 3, Some(0)).is_err());

        let mut st = SessionState::new(2);
        assert!(st.decide(ChangeId(5), Decision::Accepted).is_err());
        st.batch_decide(&[
            (ChangeId(0), Decision::Accepted),
            (ChangeId(1), Decision::PartialRevert(vec![2, 0, 2])),
        ])
        .unwrap();
        assert_eq!(st.decisions[1], Decision::PartialRevert(vec![0, 2]));
        assert!(st.can_undo());
        assert!(st.undo());
        assert_eq!(st.decisions, vec![Decision::Pending, Decision::Pending]);
        assert!(st.can_redo());
        assert!(st.redo());
        assert_eq!(st.decisions[0], Decision::Accepted);

        st.toggle_atomic_revert(ChangeId(0), 0, 2).unwrap();
        assert_eq!(st.decisions[0], Decision::PartialRevert(vec![0]));
        st.toggle_atomic_revert(ChangeId(0), 1, 2).unwrap();
        assert_eq!(st.decisions[0], Decision::Rejected);
        assert!(st.toggle_atomic_revert(ChangeId(0), 2, 2).is_err());

        st.set_note(ChangeId(0), Some("  保留原意 ".to_string())).unwrap();
        assert_eq!(st.notes.get(&ChangeId(0)).map(String::as_str), Some("保留原意"));
        st.set_note(ChangeId(0), Some("   ".to_string())).unwrap();
        assert!(st.notes.is_empty());

        assert!(st.restore_decisions(vec![Decision::Accepted]).is_err());
        st.restore_decisions(vec![Decision::Rejected, Decision::Accepted]).unwrap();
        assert!(!st.can_undo());
    }
}
