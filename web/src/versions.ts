import { contentDigest, applyPartialRevert, cleanDraft, rescanSentence, Utf8TapeView } from './engine';
import { typographyIds, projectDecision, resolveChangeText, type Decision, type Delivery, type DocumentTape,
  type Change, type PendingPolicy, type PriorClaim } from './types';

export const filterValidApprovedNotes = (tape: DocumentTape, saved?: Record<string, string>): Record<string, string> => {
  const out: Record<string, string> = {};
  if (!saved) return out;
  for (const sc of tape.structural_changes ?? []) {
    if (sc.patchable && saved[sc.id] === sc.rev_text) out[sc.id] = sc.rev_text;
  }
  return out;
};

interface WorkingRound {
  tape: DocumentTape; decisions: Decision[]; approvedNotes: Record<string,string>; delivery?: Delivery;
}

export function unchanged(r: WorkingRound, d: Delivery): boolean {
  return JSON.stringify(typographyIds(r.tape)) === JSON.stringify(d.typographyIds) &&
    JSON.stringify(r.decisions) === JSON.stringify(d.decisions) &&
    JSON.stringify(filterValidApprovedNotes(r.tape, r.approvedNotes)) === JSON.stringify(d.notes);
}

export function baselineChoices(r: WorkingRound, buildCurrent: () => Delivery): [Delivery, Delivery?] {
  const last = r.delivery;
  if (last && unchanged(r, last)) return [last];
  const current = buildCurrent();
  if (!last || (last.text === current.text && JSON.stringify(last.notes) === JSON.stringify(current.notes))) return [current];
  return [last, current];
}

export function newCombinationRisks(c: Change, original: string, settled: string) {
  const next = rescanSentence(original, settled);
  const prev = c.signals;
  const added = next.kinds.filter(k => k !== 'SurfaceCopyedit' && !prev.kinds.includes(k));
  // Compare local witnesses too. A partial choice can introduce a third value
  // or a different assignment even when the broad category stays unchanged.
  for (const k of next.kinds) {
    if (added.includes(k)) continue;
    if (k === 'NumberChanged' && next.numbers_added?.some(n => !prev.numbers_added?.includes(n))) added.push(k);
    if (k === 'RelationChanged' && next.facts?.some(f =>
      ['Binding','Comparison','Unit','Severity','Effect','TimeOrder','Membership','Collaboration','Extremum','Population','Denominator','Numerator','Ratio'].includes(f.kind)
      && !prev.facts?.some(p => p.kind === f.kind && p.before === f.before && p.after === f.after))) added.push(k);
  }
  return added;
}

function neighborhood(paragraphs: string[], index: number | null, sentence: string): string {
  if (index === null || !sentence || !paragraphs[index]?.includes(sentence)) return '';
  // Check the whole adjacent paragraphs. A changed study population at the
  // beginning of a long paragraph can invalidate an otherwise exact repeat.
  return contentDigest(JSON.stringify([paragraphs[index - 1], paragraphs[index].replace(sentence, ''), paragraphs[index + 1]]));
}

export function finalize(tape: DocumentTape, decisions: Decision[], original: Uint8Array | null,
  policy: PendingPolicy, notes: Record<string,string>,
  round: Pick<Delivery['origin'],'roundNum'|'parentKey'> = {roundNum:1,parentKey:null}, rules: object = {}): Delivery {
  const { text, word } = cleanDraft(tape, decisions, original, policy, notes);
  const view = new Utf8TapeView(tape);
  const claims: PriorClaim[] = [];
  const paragraphs = text.split('\n\n');
  for (const c of tape.changes) {
    const d = decisions[c.id];
    const explicit = projectDecision(d, 'history');
    if (explicit !== 'Rejected' && !(typeof explicit === 'object' && 'PartialRevert' in explicit)) continue;
    const received = view.rev(c.rev);
    const rejected = explicit === 'Rejected' ? [received]
      : explicit.PartialRevert.map(i => c.signals.deltas[i].rev_text);
    if (!rejected.length) continue;
    const orig = view.orig(c.orig);
    const settled = resolveChangeText(c, orig, received, projectDecision(d, policy), applyPartialRevert);
    const paragraph = c.orig.paragraph;
    // Compare only the refused parts. An accepted number or a pending hedge
    // in the same sentence must not become evidence of a prior refusal.
    const refusedText = typeof d === 'object' && 'PartialRevert' in d
      ? resolveChangeText(c, orig, received, { PartialRevert: policy === 'revised' ? [] : d.pending ?? [], edits: d.edits }, applyPartialRevert)
      : received;
    const { kinds, facts } = rescanSentence(settled, refusedText);
    claims.push({ original: orig, received, settled, refusedText, rejected, paragraph, kinds, facts,
      context: neighborhood(paragraphs, paragraph, settled) });
  }
  return {
    origin: { ...round, algorithm: 'ad-core/relations-4', rules: contentDigest(JSON.stringify(rules)) },
    textDigest: contentDigest(text), wordDigest: word && contentDigest(word),
    typographyIds: typographyIds(tape), text, word, policy, notes: { ...notes }, decisions: structuredClone(decisions), claims };
}

// Evidence only. Never write a verdict, change eligibility or seed a rule from a match.
export function matchPrevious(tape: DocumentTape, claims: PriorClaim[]): void {
  if (!claims.length && !tape.changes.some(c => c.prior)) return;
  const view = new Utf8TapeView(tape);
  const revised = tape.rev.split('\n\n');
  const paragraphs = tape.orig.split('\n\n');
  const byText = new Map<string, PriorClaim[]>();
  for (const claim of claims) {
    const list = byText.get(claim.settled) ?? [];
    list.push(claim);
    byText.set(claim.settled, list);
  }
  for (const c of tape.changes) {
    delete c.prior;
    const orig = view.orig(c.orig);
    const rev = view.rev(c.rev);
    const candidates = byText.get(orig) ?? [];
    const matches = candidates.filter(p => {
      if (p.refusedText === rev) return true;
      if (!orig) return false;
      const recurring = p.facts?.some(f => !f.kind.startsWith('Same') && c.signals.facts?.some(
        next => next.kind === f.kind && next.before === f.before && next.after === f.after));
      return recurring || p.rejected.some(s => s.length >= 2 && !orig.includes(s) && rev.includes(s))
        || p.kinds.some(k => ['CertaintyAdded','CausalUpgrade','HedgeRemoved','NegationFlip'].includes(k)
          && c.signals.kinds.includes(k));
    });
    if (!matches.length) continue;
    const claim = matches.find(p => p.paragraph === c.orig.paragraph) ?? matches[0];
    const unique = orig && tape.orig.indexOf(orig) === tape.orig.lastIndexOf(orig)
      && rev && tape.rev.indexOf(rev) === tape.rev.lastIndexOf(rev);
    const exact = Boolean(unique && matches.length === 1 && claim.refusedText === rev && claim.context &&
      claim.paragraph === c.orig.paragraph && claim.context === neighborhood(paragraphs, c.orig.paragraph, orig)
      && claim.context === neighborhood(revised, c.rev.paragraph, rev));
    const contextChanged = Boolean(unique && claim.context && claim.refusedText === rev && !exact &&
      (claim.context !== neighborhood(paragraphs,c.orig.paragraph,orig) ||
       claim.context !== neighborhood(revised,c.rev.paragraph,rev)));
    c.prior = { claim, exact, contextChanged };
  }
}
