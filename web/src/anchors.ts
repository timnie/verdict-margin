import type { Decision, DocumentTape, SavedRound } from './types';

// Offsets refer to the exact pair of normalized texts already stored in the round.
// Together they identify both passages and their entire context, including repeated
// sentences and the empty side of insertions. Never use these keys across text pairs.
export function alignmentKeys(tape: DocumentTape): string[] {
  return tape.changes.map(({kind, orig, rev, signals, in_toc}) => JSON.stringify([
    kind, orig.paragraph, orig.start, orig.end, rev.paragraph, rev.start, rev.end, !!in_toc,
    signals.deltas.map(d => [d.id, d.kind, d.orig_start, d.orig_end, d.rev_start, d.rev_end]),
  ]));
}

function uniqueIndices(keys: string[]): Map<string, number> {
  const positions = new Map<string, number>();
  keys.forEach((key, i) => positions.set(key, positions.has(key) ? -1 : i));
  return positions;
}

export function restoreChoices(tape: DocumentTape, keys: string[], saved: Pick<SavedRound,
  'history' | 'typographyIds' | 'origText' | 'revText' | 'alignmentKeys' | 'decisions' | 'notes' | 'allowedOnce' | 'recordedDecisions'>) {
  const exact = saved.origText === tape.orig && saved.revText === tape.rev;
  const old = uniqueIndices(exact ? saved.alignmentKeys ?? [] : []);
  const current = uniqueIndices(keys);
  const notes: Record<number,string> = {};
  const allowedOnce = new Set<number>();
  const allowed = new Set(saved.allowedOnce);
  const recordedDecisions: Decision[] = [];
  const matched = new Set<number>();
  const proofs = new Set(saved.typographyIds);
  const typographyIds: number[] = [];
  const decisions = keys.map((key, i): Decision => {
    const from = old.get(key) ?? -1;
    if (from < 0 || current.get(key) !== i || !saved.decisions[from]) {
      recordedDecisions.push('Pending');
      return 'Pending';
    }
    const d = saved.decisions[from];
    if (typeof d === 'object' && 'PartialRevert' in d) {
      const ids = d.PartialRevert;
      const open = d.pending ?? ids;
      const edits = Object.entries(d.edits ?? {});
      if (edits.some(([id,text]) => !tape.changes[i].signals.deltas[Number(id)] || ids.includes(Number(id)) || typeof text !== 'string') ||
          (!ids.length && !edits.length) || new Set(ids).size !== ids.length ||
          ids.some(id => tape.changes[i].signals.deltas[id]?.id !== id) ||
          new Set(open).size !== open.length || open.some(id => !ids.includes(id))) {
        recordedDecisions.push('Pending');
        return 'Pending';
      }
    }
    matched.add(from);
    if (proofs.has(from)) typographyIds.push(i);
    if (saved.notes?.[from] !== undefined) notes[i] = saved.notes[from];
    if (allowed.has(from)) allowedOnce.add(i);
    recordedDecisions.push(saved.recordedDecisions?.[from] ?? 'Pending');
    return typeof d === 'object' && 'PartialRevert' in d && !d.pending
      ? { ...d, pending: d.PartialRevert } : d;
  });
  const history = [...saved.history ?? []];
  const unmatched = saved.decisions.flatMap((d,i) => !matched.has(i) && (d !== 'Pending' ||
    saved.notes?.[i] || allowed.has(i) || (saved.recordedDecisions?.[i] ?? 'Pending') !== 'Pending') ? [i] : []);
  if (unmatched.length) {
    const { origText, revText, alignmentKeys, decisions, notes, allowedOnce, recordedDecisions } = saved;
    history.push({ origText, revText, alignmentKeys, decisions, notes, allowedOnce, recordedDecisions, unmatched });
  }
  return { decisions, recordedDecisions, notes, allowedOnce, history, typographyIds };
}
