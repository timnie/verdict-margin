import { tr } from './i18n';
import {
  decisionTag, pendingUsesRevisionByDefault, revertedIdsOf,
  type AtomicDelta, type Change, type Decision, type Locale,
} from './types';

export interface HighlightSpan {
  start: number;
  end: number;
  kind: AtomicDelta['kind'];
}

export interface TextSegment {
  text: string;
  highlight?: AtomicDelta['kind'];
}

export interface EvidenceWindow {
  segments: TextSegment[];
  truncated: boolean;
}

export interface AnchoredDelta {
  delta: AtomicDelta;
  start: number;
  end: number;
}

export function locateDeltaSpans(
  text: string,
  deltas: AtomicDelta[],
  side: 'orig' | 'rev',
  skipIds?: Set<number>,
): HighlightSpan[] {
  if (!text || deltas.length === 0) return [];
  const spans: HighlightSpan[] = [];
  let cursor = 0;
  for (const d of deltas) {
    if (skipIds?.has(d.id)) continue;
    const needle = side === 'orig'
      ? (d.kind === 'Insert' ? '' : d.orig_text)
      : (d.kind === 'Delete' ? '' : d.rev_text);
    if (!needle) continue;
    const idx = text.indexOf(needle, cursor);
    if (idx < 0) continue;
    spans.push({ start: idx, end: idx + needle.length, kind: d.kind });
    cursor = idx + needle.length;
  }
  return spans;
}

export function anchorUnifiedDeltas(origText: string, revText: string, deltas: AtomicDelta[]): AnchoredDelta[] | null {
  if (!origText || !revText || deltas.length === 0) return null;
  const out: AnchoredDelta[] = [];
  let oCursor = 0;
  let rCursor = 0;
  for (const d of deltas) {
    if (d.kind === 'Delete' || d.kind === 'Replace') {
      if (!d.orig_text) return null;
      const oIdx = origText.indexOf(d.orig_text, oCursor);
      if (oIdx < 0) return null;
      const prefix = origText.slice(oCursor, oIdx);
      if (prefix) {
        const pIdx = revText.indexOf(prefix, rCursor);
        if (pIdx >= 0) rCursor = pIdx + prefix.length;
      }
      if (d.kind === 'Replace' && d.rev_text) {
        const rIdx = revText.indexOf(d.rev_text, rCursor);
        if (rIdx >= 0) rCursor = rIdx + d.rev_text.length;
      }
      out.push({ delta: d, start: oIdx, end: oIdx + d.orig_text.length });
      oCursor = oIdx + d.orig_text.length;
    } else {
      // Pure Insert: anchor by matching the unchanged text between rCursor and this insert in origText
      if (!d.rev_text) return null;
      const rIdx = revText.indexOf(d.rev_text, rCursor);
      if (rIdx < 0) return null;
      const between = revText.slice(rCursor, rIdx);
      if (between) {
        const bIdx = origText.indexOf(between, oCursor);
        if (bIdx < 0) return null;
        oCursor = bIdx + between.length;
      }
      out.push({ delta: d, start: oCursor, end: oCursor });
      rCursor = rIdx + d.rev_text.length;
    }
  }
  return out.length === deltas.length ? out : null;
}

export function canUseUnifiedDiff(origText: string, revText: string, deltas: AtomicDelta[], decision: Decision): AnchoredDelta[] | null {
  if (decisionTag(decision) === 'Edited') return null;
  if (!origText || !revText || deltas.length === 0 || deltas.length > 5) return null;
  const anchored = anchorUnifiedDeltas(origText, revText, deltas);
  if (!anchored) return null;
  const changedChars = deltas.reduce((n, d) => n + Math.max(d.orig_text.length, d.rev_text.length), 0);
  const ratio = changedChars / Math.max(origText.length, revText.length, 1);
  if (ratio > 0.48) return null;
  return anchored;
}

function sliceWithHighlights(text: string, from: number, to: number, spans: HighlightSpan[]): TextSegment[] {
  const segs: TextSegment[] = [];
  let pos = from;
  for (const sp of spans) {
    if (sp.end <= from || sp.start >= to) continue;
    const s = Math.max(from, sp.start);
    const e = Math.min(to, sp.end);
    if (s > pos) segs.push({ text: text.slice(pos, s) });
    if (e > s) segs.push({ text: text.slice(s, e), highlight: sp.kind });
    pos = Math.max(pos, e);
  }
  if (pos < to) segs.push({ text: text.slice(pos, to) });
  return segs;
}

