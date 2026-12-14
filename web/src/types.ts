export type Locale = 'zh-CN' | 'zh-TW' | 'en';
export type DocExt = '.docx' | '.md' | '.txt';
export type PendingPolicy = 'safe' | 'revised' | 'original';
export type RiskTier = 'SemanticRisk' | 'VoiceSlop' | 'SurfaceCopyedit';
export type StructuralPartKind = 'Footnote' | 'Endnote' | 'Media' | 'HeaderFooter' | 'Embedded';
export interface StructuralChange {
  id: string; kind: StructuralPartKind; part_name: string;
  orig_text: string; rev_text: string; risk_kind?: RiskKind; patchable?: boolean;
}
export type RiskKind =
  | 'RelationChanged' | 'NumberChanged' | 'CitationChanged' | 'CausalUpgrade' | 'HedgeRemoved'
  | 'CertaintyAdded' | 'NegationFlip' | 'EntityChanged' | 'SubstantialDeletion'
  | 'AttributionAdded' | 'RelocatedCaveat' | 'ScopeLeap' | 'SubstantiveRewrite'
  | 'AiSlop' | 'DefensiveHedge' | 'SurfaceCopyedit';

export interface ByteSpan { start: number; end: number; paragraph: number | null; }
export interface AtomicDelta {
  id: number; orig_start: number; orig_end: number; rev_start: number; rev_end: number;
  orig_text: string; rev_text: string; kind: 'Replace' | 'Insert' | 'Delete';
}
export interface Fact {
  kind: 'Binding' | 'Unit' | 'Ratio' | 'Denominator' | 'Numerator' | 'Comparison' | 'Population' | 'Source'
    | 'Severity' | 'Effect' | 'TimeOrder' | 'Membership' | 'Collaboration' | 'Extremum'
    | 'Definition' | 'TermUse' | 'SameQuantity' | 'SameComparison' | 'SameBindings';
  before: string; after: string;
}
export interface RuleSignal {
  facts?: Fact[];
  adoption?: 'Review' | 'Keep' | 'Typography' | null;
  tier: RiskTier; primary_kind: RiskKind; kinds: RiskKind[]; deltas: AtomicDelta[];
  relocation: { target_paragraph: number; target_preview: string; similarity: number } | null;
  numbers_added?: string[]; numbers_removed?: string[];
  citations_added?: string[]; citations_removed?: string[];
  hedge_removed?: string[]; certainty_added?: string[];
  entities_changed?: string[]; slop_added?: string[];
  defensive_added?: string[]; attribution_added?: string[];
  reverted_before?: boolean; reverted_trigger?: string; sniper_folded?: boolean; proof_quote?: string;
}
interface PinnedBoundary { id: string; text: string; auto?: boolean; count?: number; }
export interface PersonalRulebook {
  terms: Record<string, { reject_count: number; accept_count: number; kind: RiskKind }>;
  rejected_claims: Array<{ kind: RiskKind; orig: string; rev: string; anchor?: string; count?: number }>;
  pinned_boundaries?: PinnedBoundary[]; dismissed_anchors?: string[]; custom_notes: string[];
}
export interface SniperBatch { batch_token?: string; items: Array<{ change_id: number; orig: string; rev: string }>; boundaries: string[]; prompt: string; }
export interface SniperApplyResult { tape: DocumentTape; folded_count: number; flagged_count: number; unverified_quotes: number; rejected_out_of_batch?: number; }
export interface SavedRound {
  typographyIds?: number[];
  history?: UnmatchedHistory[];
  storageKey?: string; delivery?: Delivery; previous?: PriorClaim[];
  alignmentKeys?: string[];
  origHash: string; revHash: string; origText: string; revText: string; mergedHash: string;
  origDocxHash?: string; revDocxHash?: string; mergedDocxHash?: string;
  approvedNotes?: Record<string, string>; allowedOnce?: number[]; recordedDecisions?: Decision[];
  parentKey: string | null; rootOrigText: string; roundNum: number;
  decisions: Decision[]; notes: Record<number, string>; title: string; ext: DocExt; updatedAt: number;
  rev?: number; savedBy?: string;
}
export type UnmatchedHistory = Pick<SavedRound, 'origText' | 'revText' | 'alignmentKeys' | 'decisions' | 'notes' | 'allowedOnce' | 'recordedDecisions'> & { unmatched: number[] };
export interface ChainParent { previous?: PriorClaim[]; parentKey: string; rootOrigText: string; roundNum: number; }
export interface SkillFileHandle {
  readonly name: string;
  createWritable(): Promise<{ write(data: string): Promise<void>; close(): Promise<void> }>;
  queryPermission?(desc: { mode: 'read' | 'readwrite' }): Promise<PermissionState>;
}
export type Decision = 'Pending' | 'Accepted' | 'Rejected' | { PartialRevert: number[]; pending?: number[]; edits?: Record<number,string> } | { Edited: string };
export interface Change {
  in_toc?: boolean;
  prior?: { claim: PriorClaim; exact: boolean; contextChanged: boolean }; id: number; kind: 'Equal' | 'OneToOne' | 'OneToTwo' | 'TwoToOne' | 'Insert' | 'Delete';
  orig: ByteSpan; rev: ByteSpan; signals: RuleSignal; unit_id: number;
}
export interface DocumentTape {
  orig_hash: string; rev_hash: string; orig: string; rev: string;
  segments: Array<{ change_id: number | null; orig_gap: ByteSpan | null; rev_gap: ByteSpan | null; orig_span: ByteSpan | null; rev_span: ByteSpan | null }>;
  tail_orig: ByteSpan; tail_rev: ByteSpan; changes: Change[];
  structural_changes?: StructuralChange[];
}
export interface DocMeta {
  title: string; ext: DocExt; origDocxBytes: Uint8Array | null; revDocxBytes: Uint8Array | null;
  origFileHash?: string; revFileHash?: string; isBuiltInSample: boolean;
}