function clampWindow(centerStart: number, centerEnd: number, budget: number, len: number): [number, number] {
  const spanLen = centerEnd - centerStart;
  if (spanLen >= budget) return [centerStart, Math.min(len, centerStart + budget)];
  const pad = Math.floor((budget - spanLen) / 2);
  let start = Math.max(0, centerStart - pad);
  let end = Math.min(len, start + budget);
  if (end - start < budget) start = Math.max(0, end - budget);
  return [start, end];
}

export function buildEvidenceWindow(
  text: string,
  spans: HighlightSpan[],
  maxLen = 64,
  expanded = false,
): EvidenceWindow {
  const truncated = text.length > maxLen;
  if (!truncated || expanded) {
    return { segments: sliceWithHighlights(text, 0, text.length, spans), truncated };
  }
  const compactBudget = Math.min(maxLen, 52);
  if (spans.length === 0) {
    return { segments: [{ text: `${text.slice(0, compactBudget)}…` }], truncated: true };
  }
  const first = spans[0];
  const last = spans[spans.length - 1];
  if (last.end - first.start <= compactBudget - 10) {
    const [s, e] = clampWindow(first.start, last.end, compactBudget, text.length);
    const segs = sliceWithHighlights(text, s, e, spans);
    if (s > 0) segs.unshift({ text: '…' });
    if (e < text.length) segs.push({ text: '…' });
    return { segments: segs, truncated: true };
  }
  const half = Math.max(20, Math.floor((compactBudget - 4) / 2));
  const [s1, e1] = clampWindow(first.start, first.end, half, text.length);
  const [s2, e2] = clampWindow(last.start, last.end, half, text.length);
  if (e1 + 4 >= s2) {
    const end = Math.min(text.length, Math.max(e2, s1 + compactBudget));
    const segs = sliceWithHighlights(text, s1, end, spans);
    if (s1 > 0) segs.unshift({ text: '…' });
    if (end < text.length) segs.push({ text: '…' });
    return { segments: segs, truncated: true };
  }
  const segs: TextSegment[] = [];
  if (s1 > 0) segs.push({ text: '…' });
  segs.push(...sliceWithHighlights(text, s1, e1, spans));
  segs.push({ text: ' … ' });
  segs.push(...sliceWithHighlights(text, s2, e2, spans));
  if (e2 < text.length) segs.push({ text: '…' });
  return { segments: segs, truncated: true };
}

function computeWindowRanges(len: number, anchored: AnchoredDelta[], maxLen: number, expanded: boolean): { ranges: Array<[number, number]>; truncated: boolean } {
  const truncated = len > maxLen;
  if (!truncated || expanded) return { ranges: [[0, len]], truncated };
  const budget = Math.min(maxLen, 56);
  const first = anchored[0];
  const last = anchored[anchored.length - 1];
  if (last.end - first.start <= budget - 10) {
    return { ranges: [clampWindow(first.start, last.end, budget, len)], truncated: true };
  }
  const half = Math.max(22, Math.floor((budget - 4) / 2));
  const [s1, e1] = clampWindow(first.start, first.end, half, len);
  const [s2, e2] = clampWindow(last.start, last.end, half, len);
  if (e1 + 4 >= s2) return { ranges: [[s1, Math.min(len, Math.max(e2, s1 + budget))]], truncated: true };
  return { ranges: [[s1, e1], [s2, e2]], truncated: true };
}

function appendHighlightedLine(
  parent: HTMLElement,
  label: string,
  text: string,
  fallback: string,
  deltas: AtomicDelta[],
  side: 'orig' | 'rev',
  expanded: boolean,
  skipIds?: Set<number>,
  disableHighlight = false,
  exportTag?: string,
): boolean {
  const lbl = document.createElement('span');
  lbl.className = 'diff-label';
  lbl.textContent = `${label}：`;
  parent.appendChild(lbl);
  if (exportTag) {
    const tag = document.createElement('span');
    tag.className = 'diff-export-tag';
    tag.textContent = exportTag;
    parent.appendChild(tag);
  }
  if (!text) {
    parent.append(fallback);
    return false;
  }
  const spans = disableHighlight ? [] : locateDeltaSpans(text, deltas, side, skipIds);
  const win = buildEvidenceWindow(text, spans, 64, expanded);
  for (const seg of win.segments) {
    if (!seg.highlight) {
      parent.append(seg.text);
      continue;
    }
    const mark = document.createElement(side === 'orig' ? 'del' : 'ins');
    mark.className = side === 'orig' ? 'diff-mark diff-mark-del' : 'diff-mark diff-mark-ins';
    mark.dataset.deltaKind = seg.highlight;
    mark.textContent = seg.text;
    parent.appendChild(mark);
  }
  return win.truncated;
}

function deltaSummary(d: AtomicDelta): string {
  if (d.kind === 'Delete') return `-${d.orig_text}`;
  if (d.kind === 'Insert') return `+${d.rev_text}`;
  return `${d.orig_text} → ${d.rev_text}`;
}

export function buildCompactUnifiedSnippet(origText: string, revText: string, deltas: AtomicDelta[], maxLen = 76): HTMLElement {
  const p = document.createElement('p');
  p.className = 'group-occ-text';
  const anchored = anchorUnifiedDeltas(origText, revText, deltas);
  if (!anchored) {
    const clip = (s: string) => (s.length <= maxLen ? s : `${s.slice(0, maxLen)}…`);
    p.textContent = clip(revText || origText);
    return p;
  }
  const { ranges } = computeWindowRanges(origText.length, anchored, maxLen, false);
  ranges.forEach(([from, to], ri) => {
    if (ri > 0) p.append(' … ');
    else if (from > 0) p.append('…');
    let pos = from;
    for (const a of anchored) {
      if (a.end < from || a.start > to) continue;
      if (a.start > pos) p.append(origText.slice(pos, a.start));
      if (a.delta.orig_text) {
        const del = document.createElement('del');
        del.className = 'diff-mark diff-mark-del';
        del.dataset.deltaKind = a.delta.kind;
        del.textContent = a.delta.orig_text;
        p.appendChild(del);
      }
      if (a.delta.rev_text) {
        const ins = document.createElement('ins');
        ins.className = 'diff-mark diff-mark-ins';
        ins.dataset.deltaKind = a.delta.kind;
        ins.textContent = a.delta.rev_text;
        p.appendChild(ins);
      }
      pos = Math.max(pos, a.end);
    }
    if (pos < to) p.append(origText.slice(pos, to));
    if (ri === ranges.length - 1 && to < origText.length) p.append('…');
  });
  return p;
}