export const decisionTag = (d: Decision): 'Pending' | 'Accepted' | 'Rejected' | 'PartialRevert' | 'Edited' =>
  typeof d === 'string' ? d : 'PartialRevert' in d ? 'PartialRevert' : 'Edited';
export const isResolved = (d: Decision): boolean =>
  d !== 'Pending' && (typeof d === 'string' || 'Edited' in d || d.pending?.length === 0);
export const pendingUsesRevisionByDefault = (signals: Change['signals']): boolean =>
  signals.adoption === 'Typography' && !signals.sniper_folded;
export const pendingWording = (c: Change, d: Decision): boolean =>
  d === 'Pending' && c.signals.adoption === 'Keep' && !c.signals.sniper_folded
  && c.signals.tier === 'SurfaceCopyedit' && !c.signals.reverted_before;
// A partial verdict can have both explicitly kept and unresolved fragments.
export function reviewStatus(c: Change, decision: Decision) {
  if (decision === 'Pending') {
    if (pendingUsesRevisionByDefault(c.signals)) return 'automatic';
    return pendingWording(c, decision) ? 'wording' : 'review';
  }
  return decisionTag(decision);
}
export function needsReview(c: Change, d: Decision): boolean {
  const status = reviewStatus(c, d);
  return status === 'review' || (status === 'PartialRevert' && pendingParts(d,c) > 0);
}
// A fresh audit can withdraw a proof but never upgrade an older saved round.
export const typographyIds = (tape: DocumentTape): number[] =>
  tape.changes.filter((c) => pendingUsesRevisionByDefault(c.signals)).map((c) => c.id);
export function restrictRestoredProofs(tape: DocumentTape, savedIds?: number[]): void {
  const known = new Set(savedIds);
  for (const c of tape.changes) {
    if (pendingUsesRevisionByDefault(c.signals) && !known.has(c.id)) c.signals.adoption = null;
  }
}

export async function confirmedWording(
  tape: DocumentTape, decisions: Decision[], confirm: (count: number) => Promise<boolean>,
): Promise<number[]> {
  const targets = () => tape.changes.filter((c) => pendingWording(c, decisions[c.id]));
  const batch = targets();
  if (!batch.length || !await confirm(batch.length)) return [];
  const current = targets();
  if (current.length !== batch.length || current.some((c, i) => c !== batch[i])) return [];
  return batch.map((c) => c.id);
}

export const revertedIdsOf = (d: Decision, total: number): number[] =>
  d === 'Rejected' ? Array.from({ length: total }, (_, i) => i) : typeof d === 'object' && 'PartialRevert' in d ? d.PartialRevert : [];