export function buildEvidenceDiffBox(opts: {
  change: Change;
  decision: Decision;
  origText: string;
  revText: string;
  revShown: string;
  origClass: string;
  revClass: string;
  locale: Locale;
  exportSide?: 'orig' | 'rev';
  onLocateDelta?: (deltaId: number) => void;
  onStartEdit?: () => void;
}): HTMLElement {
  const box = document.createElement('div');
  box.className = 'inline-diff';
  const tag = decisionTag(opts.decision);
  const deltas = opts.change.signals.deltas;
  const anchored = canUseUnifiedDiff(opts.origText, opts.revText, deltas, opts.decision);
  const skipRevIds = tag === 'PartialRevert' ? new Set(revertedIdsOf(opts.decision, deltas.length)) : undefined;
  const disableRevHighlight = tag === 'Edited';
  const exportLabel = tr(opts.locale, 'exportKeepsShort');

  let expanded = false;
  let splitMode = !anchored;

  const paintUnified = (): boolean => {
    if (!anchored) return false;
    const p = document.createElement('p');
    p.className = 'unified-diff-prose';
    const revertedSet = new Set(revertedIdsOf(opts.decision, deltas.length));
    const isPendingOrig = tag === 'Pending' && !pendingUsesRevisionByDefault(opts.change.signals);
    const { ranges, truncated } = computeWindowRanges(opts.origText.length, anchored, 72, expanded);
    ranges.forEach(([from, to], ri) => {
      if (ri > 0) p.append(' … ');
      else if (from > 0) p.append('…');
      let pos = from;
      for (const a of anchored) {
        if (a.end < from || a.start > to) continue;
        if (a.start > pos) p.append(opts.origText.slice(pos, a.start));
        const d = a.delta;
        const isReverted = revertedSet.has(d.id);
        const stateMode = tag === 'Pending'
          ? (isPendingOrig ? 'pending-orig' : 'pending-rev')
          : tag === 'PartialRevert'
            ? (isReverted ? 'partial-orig' : 'adopted-rev')
            : (isReverted ? 'kept-orig' : 'adopted-rev');
        const holder = opts.onLocateDelta ? document.createElement('button') : document.createElement('span');
        holder.className = 'inline-delta-chip';
        holder.dataset.deltaId = String(d.id);
        holder.dataset.deltaState = stateMode;
        if (holder instanceof HTMLButtonElement) {
          holder.type = 'button';
          holder.setAttribute('aria-label', tr(opts.locale, 'locateEvidenceAria', deltaSummary(d)));
          holder.addEventListener('click', (e) => {
            e.stopPropagation();
            holder.classList.remove('is-located');
            void holder.offsetWidth;
            holder.classList.add('is-located');
            opts.onLocateDelta?.(d.id);
          });
        }
        if (d.orig_text) {
          const del = document.createElement('del');
          del.className = 'diff-mark diff-mark-del';
          del.dataset.deltaKind = d.kind;
          del.textContent = d.orig_text;
          holder.appendChild(del);
        }
        if (d.rev_text) {
          const ins = document.createElement('ins');
          ins.className = 'diff-mark diff-mark-ins';
          ins.dataset.deltaKind = d.kind;
          ins.textContent = d.rev_text;
          holder.appendChild(ins);
        }
        p.appendChild(holder);
        pos = Math.max(pos, a.end);
      }
      if (pos < to) p.append(opts.origText.slice(pos, to));
      if (ri === ranges.length - 1 && to < opts.origText.length) p.append('…');
    });
    box.appendChild(p);
    return truncated;
  };

  const paintSplit = (): boolean => {
    const origP = document.createElement('p');
    origP.className = opts.origClass;
    const revP = document.createElement('p');
    revP.className = opts.revClass;
    const origTrunc = appendHighlightedLine(
      origP, tr(opts.locale, 'origTag'), opts.origText, tr(opts.locale, 'insertedMarker'),
      deltas, 'orig', expanded, undefined, false,
      opts.exportSide === 'orig' ? exportLabel : undefined,
    );
    const revTrunc = appendHighlightedLine(
      revP, tr(opts.locale, 'revTag'), opts.revShown, tr(opts.locale, 'deletedMarker'),
      deltas, 'rev', expanded, skipRevIds, disableRevHighlight,
      opts.exportSide === 'rev' ? exportLabel : undefined,
    );
    box.append(origP, revP);
    return origTrunc || revTrunc;
  };

  const paint = (): void => {
    box.replaceChildren();
    box.dataset.diffMode = splitMode ? 'split' : 'unified';
    const truncated = splitMode ? paintSplit() : paintUnified();
    if (truncated || anchored || opts.onStartEdit) {
      const foot = document.createElement('div');
      foot.className = 'diff-foot-bar';
      if (truncated) {
        const toggle = document.createElement('button');
        toggle.type = 'button';
        toggle.className = 'rail-link diff-expand-btn';
        toggle.setAttribute('aria-expanded', String(expanded));
        toggle.textContent = tr(opts.locale, expanded ? 'collapseFullText' : 'expandFullText');
        toggle.addEventListener('click', (e) => {
          e.stopPropagation();
          expanded = !expanded;
          paint();
          const nextToggle = box.querySelector<HTMLButtonElement>('.diff-expand-btn');
          nextToggle?.focus({ preventScroll: true });
        });
        foot.appendChild(toggle);
      }
      if (anchored) {
        const modeBtn = document.createElement('button');
        modeBtn.type = 'button';
        modeBtn.className = 'rail-link diff-mode-btn';
        modeBtn.textContent = tr(opts.locale, splitMode ? 'viewUnifiedDiff' : 'viewSplitDiff');
        modeBtn.addEventListener('click', (e) => {
          e.stopPropagation();
          splitMode = !splitMode;
          paint();
          const nextMode = box.querySelector<HTMLButtonElement>('.diff-mode-btn');
          nextMode?.focus({ preventScroll: true });
        });
        foot.appendChild(modeBtn);
      }
      if (opts.onStartEdit) {
        const editBtn = document.createElement('button');
        editBtn.type = 'button';
        editBtn.className = 'rail-link diff-edit-btn';
        editBtn.dataset.editTrigger = 'true';
        const label = tr(opts.locale, 'editShort');
        const ns = 'http://www.w3.org/2000/svg';
        const svg = document.createElementNS(ns, 'svg');
        svg.setAttribute('class', 'diff-edit-icon');
        svg.setAttribute('viewBox', '0 0 16 16');
        svg.setAttribute('width', '12.5');
        svg.setAttribute('height', '12.5');
        svg.setAttribute('fill', 'none');
        svg.setAttribute('stroke', 'currentColor');
        svg.setAttribute('stroke-width', '1.55');
        svg.setAttribute('stroke-linecap', 'round');
        svg.setAttribute('stroke-linejoin', 'round');
        svg.setAttribute('aria-hidden', 'true');
        const path = document.createElementNS(ns, 'path');
        path.setAttribute('d', 'M11.2 2.8a1.55 1.55 0 0 1 2.2 2.2L6 12.4 2.75 13.25 3.6 10l7.6-7.2z');
        svg.appendChild(path);
        editBtn.append(svg, document.createTextNode(label));
        editBtn.addEventListener('click', (e) => {
          e.stopPropagation();
          opts.onStartEdit?.();
        });
        foot.appendChild(editBtn);
      }
      box.appendChild(foot);
    }
  };

  paint();
  return box;
}