export const resolveChangeText = (
  c: Pick<Change, 'signals'>, origText: string, revText: string, dec: Decision,
  applyPartial: (o: string, r: string, d: AtomicDelta[], ids: number[]) => string,
  readOnly = false,
): string => {
  if (readOnly) return revText;
  if (dec === 'Rejected') return origText;
  if (dec === 'Accepted') return revText;
  if (dec === 'Pending') return pendingUsesRevisionByDefault(c.signals) ? revText : origText;
  if ('Edited' in dec) return dec.Edited;
  if (!dec.edits) return applyPartial(origText, revText, c.signals.deltas, dec.PartialRevert);
  // Atomic offsets are UTF-8 byte positions in the received sentence.
  const bytes = new TextEncoder().encode(revText);
  const decoder = new TextDecoder();
  let out = '', pos = 0;
  for (const delta of c.signals.deltas) {
    out += decoder.decode(bytes.subarray(pos, delta.rev_start));
    out += dec.PartialRevert.includes(delta.id) ? delta.orig_text : dec.edits[delta.id] ?? delta.rev_text;
    pos = delta.rev_end;
  }
  return out + decoder.decode(bytes.subarray(pos));
};

declare global {
  interface Window {
    showSaveFilePicker?: (opts?: { suggestedName?: string; types?: Array<{ description?: string; accept: Record<string, string[]> }> }) => Promise<SkillFileHandle>;
  }
}

// PartialRevert is the safe projection. Only the pending subset can be released at checkout.
export function partialChoice(previous: Decision, ids: number[], total: number): Decision {
  const edits = typeof previous === 'object' && 'PartialRevert' in previous ? previous.edits : undefined;
  if (edits) {
    const kept = Object.fromEntries(Object.entries(edits).filter(([i]) => !ids.includes(Number(i))));
    if (Object.keys(kept).length) return { PartialRevert: ids, pending: ids.filter(i => typeof previous === 'object' && 'PartialRevert' in previous && previous.pending?.includes(i)), edits: kept };
  }
  if (!ids.length) return 'Accepted';
  if (previous === 'Pending' && ids.length === total) return 'Rejected';
  const pending = previous === 'Pending' ? ids : typeof previous === 'object' && 'PartialRevert' in previous
    ? ids.filter(id => previous.pending?.includes(id)) : [];
  if (ids.length === total && !pending.length) return 'Rejected';
  if (pending.length === total) return 'Pending';
  return { PartialRevert: ids, pending };
}

export function editFragment(d: Decision, id: number, value: string, total: number): Decision {
  const partial = typeof d === 'object' && 'PartialRevert' in d ? d : undefined;
  const ids = (d === 'Pending' ? revertedIdsOf('Rejected', total) : revertedIdsOf(d,total)).filter(i => i !== id);
  return { PartialRevert: ids, pending: d === 'Pending' ? ids : ids.filter(i => partial?.pending?.includes(i)),
    edits: { ...partial?.edits, [id]: value } };
}

// Keeping one original is independent of adopting any of the other parts.
export function toggleKeep(d: Decision, id: number, total: number): Decision {
  const ids = d === 'Pending' ? revertedIdsOf('Rejected', total) : revertedIdsOf(d, total);
  if (!ids.includes(id)) return d;
  const open = d === 'Pending' ? ids : typeof d === 'object' && 'PartialRevert' in d ? d.pending ?? [] : [];
  const pending = open.includes(id) ? open.filter(i => i !== id) : [...open,id].sort((a,b) => a-b);
  if (pending.length === total) return 'Pending';
  if (ids.length === total && !pending.length) return 'Rejected';
  if (typeof d === 'object' && 'PartialRevert' in d && d.edits) return { ...d, pending };
  return { PartialRevert: ids, pending };
}

export function projectDecision(d: Decision, policy: PendingPolicy | 'history'): Decision {
  if (d === 'Pending' && policy === 'revised') return 'Accepted';
  if (typeof d !== 'object' || !('PartialRevert' in d)) return d;
  const ids = policy === 'revised' || policy === 'history'
    ? d.PartialRevert.filter(id => !d.pending?.includes(id)) : d.PartialRevert;
  if (policy !== 'history' && d.edits) return { PartialRevert: ids, edits: d.edits };
  return ids.length ? { PartialRevert: ids } : policy === 'history' ? 'Pending' : 'Accepted';
}

export const pendingParts = (d: Decision, c: Change): number =>
  d === 'Pending' ? Number(!pendingUsesRevisionByDefault(c.signals))
    : typeof d === 'object' && 'PartialRevert' in d ? d.pending?.length ?? 0 : 0;

export interface PriorClaim {
  original: string; received: string; settled: string; refusedText: string; rejected: string[];
  paragraph: number | null; kinds: RiskKind[]; context: string; facts?: Fact[];
}
export interface Delivery {
  origin: { roundNum: number; parentKey: string | null; rules: string; algorithm: string };
  textDigest: string; wordDigest: string | null;
  typographyIds: number[];
  text: string; word: Uint8Array | null; policy: PendingPolicy; notes: Record<string, string>;
  decisions: Decision[]; claims: PriorClaim[];
}
