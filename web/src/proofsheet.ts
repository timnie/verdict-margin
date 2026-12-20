import { applyPartialRevert, Utf8TapeView } from './engine';
import { buildEvidenceDiffBox, buildEvidenceWindow, locateDeltaSpans } from './evidence';
import { tr, type TextKey } from './i18n';
import { newCombinationRisks } from './versions';
import {
  decisionTag, editFragment, isResolved, partialChoice, pendingParts, pendingUsesRevisionByDefault,
  resolveChangeText, revertedIdsOf, toggleKeep,
  type AtomicDelta, type Change, type Decision, type DocumentTape, type Locale, type RiskKind,
  type RiskTier, type StructuralChange, type StructuralPartKind,
} from './types';

export interface ProofsheetCallbacks {
  onSelect: (cid: number, scroll?: boolean) => void;
  onDecide: (cid: number, dec: Decision) => void;
  onBatchDecide: (cids: number[], dec: Decision, group?: number[]) => void;
  onUndo: (cid: number) => void;
  onContinue: () => void;
  onNextPending: (cid: number) => void;
  onApplyPartial: (cid: number, adoptedDeltaIds: number[]) => void;
  onCommitEdit: (cid: number, text: string) => void;
  onSetNote: (cid: number, note: string) => void;
  onAllowThisRound: (cid: number) => void;
  onFalsePositive: (cid: number) => void;
  onPinBoundary: (text: string) => void;
}

export interface RenderContext {
  round: { roundNum: number; parentKey: string | null };
  tape: DocumentTape; view: Utf8TapeView; decisions: Decision[]; notes: Record<number, string>;
  locale: Locale; activeCid: number | null; justDecidedCids?: Set<number>; justRestoredCids?: Set<number>;
  undone?: { cid: number; prev: Decision };
  focusMode: boolean; xray: boolean; filters: Record<RiskTier, boolean>;
  readOnly?: boolean; cumulMode?: 'final' | 'raw' | null;
}

export function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`missing element #${id}`);
  return el as T;
}

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K, className?: string, ...children: (Node | string | false | null | undefined)[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  if (className) el.className = className;
  for (const child of children) if (child) el.append(child);
  return el;
}

export function btn(className: string, label: string, onClick: (e: MouseEvent) => void, pressed?: boolean): HTMLButtonElement {
  const b = Object.assign(h('button', className, label), { type: 'button', tabIndex: 0 });
  if (pressed !== undefined) b.setAttribute('aria-pressed', String(pressed));
  b.addEventListener('click', onClick);
  return b;
}

const stop = (fn: (e: MouseEvent) => void) => (e: MouseEvent) => { e.stopPropagation(); fn(e); };
const clip = (s: string, max: number): string => (s.length <= max ? s : `${s.slice(0, max)}…`);
const PUNCT_NUM_RE = /^[\s,.;:!?()'"\[\]{}\-–—/，。、；：！？（）“”‘’《》【】·…0-9０-９第零〇一二两三四五六七八九十]+$/;
const SECONDARY_SKIP = new Set<RiskKind>(['SurfaceCopyedit', 'SubstantiveRewrite', 'AiSlop', 'DefensiveHedge']);
const STATE_KEY: Partial<Record<ReturnType<typeof decisionTag>, TextKey>> = {
  Accepted: 'stateAccepted', Rejected: 'stateRejected', PartialRevert: 'statePartial', Edited: 'stateEdited',
};

const spanFrom = (e: Event): HTMLElement | null => {
  const toSpan = (n: Node | null): HTMLElement | null => (n instanceof Element ? n : n?.parentElement ?? null)?.closest<HTMLElement>('.unit-span') ?? null;
  if (e.target instanceof Element && e.target.closest('button, .verdict-card')) return null;
  const direct = toSpan(e.target instanceof Node ? e.target : null);
  if (direct || !(e instanceof MouseEvent)) return direct;
  return toSpan(document.caretPositionFromPoint?.(e.clientX, e.clientY)?.offsetNode
    ?? document.caretRangeFromPoint?.(e.clientX, e.clientY)?.startContainer ?? null);
};

const LEADING_PUNCT_RE = /^[，,、；;：:\s]+/;
export const formatDeltaPill = (d: AtomicDelta): string => {
  if (d.kind === 'Delete') {
    const clean = d.orig_text.replace(LEADING_PUNCT_RE, '') || d.orig_text;
    return `−${clip(clean, 22)}`;
  }
  if (d.kind === 'Insert') {
    const clean = d.rev_text.replace(LEADING_PUNCT_RE, '') || d.rev_text;
    return `+${clip(clean, 22)}`;
  }
  return `${clip(d.orig_text, 16)} → ${clip(d.rev_text, 16)}`;
};

export function displayKindLabel(c: Change, locale: Locale): string {
  const isPunct = c.signals.primary_kind === 'SurfaceCopyedit'
    && c.signals.deltas.length > 0
    && c.signals.deltas.every((d) => (!d.orig_text || PUNCT_NUM_RE.test(d.orig_text)) && (!d.rev_text || PUNCT_NUM_RE.test(d.rev_text)));
  if (isPunct) return tr(locale, 'punctuationNumbering');
  const primary = c.signals.primary_kind;
  const secondary = c.signals.kinds.find((k) => k !== primary && !SECONDARY_SKIP.has(k));
  const sep = locale === 'en' ? ', ' : '、';
  return secondary ? `${tr(locale, primary)}${sep}${tr(locale, secondary)}` : tr(locale, primary);
}

const resolvedTextForChange = (c: Change, view: Utf8TapeView, dec: Decision, readOnly = false): string =>
  resolveChangeText(c, view.orig(c.orig), view.rev(c.rev), dec, applyPartialRevert, readOnly);

export const GROUPABLE_KINDS = new Set<RiskKind>(['AiSlop', 'DefensiveHedge', 'CausalUpgrade', 'HedgeRemoved', 'CertaintyAdded', 'AttributionAdded']);

// Object identity scopes unconfirmed partial-adopt selections and card drawer state.
export const proofDrafts = new WeakMap<Change, Set<number>>();
const partialOpenMap = new WeakMap<Change, boolean>();
const moreOpenMap = new WeakMap<Change, boolean>();
const splitViewMap = new WeakMap<Change, boolean>();

function committedRevertedSet(c: Change, dec: Decision): Set<number> {
  const deltas = c.signals.deltas;
  return new Set(
    dec === 'Pending'
      ? (pendingUsesRevisionByDefault(c.signals) ? [] : deltas.map((d) => d.id))
      : revertedIdsOf(dec, deltas.length),
  );
}

function sameIdSet(a: Set<number>, b: Set<number>): boolean {
  if (a.size !== b.size) return false;
  for (const id of a) if (!b.has(id)) return false;
  return true;
}

export function canShowInlineTracked(c: Change): boolean {
  const deltas = c.signals.deltas;
  if (deltas.length === 0 || deltas.length > 5) return false;
  return deltas.every((d) => d.orig_text.length <= 44 && d.rev_text.length <= 44);
}

export function deltaSemanticCat(d: AtomicDelta, c: Change): 'number' | 'causal' | 'other' {
  const joined = `${d.orig_text} ${d.rev_text}`;
  if (
    /[0-9０-９%]/.test(joined)
    || (c.signals.numbers_added ?? []).some((t) => joined.includes(t))
    || (c.signals.numbers_removed ?? []).some((t) => joined.includes(t))
  ) return 'number';
  if (
    (c.signals.certainty_added ?? []).some((t) => joined.includes(t))
    || (c.signals.hedge_removed ?? []).some((t) => joined.includes(t))
    || /(可能|或许|尚不足|不足以|证明|必然|导致|相关|因果|推断|足以|显著)/.test(joined)
  ) return 'causal';
  return 'other';
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * Renders a manuscript span while preserving the strict invariant:
 * `span.textContent === resolvedText` at all times (so copy & Word export parity hold).
 * Visual proposed insertions use CSS `content: attr(data-rev)` on `::after`.
 */
export function updateSpan(span: HTMLElement, c: Change, ctx: RenderContext): void {
  const dec = ctx.decisions[c.id];
  const tag = decisionTag(dec);
  const isActive = ctx.activeCid === c.id;
  const hasOpen = pendingParts(dec, c) > 0;

  span.dataset.tier = c.signals.tier;
  span.dataset.state = tag;
  span.dataset.sniperFolded = String(Boolean(c.signals.sniper_folded));
  span.classList.toggle('is-active', isActive);
  span.ariaCurrent = isActive ? 'true' : null;
  span.classList.toggle('is-settled', Boolean(ctx.justDecidedCids?.has(c.id)));
  span.classList.toggle('is-restored', Boolean(ctx.justRestoredCids?.has(c.id)));
  span.classList.toggle('is-xray', ctx.xray);

  const differsFromOrig = tag === 'Accepted' || tag === 'Edited' || tag === 'PartialRevert'
    || (tag === 'Pending' && pendingUsesRevisionByDefault(c.signals));
  span.classList.toggle('is-xray-changed', ctx.xray && differsFromOrig);

  const text = ctx.xray ? ctx.view.orig(c.orig) : resolvedTextForChange(c, ctx.view, dec, ctx.readOnly);
  const deltas = c.signals.deltas;
  const partial = typeof dec === 'object' && 'PartialRevert' in dec ? dec : null;
  const inlineTracked = canShowInlineTracked(c);

  if (text) {
    span.removeAttribute('title');
    span.removeAttribute('aria-label');
    span.classList.remove('is-deleted-marker', 'is-pending-insert', 'has-inline-phrases', 'is-inline-tracked');

    let painted = false;
    if (!ctx.xray && !ctx.readOnly && deltas.length > 0 && (dec === 'Pending' || partial)) {
      const committed = committedRevertedSet(c, dec);
      const draftSet = proofDrafts.get(c);
      const undone = ctx.justRestoredCids?.has(c.id) && ctx.undone?.cid === c.id ? ctx.undone.prev : null;
      const marked = document.createDocumentFragment();
      const bytes = partial
        ? (c.rev.start < c.rev.end ? ctx.view.revBytes.subarray(c.rev.start, c.rev.end) : encoder.encode(ctx.view.rev(c.rev)))
        : (!differsFromOrig && c.orig.start < c.orig.end ? ctx.view.origBytes.subarray(c.orig.start, c.orig.end) : encoder.encode(text));
      let offset = 0;
      let paintedAny = false;
      let builtText = '';

      for (const d of deltas) {
        const start = partial ? d.rev_start : d.orig_start;
        const end = partial ? d.rev_end : d.orig_end;
        if (start < offset || end > bytes.length) { paintedAny = false; break; }
        if (start > offset) {
          const pre = decoder.decode(bytes.subarray(offset, start));
          marked.append(pre);
          builtText += pre;
        }

        const isAdoptedCommitted = partial ? !partial.PartialRevert.includes(d.id) : false;
        const isDeltaPending = dec === 'Pending' ? !differsFromOrig : Boolean(partial?.pending?.includes(d.id));
        const draftAdopting = Boolean(draftSet && !draftSet.has(d.id) && committed.has(d.id));

        if (isAdoptedCommitted) {
          const val = partial?.edits?.[d.id] ?? d.rev_text;
          const mark = h('mark', 'proof-preview-mark', val);
          mark.dataset.deltaId = String(d.id);
          marked.append(mark);
          builtText += val;
          paintedAny = true;
        } else if (isActive && isDeltaPending) {
          if (inlineTracked) {
            if (d.orig_text && d.rev_text) {
              const wrap = h('span', 'inline-delta is-replace', h('del', 'inline-del', d.orig_text));
              wrap.dataset.rev = d.rev_text;
              wrap.dataset.deltaId = String(d.id);
              if (draftAdopting) wrap.dataset.draft = 'adopt';
              if (undone && typeof undone === 'object' && 'PartialRevert' in undone && !undone.PartialRevert.includes(d.id)) {
                wrap.classList.add('is-returned');
              }
              marked.append(wrap);
              builtText += d.orig_text;
              paintedAny = true;
            } else if (d.orig_text && !d.rev_text) {
              const del = h('del', 'inline-del is-delete', d.orig_text);
              del.dataset.deltaId = String(d.id);
              if (draftAdopting) del.dataset.draft = 'adopt';
              marked.append(del);
              builtText += d.orig_text;
              paintedAny = true;
            } else if (!d.orig_text && d.rev_text) {
              const ins = h('span', 'inline-ins-only');
              ins.dataset.rev = d.rev_text;
              ins.dataset.deltaId = String(d.id);
              if (draftAdopting) ins.dataset.draft = 'adopt';
              marked.append(ins);
              paintedAny = true;
            } else if (d.orig_text) {
              marked.append(d.orig_text);
              builtText += d.orig_text;
            }
          } else if (d.orig_text) {
            const mark = h('mark', 'proof-original', d.orig_text);
            mark.dataset.deltaId = String(d.id);
            marked.append(mark);
            builtText += d.orig_text;
            paintedAny = true;
          } else if (d.orig_text) {
            marked.append(d.orig_text);
            builtText += d.orig_text;
          }
        } else if (!isActive && isDeltaPending && d.orig_text) {
          const phrase = h('span', 'pending-phrase', d.orig_text);
          phrase.dataset.tier = c.signals.tier;
          marked.append(phrase);
          builtText += d.orig_text;
          paintedAny = true;
        } else if (d.orig_text) {
          marked.append(d.orig_text);
          builtText += d.orig_text;
        }
        offset = end;
      }
      if (offset < bytes.length) {
        const tail = decoder.decode(bytes.subarray(offset));
        marked.append(tail);
        builtText += tail;
      }
      if (paintedAny && builtText === text) {
        span.replaceChildren(marked);
        span.classList.add('has-inline-phrases');
        if (isActive && inlineTracked) span.classList.add('is-inline-tracked');
        painted = true;
      }
    }
    if (!painted) span.textContent = text;
  } else if (ctx.xray || (dec === 'Pending' && !ctx.readOnly) || isActive) {
    // Empty original position (pure insertion or accepted deletion).
    const pending = !ctx.xray && hasOpen && !ctx.readOnly;
    const revText = ctx.view.rev(c.rev);
    span.textContent = '';
    span.classList.remove('has-inline-phrases', 'is-inline-tracked');
    if (isActive && pending && revText && revText.length <= 72) {
      const ins = h('span', 'inline-ins-only');
      ins.dataset.rev = revText;
      if (proofDrafts.get(c)?.size === 0) ins.dataset.draft = 'adopt';
      span.replaceChildren(ins);
      span.classList.add('is-inline-tracked');
      span.classList.remove('is-deleted-marker', 'is-pending-insert');
      span.removeAttribute('title');
      span.removeAttribute('aria-label');
    } else {
      const label = tr(ctx.locale, ctx.xray ? 'insertedMarker' : pending ? 'pendingInsertMarker' : 'deletedMarker');
      span.title = label;
      span.setAttribute('aria-label', label);
      span.classList.toggle('is-pending-insert', pending);
      span.classList.toggle('is-deleted-marker', !pending);
    }
  } else {
    span.textContent = '';
    span.removeAttribute('title');
    span.removeAttribute('aria-label');
    span.classList.remove('is-deleted-marker', 'is-pending-insert', 'has-inline-phrases', 'is-inline-tracked');
  }
}

const activeParaByPaper = new WeakMap<HTMLElement, HTMLElement | null>();
const activeCardByPaper = new WeakMap<HTMLElement, HTMLElement | null>();
const marginBarRafByPaper = new WeakMap<HTMLElement, number>();

interface PaperLayoutState {
  tape: DocumentTape;
  readOnly: boolean;
  xray: boolean;
  gaps: string[];
  gapFirstPara: HTMLParagraphElement[];
  gapLastPara: HTMLParagraphElement[];
}
const layoutByPaper = new WeakMap<HTMLElement, PaperLayoutState>();

/**
 * Exact mirror of Rust `ad_core::merge::resolved_layout` under `PendingPolicy::SafeDefault`.
 * Computes all segment gaps in pure TS (~0.15 ms on 100k chars) without serializing the tape to WASM.
 */
export function computeSafeLayoutGaps(
  tape: DocumentTape,
  view: Utf8TapeView,
  decisions: Decision[],
): string[] {
  const segs = tape.segments;
  const gaps = new Array<string>(segs.length + 1);
  const firstChange = tape.changes[0];
  let followRev = false;
  if (firstChange) {
    const d0 = decisions[firstChange.id];
    followRev = d0 === 'Rejected'
      ? false
      : d0 === 'Pending'
        ? pendingUsesRevisionByDefault(firstChange.signals)
        : true;
  }
  let carriedParaBreak: string | null = null;
  let hasOut = false;

  for (let i = 0; i < segs.length; i += 1) {
    const seg = segs[i];
    if (seg.change_id === null) {
      const rawGap = followRev
        ? (seg.rev_gap !== null ? view.rev(seg.rev_gap) : '')
        : (seg.orig_gap !== null ? view.orig(seg.orig_gap) : '');
      let gap = rawGap;
      if (carriedParaBreak !== null) {
        const pb = carriedParaBreak;
        carriedParaBreak = null;
        if (!followRev && !rawGap.includes('\n') && hasOut) gap = pb;
      }
      gaps[i] = gap;
      if (!hasOut && (gap.length > 0 || (seg.orig_span !== null && seg.orig_span.start < seg.orig_span.end))) {
        hasOut = true;
      }
    } else {
      const c = tape.changes[seg.change_id];
      const dec = decisions[c.id];
      let useRev: boolean;
      let isEmpty: boolean;
      if (dec === 'Rejected') {
        useRev = false;
        isEmpty = c.orig.start >= c.orig.end;
      } else if (dec === 'Pending') {
        useRev = pendingUsesRevisionByDefault(c.signals);
        isEmpty = useRev ? c.rev.start >= c.rev.end : c.orig.start >= c.orig.end;
      } else if (dec === 'Accepted') {
        useRev = true;
        isEmpty = c.rev.start >= c.rev.end;
      } else if ('Edited' in dec) {
        useRev = true;
        isEmpty = dec.Edited.length === 0;
      } else {
        useRev = true;
        isEmpty = resolveChangeText(c, view.orig(c.orig), view.rev(c.rev), dec, applyPartialRevert, false).length === 0;
      }
      const hasGo = seg.orig_gap !== null;
      const hasGr = seg.rev_gap !== null;
      const rawGap = useRev
        ? (hasGr ? view.rev(seg.rev_gap) : hasGo ? view.orig(seg.orig_gap) : '')
        : (hasGo ? view.orig(seg.orig_gap) : hasGr ? view.rev(seg.rev_gap) : '');
      if (isEmpty) {
        if (carriedParaBreak === null && hasGo) {
          const og = view.orig(seg.orig_gap);
          if (og.includes('\n\n')) carriedParaBreak = og;
        }
        gaps[i] = '';
      } else {
        let gap = rawGap;
        if (carriedParaBreak !== null) {
          const pb = carriedParaBreak;
          carriedParaBreak = null;
          if (!useRev && !rawGap.includes('\n') && hasOut) gap = pb;
        }
        gaps[i] = gap;
        hasOut = true;
      }
      followRev = useRev;
    }
  }
  gaps[segs.length] = followRev ? view.rev(tape.tail_rev) : view.orig(tape.tail_orig);
  return gaps;
}

export function tryPatchProofsheetLayout(
  paper: HTMLElement,
  spans: Map<number, HTMLElement>,
  dirtyCids: Iterable<number>,
  ctx: RenderContext,
): boolean {
  const layout = layoutByPaper.get(paper);
  const readOnly = Boolean(ctx.readOnly);
  if (!layout || layout.tape !== ctx.tape || layout.readOnly !== readOnly || layout.xray !== ctx.xray) {
    return false;
  }
  const segs = ctx.tape.segments;
  const m = segs.length;
  const nextGaps = !readOnly && !ctx.xray && ctx.view.variableGaps
    ? computeSafeLayoutGaps(ctx.tape, ctx.view, ctx.decisions)
    : layout.gaps;

  let minG = -1;
  let maxG = -1;
  if (nextGaps !== layout.gaps) {
    for (let g = 0; g <= m; g += 1) {
      if (nextGaps[g] !== layout.gaps[g]) {
        if (minG < 0) minG = g;
        maxG = g;
      }
    }
  }

  if (minG < 0) {
    syncChangedSpans(spans, dirtyCids, ctx);
    return true;
  }

  // Expand to nearest unchanged paragraph-break boundaries around [minG, maxG].
  let left = minG;
  while (left > 0 && !(layout.gaps[left] === nextGaps[left] && layout.gaps[left].includes('\n\n'))) {
    left -= 1;
  }
  let right = maxG + 1;
  while (right <= m && !(layout.gaps[right] === nextGaps[right] && layout.gaps[right].includes('\n\n'))) {
    right += 1;
  }

  const firstOldPara = left === 0 ? layout.gapFirstPara[0] : layout.gapLastPara[left];
  const lastOldPara = right > m ? layout.gapLastPara[m] : layout.gapFirstPara[right];
  if (!firstOldPara?.isConnected || !lastOldPara?.isConnected || firstOldPara.parentElement !== paper || lastOldPara.parentElement !== paper) {
    return false;
  }

  const oldParas: HTMLParagraphElement[] = [];
  let cursor: Element | null = firstOldPara;
  let reachedEnd = false;
  while (cursor) {
    if (cursor.tagName === 'P' && (cursor as HTMLElement).dataset.para !== undefined) {
      oldParas.push(cursor as HTMLParagraphElement);
      if (cursor === lastOldPara) { reachedEnd = true; break; }
      if (oldParas.length > 32) return false;
    }
    cursor = cursor.nextElementSibling;
  }
  if (!reachedEnd || oldParas.length === 0) return false;

  const prevFocused = document.activeElement instanceof HTMLElement && oldParas.some((p) => p.contains(document.activeElement))
    ? document.activeElement
    : null;

  const startParaIdx = Number(firstOldPara.dataset.para);
  const newParas: HTMLParagraphElement[] = [];
  const frag = document.createDocumentFragment();
  const makePara = (): HTMLParagraphElement => {
    const idx = startParaIdx + newParas.length;
    const p = h('p', idx === 0 ? 'para-heading' : idx >= 8 ? 'para-deferred' : undefined);
    p.dataset.para = String(idx);
    newParas.push(p);
    return frag.appendChild(p);
  };

  let curP = makePara();
  const appendGap = (gIdx: number, gap: string): void => {
    layout.gapFirstPara[gIdx] = curP;
    if (gap) {
      const parts = gap.split(/\n{2,}/);
      for (let k = 0; k < parts.length; k += 1) {
        if (k > 0) curP = makePara();
        if (parts[k]) curP.append(parts[k]);
      }
    }
    layout.gapLastPara[gIdx] = curP;
  };

  if (left === 0) {
    appendGap(0, nextGaps[0]);
  } else {
    const lParts = nextGaps[left].split(/\n{2,}/);
    const lTail = lParts[lParts.length - 1];
    if (lTail) curP.append(lTail);
    layout.gapLastPara[left] = curP;
  }

  const segEnd = Math.min(right, m);
  for (let i = left; i < segEnd; i += 1) {
    if (i > left) appendGap(i, nextGaps[i]);
    const seg = segs[i];
    if (seg.change_id === null) {
      const eq = ctx.view.orig(seg.orig_span);
      if (eq) curP.append(eq);
      continue;
    }
    const existingSpan = spans.get(seg.change_id);
    if (!existingSpan) return false;
    curP.appendChild(existingSpan);
  }

  if (right <= m) {
    const rParts = nextGaps[right].split(/\n{2,}/);
    if (rParts[0]) curP.append(rParts[0]);
    layout.gapFirstPara[right] = curP;
  } else {
    appendGap(m, nextGaps[m]);
  }

  paper.insertBefore(frag, firstOldPara);
  for (const oldP of oldParas) oldP.remove();
  if (prevFocused && prevFocused.isConnected) prevFocused.focus({ preventScroll: true });
  layout.gaps = nextGaps;

  if (newParas.length !== oldParas.length) {
    let idx = startParaIdx + newParas.length;
    let sib = newParas[newParas.length - 1].nextElementSibling;
    while (sib) {
      if (sib.tagName === 'P' && (sib as HTMLElement).dataset.para !== undefined) {
        (sib as HTMLElement).dataset.para = String(idx);
        sib.classList.toggle('para-heading', idx === 0);
        sib.classList.toggle('para-deferred', idx >= 8);
        idx += 1;
      }
      sib = sib.nextElementSibling;
    }
  }

  syncChangedSpans(spans, dirtyCids, ctx);
  syncParaMarginMarks(newParas, ctx);
  const nextSpan = ctx.activeCid !== null ? spans.get(ctx.activeCid) : undefined;
  const nextActivePara = nextSpan?.parentElement?.dataset.para !== undefined ? nextSpan.parentElement : null;
  activeParaByPaper.set(paper, nextActivePara);
  return true;
}

export function getActiveVerdictCard(paper: HTMLElement): HTMLElement | null {
  const cached = activeCardByPaper.get(paper);
  if (cached && cached.parentElement === paper) return cached;
  const found = paper.querySelector<HTMLElement>('.verdict-card');
  activeCardByPaper.set(paper, found);
  return found;
}

const syncParaMarginMarks = (paragraphs: Iterable<HTMLElement>, ctx: RenderContext): void => {
  for (const p of paragraphs) {
    let tier: '' | 'SemanticRisk' | 'VoiceSlop' = '';
    let hasAnyVisible = false;
    let hasPendingVisible = false;
    let hasActive = false;
    const kids = p.children;
    for (let i = 0; i < kids.length; i += 1) {
      const s = kids[i] as HTMLElement;
      const cidStr = s.dataset.cid;
      if (cidStr === undefined) continue;
      const c = ctx.tape.changes[Number(cidStr)];
      if (!c) continue;
      if (c.id === ctx.activeCid) hasActive = true;
      if (ctx.filters[c.signals.tier]) hasAnyVisible = true;
      if (!pendingParts(ctx.decisions[c.id], c)) continue;
      if (ctx.filters[c.signals.tier]) hasPendingVisible = true;
      if (c.signals.tier === 'SemanticRisk') tier = 'SemanticRisk';
      else if (c.signals.tier === 'VoiceSlop' && tier !== 'SemanticRisk') tier = 'VoiceSlop';
    }
    if (tier) {
      if (p.dataset.marginRisk !== tier) p.dataset.marginRisk = tier;
    } else if (p.dataset.marginRisk !== undefined) {
      delete p.dataset.marginRisk;
    }
    if (!ctx.readOnly && hasAnyVisible && !hasPendingVisible) {
      if (p.dataset.paraSettled !== 'true') p.dataset.paraSettled = 'true';
    } else if (p.dataset.paraSettled !== undefined) {
      delete p.dataset.paraSettled;
    }
    if (hasActive) {
      if (p.dataset.paraActive !== 'true') p.dataset.paraActive = 'true';
    } else if (p.dataset.paraActive !== undefined) {
      delete p.dataset.paraActive;
    }
  }
};

export const syncSpans = (spans: Map<number, HTMLElement>, ctx: RenderContext): void => {
  const touched = new Set<HTMLElement>();
  let paper: HTMLElement | null = null;
  let activePara: HTMLElement | null = null;
  for (const [cid, span] of spans) {
    if (!span.isContentEditable) updateSpan(span, ctx.tape.changes[cid], ctx);
    const p = span.parentElement;
    if (p && p.dataset.para !== undefined) {
      touched.add(p);
      if (cid === ctx.activeCid) activePara = p;
      if (!paper && p.parentElement?.id === 'manuscript-paper') paper = p.parentElement;
    }
  }
  syncParaMarginMarks(touched, ctx);
  if (paper) activeParaByPaper.set(paper, activePara);
};

export const syncChangedSpans = (spans: Map<number, HTMLElement>, cids: Iterable<number>, ctx: RenderContext): void => {
  const paragraphs = new Set<HTMLElement>();
  let paper: HTMLElement | null = null;
  for (const cid of cids) {
    const span = spans.get(cid);
    const c = ctx.tape.changes[cid];
    if (span && c && !span.isContentEditable) {
      updateSpan(span, c, ctx);
      const paragraph = span.parentElement?.dataset.para !== undefined ? span.parentElement : span.closest<HTMLElement>('p[data-para]');
      if (paragraph) {
        paragraphs.add(paragraph);
        if (!paper && paragraph.parentElement?.id === 'manuscript-paper') paper = paragraph.parentElement;
      }
    }
  }
  if (paper) {
    const prevActivePara = activeParaByPaper.get(paper);
    if (prevActivePara && prevActivePara.isConnected) paragraphs.add(prevActivePara);
    const nextSpan = ctx.activeCid !== null ? spans.get(ctx.activeCid) : undefined;
    const nextActivePara = nextSpan?.parentElement?.dataset.para !== undefined ? nextSpan.parentElement : null;
    if (nextActivePara) paragraphs.add(nextActivePara);
    activeParaByPaper.set(paper, nextActivePara);
  }
  syncParaMarginMarks(paragraphs, ctx);
};

export function renderProofsheet(paper: HTMLElement, getCtx: () => RenderContext, cb: ProofsheetCallbacks): Map<number, HTMLElement> {
  const ctx = getCtx();
  const frag = document.createDocumentFragment();
  const spans = new Map<number, HTMLElement>();
  let paraIdx = 0;
  let curTier: '' | 'SemanticRisk' | 'VoiceSlop' = '';
  let curAnyVisible = false;
  let curPendingVisible = false;
  let curActive = false;
  let activePara: HTMLElement | null = null;

  const finalizePara = (p: HTMLParagraphElement): void => {
    if (curTier) p.dataset.marginRisk = curTier;
    if (!ctx.readOnly && curAnyVisible && !curPendingVisible) p.dataset.paraSettled = 'true';
    if (curActive) {
      p.dataset.paraActive = 'true';
      activePara = p;
    }
  };

  let curP: HTMLParagraphElement | null = null;
  const makePara = (): HTMLParagraphElement => {
    if (curP) finalizePara(curP);
    curTier = '';
    curAnyVisible = false;
    curPendingVisible = false;
    curActive = false;
    const p = h('p', paraIdx === 0 ? 'para-heading' : paraIdx >= 8 ? 'para-deferred' : undefined);
    p.dataset.para = String(paraIdx++);
    curP = frag.appendChild(p);
    return curP;
  };
  makePara();

  const segs = ctx.tape.segments;
  const gapFirstPara = new Array<HTMLParagraphElement>(segs.length + 1);
  const gapLastPara = new Array<HTMLParagraphElement>(segs.length + 1);
  const resolvedGapsArr = !ctx.readOnly && !ctx.xray && ctx.view.variableGaps
    ? computeSafeLayoutGaps(ctx.tape, ctx.view, ctx.decisions)
    : null;
  const revised = ctx.readOnly && !ctx.xray;
  const usedGaps = resolvedGapsArr ?? new Array<string>(segs.length + 1);

  const appendGap = (gIdx: number, gap: string): void => {
    gapFirstPara[gIdx] = curP!;
    if (gap) {
      const parts = gap.split(/\n{2,}/);
      for (let i = 0; i < parts.length; i += 1) {
        if (i > 0) makePara();
        if (parts[i]) curP!.append(parts[i]);
      }
    }
    gapLastPara[gIdx] = curP!;
  };
  for (let i = 0; i < segs.length; i += 1) {
    const seg = segs[i];
    const gap = resolvedGapsArr ? resolvedGapsArr[i] : (revised ? ctx.view.rev(seg.rev_gap) : ctx.view.orig(seg.orig_gap));
    if (!resolvedGapsArr) usedGaps[i] = gap;
    appendGap(i, gap);
    if (seg.change_id === null) { const eq = ctx.view.orig(seg.orig_span); if (eq) curP!.append(eq); continue; }
    const c = ctx.tape.changes[seg.change_id];
    const span = Object.assign(h('span', 'unit-span'), { tabIndex: 0 });
    span.dataset.cid = String(c.id);
    updateSpan(span, c, ctx);
    spans.set(c.id, curP!.appendChild(span));
    if (c.id === ctx.activeCid) curActive = true;
    const tier = c.signals.tier;
    if (ctx.filters[tier]) curAnyVisible = true;
    if (pendingParts(ctx.decisions[c.id], c) > 0) {
      if (ctx.filters[tier]) curPendingVisible = true;
      if (tier === 'SemanticRisk') curTier = 'SemanticRisk';
      else if (tier === 'VoiceSlop' && curTier !== 'SemanticRisk') curTier = 'VoiceSlop';
    }
  }
  const tailGap = resolvedGapsArr
    ? resolvedGapsArr[segs.length]
    : (revised ? ctx.view.rev(ctx.tape.tail_rev) : ctx.view.orig(ctx.tape.tail_orig));
  if (!resolvedGapsArr) usedGaps[segs.length] = tailGap;
  appendGap(segs.length, tailGap);
  if (curP) finalizePara(curP);
  activeParaByPaper.set(paper, activePara);
  activeCardByPaper.set(paper, null);
  layoutByPaper.set(paper, {
    tape: ctx.tape,
    readOnly: Boolean(ctx.readOnly),
    xray: ctx.xray,
    gaps: usedGaps,
    gapFirstPara,
    gapLastPara,
  });
  paper.replaceChildren(frag);
  paper.classList.toggle('show-surface', ctx.filters.SurfaceCopyedit);
  const openEdit = (s: HTMLElement): void => {
    if (s.isContentEditable) return;
    const live = getCtx();
    startInlineEdit(s, live.tape.changes[Number(s.dataset.cid)], live, cb);
  };
  paper.onclick = (e) => {
    const s = spanFrom(e);
    if (!s || s.isContentEditable) return;
    cb.onSelect(Number(s.dataset.cid), false);
    if (e.detail >= 2) openEdit(s);
  };
  paper.ondblclick = (e) => { const s = spanFrom(e); if (s) { e.preventDefault(); openEdit(s); } };
  wirePaperPointerMotion(paper, getCtx, cb);
  return spans;
}

const wiredPointerPapers = new WeakMap<HTMLElement, { getCtx: () => RenderContext; cb: ProofsheetCallbacks }>();

export function proofStatus(ctx: RenderContext, c: Change): HTMLElement {
  const committed = committedRevertedSet(c, ctx.decisions[c.id]);
  const deltas = c.signals.deltas;
  const dec = ctx.decisions[c.id];
  const tag = decisionTag(dec);
  const status = h('span', 'proof-status');
  status.setAttribute('role', 'status');
  status.id = 'proof-feedback';
  const undone = ctx.undone?.cid === c.id ? ctx.undone.prev : undefined;
  const remaining = tag === 'Pending' ? committed.size : pendingParts(dec, c);
  const changed = deltas.filter(d => !committed.has(d.id));
  if (dec === 'Pending' && typeof undone === 'object' && 'PartialRevert' in undone) {
    const restored = deltas.filter(d => !undone.PartialRevert.includes(d.id));
    const value = restored.length === 1 && committed.has(restored[0].id) && restored[0].orig_text;
    status.append(value ? tr(ctx.locale, 'proofRestored', clip(value, 18)) : tr(ctx.locale, 'proofUndone'));
  } else if (typeof dec === 'object' && 'PartialRevert' in dec) {
    const d = changed.length === 1 ? changed[0] : null;
    const value = d && !dec.edits?.[d.id] && d.rev_text;
    status.append(value ? tr(ctx.locale, 'proofApplied', clip(value, 18)) : tr(ctx.locale, 'statePartial'));
  } else if (tag === 'Accepted' || tag === 'Rejected') {
    status.append(tr(ctx.locale, tag === 'Accepted' ? 'stateAccepted' : 'stateRejected'));
  }
  if (remaining) {
    if (status.textContent) status.append(ctx.locale === 'en' ? ', ' : '，');
    status.append(tr(ctx.locale, 'proofPending', remaining));
  }
  return status;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
function cardIcon(kind: 'keep' | 'adopt' | 'more'): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', 'verdict-icon');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '13.5');
  svg.setAttribute('height', '13.5');
  svg.setAttribute('fill', kind === 'more' ? 'currentColor' : 'none');
  svg.setAttribute('stroke', kind === 'more' ? 'none' : 'currentColor');
  svg.setAttribute('stroke-width', '1.65');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  if (kind === 'more') {
    for (const cx of [3.5, 8, 12.5]) {
      const dot = document.createElementNS(SVG_NS, 'circle');
      dot.setAttribute('cx', String(cx));
      dot.setAttribute('cy', '8');
      dot.setAttribute('r', '1.15');
      svg.appendChild(dot);
    }
  } else {
    const p = document.createElementNS(SVG_NS, 'path');
    p.setAttribute('d',
      kind === 'keep'
        ? 'M4.5 6.5 2 9l2.5 2.5M2.5 9h6.25a3.25 3.25 0 1 0 0-6.5H6.5'
        : 'M3.25 8.5 6.5 11.75 13 4.75');
    svg.appendChild(p);
  }
  return svg;
}

function detectMixedParaOverlap(c: Change, ctx: RenderContext, span?: HTMLElement): { phrase: string; paraCids: number[]; stitched: string } | null {
  const para = c.orig.paragraph ?? c.rev.paragraph;
  if (para === null) return null;
  let peers: Change[];
  const paraEl = span?.parentElement?.dataset.para !== undefined ? span.parentElement : span?.closest<HTMLElement>('p[data-para]');
  if (paraEl) {
    peers = [];
    const kids = paraEl.children;
    for (let i = 0; i < kids.length; i += 1) {
      const cidStr = (kids[i] as HTMLElement).dataset.cid;
      if (cidStr === undefined) continue;
      const peer = ctx.tape.changes[Number(cidStr)];
      if (peer) peers.push(peer);
    }
  } else {
    peers = ctx.tape.changes.filter((x) => (x.orig.paragraph ?? x.rev.paragraph) === para);
  }
  if (peers.length < 2) return null;
  const rejTexts: string[] = [];
  const accTexts: string[] = [];
  for (const x of peers) {
    const tag = decisionTag(ctx.decisions[x.id]);
    const txt = resolveChangeText(x, ctx.view.orig(x.orig), ctx.view.rev(x.rev), ctx.decisions[x.id], applyPartialRevert, ctx.readOnly);
    if (tag === 'Rejected' || tag === 'PartialRevert') rejTexts.push(txt);
    else if (tag === 'Accepted' || tag === 'Edited' || (tag === 'Pending' && pendingUsesRevisionByDefault(x.signals))) accTexts.push(txt);
  }
  if (rejTexts.length === 0 || accTexts.length === 0) return null;
  const clean = (s: string): string => s.replace(/[\s,.;:!?()'"，。、；：！？（）“”《》]+/g, '');
  const accClean = accTexts.map(clean).join('|');
  for (const raw of rejTexts) {
    const rc = clean(raw);
    const win = /^[\x00-\x7f]+$/.test(rc) ? 14 : 6;
    for (let i = 0; i + win <= rc.length; i += 1) {
      const sub = rc.slice(i, i + win);
      if (accClean.includes(sub)) {
        const stitched = span?.closest('p')?.textContent?.trim() || peers.map((x) =>
          resolveChangeText(x, ctx.view.orig(x.orig), ctx.view.rev(x.rev), ctx.decisions[x.id], applyPartialRevert, ctx.readOnly)).join(' ');
        return { phrase: sub, paraCids: peers.map((x) => x.id), stitched };
      }
    }
  }
  return null;
}

function hasOtherPending(ctx: RenderContext, excludeCid: number): boolean {
  for (const x of ctx.tape.changes) {
    if (x.id === excludeCid || !ctx.filters[x.signals.tier]) continue;
    if (pendingParts(ctx.decisions[x.id], x)) return true;
  }
  return false;
}

export function removeVerdictCard(paper: HTMLElement): void {
  const card = getActiveVerdictCard(paper);
  if (card) card.remove();
  activeCardByPaper.set(paper, null);
}

export function togglePartialDrawer(paper: HTMLElement, open?: boolean): boolean {
  const card = getActiveVerdictCard(paper);
  const toggleBtn = card?.querySelector<HTMLButtonElement>('[data-card-role="partial-toggle"]');
  if (!toggleBtn) return false;
  const cur = toggleBtn.getAttribute('aria-expanded') === 'true';
  if (open === undefined || open !== cur) toggleBtn.click();
  return true;
}

export function closeCardMoreDrawer(paper: HTMLElement): boolean {
  const card = getActiveVerdictCard(paper);
  const moreBtn = card?.querySelector<HTMLButtonElement>('.verdict-more-btn[aria-expanded="true"]');
  if (!moreBtn) return false;
  moreBtn.click();
  return true;
}

export function flashCardKey(paper: HTMLElement, role: string): void {
  const card = getActiveVerdictCard(paper);
  const target = card?.querySelector<HTMLElement>(`[data-dock-role="${role}"]`)
    ?? document.querySelector<HTMLElement>(`[data-key-role="${role}"]`);
  if (!target) return;
  target.classList.add('is-key-pressed');
  window.setTimeout(() => target.classList.remove('is-key-pressed'), 180);
}

function scheduleMarginBarPosition(
  paper: HTMLElement,
  stage: HTMLElement,
  bar: HTMLElement,
  target: HTMLElement,
  tone: string,
): void {
  bar.dataset.tone = tone;
  const prevRaf = marginBarRafByPaper.get(paper);
  if (prevRaf) cancelAnimationFrame(prevRaf);
  const id = window.requestAnimationFrame(() => {
    marginBarRafByPaper.delete(paper);
    if (!stage.isConnected || !target.isConnected) {
      bar.dataset.visible = 'false';
      return;
    }
    const stageR = stage.getBoundingClientRect();
    const targetR = target.getBoundingClientRect();
    if (stageR.width === 0 || targetR.height === 0) {
      bar.dataset.visible = 'false';
      return;
    }
    const cssW = stage.offsetWidth;
    const scale = cssW > 0 ? stageR.width / cssW : 1;
    const top = Math.max(8, Math.round((targetR.top - stageR.top) / scale));
    const height = Math.max(22, Math.round(targetR.height / scale));
    bar.style.transform = `translate3d(0, ${top}px, 0)`;
    bar.style.height = `${height}px`;
    bar.dataset.visible = 'true';
  });
  marginBarRafByPaper.set(paper, id);
}

export function syncPaperMarginBarOnly(
  paper: HTMLElement, spans: Map<number, HTMLElement>, ctx: RenderContext,
): void {
  const stage = paper.parentElement;
  const bar = document.getElementById('paper-margin-active');
  if (!stage || !bar) return;
  const span = ctx.activeCid !== null ? spans.get(ctx.activeCid) : undefined;
  const c = ctx.activeCid !== null ? ctx.tape.changes[ctx.activeCid] : undefined;
  if (!span || !c) {
    bar.dataset.visible = 'false';
    return;
  }
  const para = span.parentElement?.dataset.para !== undefined ? span.parentElement : span.closest<HTMLElement>('p[data-para]');
  const dec = ctx.decisions[c.id];
  const tag = decisionTag(dec);
  const tone = tag === 'Rejected' ? 'kept' : tag === 'Accepted' || tag === 'Edited' ? 'adopted' : c.signals.tier === 'VoiceSlop' ? 'slop' : 'risk';
  scheduleMarginBarPosition(paper, stage, bar, para ?? span, tone);
}

export function syncPaperMarginIndicator(
  paper: HTMLElement, spans: Map<number, HTMLElement>, ctx: RenderContext,
): void {
  const stage = paper.parentElement;
  const bar = document.getElementById('paper-margin-active');
  if (!stage || !bar) return;

  const span = ctx.activeCid !== null ? spans.get(ctx.activeCid) : undefined;
  const c = ctx.activeCid !== null ? ctx.tape.changes[ctx.activeCid] : undefined;
  if (!span || !c) {
    const prevRaf = marginBarRafByPaper.get(paper);
    if (prevRaf) { cancelAnimationFrame(prevRaf); marginBarRafByPaper.delete(paper); }
    bar.dataset.visible = 'false';
    removeVerdictCard(paper);
    return;
  }

  let existing = getActiveVerdictCard(paper);
  if (existing && existing.dataset.cid !== String(c.id)) {
    existing.remove();
    existing = null;
    activeCardByPaper.set(paper, null);
  }

  const para = span.parentElement?.dataset.para !== undefined ? span.parentElement : span.closest<HTMLElement>('p[data-para]');
  const dec = ctx.decisions[c.id];
  const tag = decisionTag(dec);
  const tone = tag === 'Rejected' ? 'kept' : tag === 'Accepted' || tag === 'Edited' ? 'adopted' : c.signals.tier === 'VoiceSlop' ? 'slop' : 'risk';

  if (ctx.readOnly || ctx.xray || span.isContentEditable || !para) {
    if (!span.isContentEditable) removeVerdictCard(paper);
    scheduleMarginBarPosition(paper, stage, bar, para ?? span, tone);
    return;
  }

  const wired = wiredPointerPapers.get(paper);
  if (!wired) {
    scheduleMarginBarPosition(paper, stage, bar, para, tone);
    return;
  }
  const cb = wired.cb;
  const t = (k: TextKey, ...a: (string | number)[]): string => tr(ctx.locale, k, ...a);

  const card = existing ?? h('section', 'verdict-card');
  const isNewCard = !existing;
  card.setAttribute('aria-label', displayKindLabel(c, ctx.locale));
  card.dataset.cid = String(c.id);
  card.dataset.tone = tone;
  card.dataset.state = tag;
  if (para.nextElementSibling !== card) para.insertAdjacentElement('afterend', card);
  activeCardByPaper.set(paper, card);
  scheduleMarginBarPosition(paper, stage, bar, para, tone);

  const origText = ctx.view.orig(c.orig);
  const revText = ctx.view.rev(c.rev);
  const settled = resolveChangeText(c, origText, revText, dec, applyPartialRevert);
  const deltas = c.signals.deltas;
  const settledAll = isResolved(dec);
  const hasMultiple = deltas.length >= 2 && tag !== 'Edited';
  const inlineTracked = canShowInlineTracked(c);
  const committed = committedRevertedSet(c, dec);
  const ids = deltas.map((d) => d.id);

  // Meta row: single crisp editorial anchor (no repetitive gray default hints or count clutter)
  const dot = h('span', 'verdict-dot');
  dot.dataset.tier = c.signals.tier;
  dot.dataset.resolved = String(settledAll);
  const titleEl = h('span', 'verdict-kind', displayKindLabel(c, ctx.locale));
  const statusRight = settledAll
    ? ''
    : typeof dec === 'object' && 'PartialRevert' in dec && dec.pending?.length
      ? t('proofPending', dec.pending.length)
      : pendingUsesRevisionByDefault(c.signals)
        ? t('exportUsesRev')
        : '';
  const metaRow = h('div', 'verdict-meta',
    h('span', 'verdict-meta-left', dot, titleEl),
    statusRight && h('span', 'verdict-default', statusRight),
    proofStatus(ctx, c));

  // Progressive contextual notices (only rendered when actually present!)
  const notices: HTMLElement[] = [];
  const facts = dec === 'Pending' ? (c.signals.facts ?? []) : [];
  for (const f of facts) {
    notices.push(h('div', 'verdict-notice verdict-fact',
      h('strong', undefined, t(f.kind)),
      h('span', undefined, `${clip(f.before, 52)} → ${clip(f.after, 52) || '∅'}`)));
  }
  const addedRisks = typeof dec === 'object' ? newCombinationRisks(c, origText, settled) : [];
  for (const rk of addedRisks) {
    notices.push(h('div', 'verdict-notice verdict-warn', h('span', undefined, t('newRisk', t(rk)))));
  }
  const prior = c.prior?.claim;
  if (prior) {
    const priorBox = h('details', 'verdict-disclosure prior-claim',
      h('summary', undefined, t(c.prior?.exact ? 'priorExact' : c.prior?.contextChanged ? 'priorContext' : 'priorMaybe')),
      h('p', 'verdict-note-text', `${prior.original} → ${prior.received}`),
      h('p', 'verdict-note-text', t('priorRejected', prior.rejected.map((s) => s || '∅').join('、'))),
      c.prior?.exact && dec === 'Pending' && btn('btn btn-subtle', t('reusePrevious'), stop(() => cb.onDecide(c.id, 'Rejected'))));
    notices.push(priorBox);
  } else if (c.signals.reverted_before) {
    const revLine = h('div', 'verdict-notice verdict-warn',
      h('span', undefined, c.signals.reverted_trigger ? `${t('revertedBefore')}（${clip(c.signals.reverted_trigger, 32)}）` : t('revertedBefore')),
      btn('rail-link', t('allowThisRound'), stop(() => cb.onAllowThisRound(c.id))));
    notices.push(revLine);
  }
  if (c.signals.proof_quote) {
    notices.push(h('div', 'verdict-notice', h('span', undefined, `${t('proofTag')}：“${c.signals.proof_quote}”`)));
  }
  if (c.signals.relocation) {
    const targetPara = c.signals.relocation.target_paragraph;
    notices.push(h('div', 'verdict-notice', btn('rail-link', t('relocated', targetPara + 1), stop(() => {
      const p = paper.querySelector<HTMLElement>(`[data-para="${targetPara}"]`);
      p?.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth', block: 'center' });
    }))));
  }
  const overlap = detectMixedParaOverlap(c, ctx, span);
  if (overlap) {
    notices.push(h('div', 'verdict-notice verdict-warn',
      h('span', undefined, t('mixedParaWarn', overlap.phrase)),
      btn('btn btn-subtle', t('revertWholePara'), stop(() => cb.onBatchDecide(overlap.paraCids, 'Rejected')))));
  }

  // Split diff fallback (shown automatically for huge paragraph rewrites or when user toggles split view)
  const forceSplit = (!inlineTracked && !settledAll) || Boolean(splitViewMap.get(c));
  let diffEl: HTMLElement | null = null;
  if (forceSplit) {
    const revShown = tag === 'Edited' || tag === 'PartialRevert' ? settled : revText;
    diffEl = h('div', 'verdict-split-diff',
      buildEvidenceDiffBox({
        change: c, decision: dec, origText, revText, revShown,
        origClass: tag === 'Rejected' ? 'diff-orig is-chosen' : tag === 'Accepted' || tag === 'Edited' ? 'diff-orig is-discarded' : 'diff-orig is-export-live',
        revClass: tag === 'Accepted' || tag === 'Edited' || tag === 'PartialRevert' ? 'diff-rev is-chosen' : tag === 'Rejected' ? 'diff-rev is-discarded' : 'diff-rev',
        locale: ctx.locale,
        exportSide: tag === 'Accepted' || tag === 'Edited' ? 'rev' : 'orig',
        onLocateDelta: () => {},
      }));
  }

  // Primary Actions Row
  const actionsRow = h('div', 'verdict-actions');
  const leftGroup = h('div', 'verdict-primary-group');
  const rightGroup = h('div', 'verdict-secondary-group');

  if (settledAll) {
    const stPill = h('span', 'verdict-pill', STATE_KEY[tag] ? t(STATE_KEY[tag]!) : '');
    stPill.dataset.verdictState = tag;
    const switchTarget: Decision = tag === 'Rejected' ? 'Accepted' : 'Rejected';
    const swBtn = btn('btn btn-ghost verdict-switch-btn', t(tag === 'Rejected' ? 'switchToRev' : 'switchToOrig'),
      stop(() => cb.onDecide(c.id, switchTarget)));
    swBtn.dataset.dockRole = 'switch';
    const undoBtn = btn('btn btn-ghost verdict-undo-btn', t('undoShort'), stop(() => cb.onUndo(c.id)));
    undoBtn.dataset.dockRole = 'undo';
    leftGroup.append(stPill, swBtn, undoBtn);

    if (hasOtherPending(ctx, c.id)) {
      const nextBtn = btn('btn btn-subtle verdict-next-btn', t('nextPendingBtn'), stop(() => cb.onNextPending(c.id)));
      nextBtn.title = `${t('nextPendingBtn')} (↓)`;
      nextBtn.dataset.dockRole = 'next';
      rightGroup.append(nextBtn);
    }
  } else {
    const keepBtn = btn('btn verdict-btn is-keep', t('revertShort'), stop(() => cb.onDecide(c.id, 'Rejected')));
    keepBtn.prepend(cardIcon('keep'));
    keepBtn.title = `${t('revertShort')} (R / −)`;
    keepBtn.dataset.dockRole = 'keep';
    keepBtn.dataset.verdictTone = 'keep';

    const adoptBtn = btn('btn verdict-btn is-adopt', t('adoptShort'), stop(() => cb.onDecide(c.id, 'Accepted')));
    adoptBtn.prepend(cardIcon('adopt'));
    adoptBtn.title = `${t('adoptShort')} (A / +)`;
    adoptBtn.dataset.dockRole = 'adopt';
    adoptBtn.dataset.verdictTone = 'adopt';

    leftGroup.append(keepBtn, adoptBtn);
  }

  // Partial adopt drawer (progressively disclosed inside the card; mutually exclusive with More drawer)
  let partialDrawer: HTMLElement | null = null;
  let partialBtnRef: HTMLButtonElement | null = null;
  let moreDrawer: HTMLElement | null = null;
  let moreBtnRef: HTMLButtonElement | null = null;
  if (hasMultiple) {
    const isPartialOpen = Boolean(partialOpenMap.get(c) || proofDrafts.has(c));
    const partialBtn = btn('verdict-link', t('choosePartsBtn'), stop(() => {
      const nextOpen = !(partialOpenMap.get(c) || proofDrafts.has(c));
      partialOpenMap.set(c, nextOpen);
      if (nextOpen && moreOpenMap.get(c)) {
        moreOpenMap.set(c, false);
        moreBtnRef?.setAttribute('aria-expanded', 'false');
        if (moreDrawer) moreDrawer.dataset.open = 'false';
      }
      if (!nextOpen) {
        proofDrafts.delete(c);
        updateSpan(span, c, ctx);
      }
      partialBtn.setAttribute('aria-expanded', String(nextOpen));
      if (partialDrawer) partialDrawer.dataset.open = String(nextOpen);
      if (nextOpen) {
        requestAnimationFrame(() => partialDrawer?.querySelector<HTMLElement>('.fragment-check')?.focus({ preventScroll: true }));
      }
    }));
    partialBtnRef = partialBtn;
    partialBtn.setAttribute('aria-expanded', String(isPartialOpen));
    partialBtn.dataset.cardRole = 'partial-toggle';
    rightGroup.append(partialBtn);

    const drawerInner = h('div', 'partial-drawer-inner');
    const listEl = h('div', 'partial-list');
    const previewBar = h('div', 'partial-preview');
    const previewTextEl = h('p', 'partial-preview-text');
    const confirmBtn = btn('btn btn-primary partial-confirm-btn', '', stop(() => {
      const curDraft = getDraftSet();
      const adoptedIds = ids.filter((id) => curDraft.has(id));
      partialOpenMap.set(c, false);
      cb.onApplyPartial(c.id, adoptedIds);
      span.focus({ preventScroll: true });
    }));
    const cancelBtn = btn('btn btn-ghost partial-cancel-btn', t('editCancelBtn'), stop(() => {
      proofDrafts.delete(c);
      partialOpenMap.set(c, false);
      updateSpan(span, c, ctx);
      partialBtn.setAttribute('aria-expanded', 'false');
      if (partialDrawer) partialDrawer.dataset.open = 'false';
      span.focus({ preventScroll: true });
    }));
    const footEl = h('div', 'partial-preview-foot', confirmBtn, cancelBtn);
    previewBar.append(footEl, previewTextEl);

    const getDraftSet = (): Set<number> => {
      const reverted = proofDrafts.get(c);
      return new Set(reverted ? ids.filter((id) => !reverted.has(id)) : ids.filter((id) => !committed.has(id)));
    };
    const isSameAsCommitted = (draft: Set<number>): boolean => {
      const curCommittedAdopted = new Set(ids.filter((id) => !committed.has(id)));
      return sameIdSet(draft, curCommittedAdopted);
    };

    const syncPartialPreview = (): void => {
      const draft = getDraftSet();
      const dirty = !isSameAsCommitted(draft);
      const revertedIds = ids.filter((id) => !draft.has(id));
      const text = resolveChangeText(c, origText, revText, partialChoice(dec, revertedIds, ids.length), applyPartialRevert);
      const adopted = deltas.filter((d) => draft.has(d.id));
      const locs = locateDeltaSpans(text, adopted, 'rev');
      const win = buildEvidenceWindow(text, locs, 84);
      previewTextEl.replaceChildren();
      for (const seg of win.segments) {
        previewTextEl.append(seg.highlight ? h('mark', 'partial-preview-mark', seg.text) : seg.text);
      }
      confirmBtn.textContent = draft.size === 0 ? t('revertShort') : t('partialAdoptConfirm', draft.size);
      confirmBtn.disabled = !dirty;
      cancelBtn.hidden = !dirty;
      previewBar.hidden = !dirty;
      for (const b of listEl.querySelectorAll<HTMLButtonElement>('.part-status')) b.disabled = dirty;
      if (partialDrawer) partialDrawer.toggleAttribute('data-previewing', dirty);
      updateSpan(span, c, ctx);
    };

    deltas.forEach((d, idx) => {
      const draftNow = getDraftSet();
      const cbInput = Object.assign(h('input', 'fragment-check'), { type: 'checkbox', checked: draftNow.has(d.id) });
      cbInput.dataset.deltaId = String(d.id);
      cbInput.dataset.deltaCat = deltaSemanticCat(d, c);
      cbInput.tabIndex = 0;
      cbInput.onkeydown = (e) => {
        if (e.key !== 'Enter' || e.isComposing || e.keyCode === 229 || e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
        e.preventDefault();
        if (isSameAsCommitted(getDraftSet())) cbInput.click();
        else confirmBtn.click();
      };
      cbInput.addEventListener('change', () => {
        const draft = getDraftSet();
        if (cbInput.checked) draft.add(d.id); else draft.delete(d.id);
        if (isSameAsCommitted(draft)) proofDrafts.delete(c);
        else proofDrafts.set(c, new Set(ids.filter((id) => !draft.has(id))));
        syncPartialPreview();
      });
      const edited = typeof dec === 'object' && 'PartialRevert' in dec ? dec.edits?.[d.id] : undefined;
      const rowLabel = h('label', 'partial-row',
        cbInput,
        h('span', 'partial-row-text', edited === undefined ? formatDeltaPill(d) : `${d.orig_text} → ${edited}`));
      const choice = h('div', 'part-choice', rowLabel);
      choice.style.setProperty('--stagger-idx', String(Math.min(idx, 5)));
      if (committed.has(d.id)) {
        const explicitlyKept = typeof dec === 'object' && 'PartialRevert' in dec && !dec.pending?.includes(d.id);
        if (explicitlyKept) {
          choice.append(btn('rail-link part-status', t('reopenPart'),
            stop(() => cb.onDecide(c.id, toggleKeep(dec, d.id, deltas.length)))));
        }
      }
      choice.append(btn('rail-link part-status part-edit', t('editShortCompact'), stop(() => {
        const input = Object.assign(h('input', 'note-input fragment-editor-input'), { value: edited ?? (!committed.has(d.id) ? d.rev_text : d.orig_text) });
        input.setAttribute('aria-label', formatDeltaPill(d));
        const dialog = h('dialog', 'modal-dialog modal-confirm fragment-editor');
        const save = () => { dialog.close(); cb.onDecide(c.id, editFragment(dec, d.id, input.value, ids.length)); };
        dialog.append(
          h('div', 'dialog-head', h('h2', undefined, t('editShort'))),
          h('div', 'dialog-body', h('p', 'confirm-note', formatDeltaPill(d)), input),
          h('div', 'dialog-foot',
            btn('btn btn-subtle', t('editCancelBtn'), () => dialog.close()),
            btn('btn btn-primary', t('editSaveBtn'), save)),
        );
        dialog.onclose = () => dialog.remove();
        input.onkeydown = (e) => { if (!e.isComposing && e.keyCode !== 229 && e.key === 'Enter') { e.preventDefault(); save(); } };
        document.body.append(dialog);
        dialog.showModal();
        input.select();
      })));
      listEl.append(choice);
    });

    const keepRestBtn = typeof dec === 'object' && 'PartialRevert' in dec && dec.pending?.length
      ? btn('btn btn-subtle keep-rest', t('keepRest', dec.pending.length),
        stop(() => cb.onDecide(c.id, dec.PartialRevert.length === deltas.length ? 'Rejected' : { ...dec, pending: [] })))
      : null;

    drawerInner.append(listEl, previewBar, ...(keepRestBtn ? [keepRestBtn] : []));
    partialDrawer = h('div', 'partial-drawer', drawerInner);
    partialDrawer.dataset.open = String(isPartialOpen);
    syncPartialPreview();
  }

  // Edit button (clean label, shortcut via native tooltip)
  const editBtn = btn('verdict-link verdict-edit-btn', t('editShortCompact'), stop(() => {
    startInlineEdit(span, c, ctx, cb);
  }));
  editBtn.title = `${t('editShort')} (E)`;
  editBtn.dataset.dockRole = 'edit';
  rightGroup.append(editBtn);

  // Secondary More drawer (split diff toggle, notes, false positive, pin boundary)
  const isMoreOpen = Boolean(moreOpenMap.get(c));
  const moreBtn = Object.assign(h('button', 'btn btn-ghost btn-icon verdict-more-btn'), {
    type: 'button', tabIndex: 0, title: t('moreCardOptions'),
  });
  moreBtnRef = moreBtn;
  moreBtn.setAttribute('aria-label', t('moreCardOptions'));
  moreBtn.setAttribute('aria-expanded', String(isMoreOpen));
  moreBtn.append(cardIcon('more'));
  moreBtn.addEventListener('click', stop(() => {
    const nextOpen = !moreOpenMap.get(c);
    moreOpenMap.set(c, nextOpen);
    if (nextOpen && partialOpenMap.get(c) && !proofDrafts.has(c)) {
      partialOpenMap.set(c, false);
      partialBtnRef?.setAttribute('aria-expanded', 'false');
      if (partialDrawer) partialDrawer.dataset.open = 'false';
    }
    moreBtn.setAttribute('aria-expanded', String(nextOpen));
    if (moreDrawer) moreDrawer.dataset.open = String(nextOpen);
  }));
  rightGroup.append(moreBtn);

  const noteInput = Object.assign(h('input', 'note-input'), {
    type: 'text', name: `note_${c.id}`, autocomplete: 'off',
    placeholder: t('notePlaceholder'), value: ctx.notes[c.id] ?? '',
  });
  noteInput.addEventListener('change', () => cb.onSetNote(c.id, noteInput.value));
  noteInput.addEventListener('keydown', (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Enter') { e.preventDefault(); noteInput.blur(); }
    else if (e.key === 'Escape') { e.preventDefault(); noteInput.value = ctx.notes[c.id] ?? ''; noteInput.blur(); }
  });

  const splitToggleBtn = btn('btn btn-ghost', t(splitViewMap.get(c) ? 'viewUnifiedDiff' : 'viewSplitDiff'), stop(() => {
    splitViewMap.set(c, !splitViewMap.get(c));
    syncPaperMarginIndicator(paper, spans, ctx);
  }));
  const fpBtn = btn('btn btn-ghost', t('falsePositiveBtn'), stop(() => cb.onFalsePositive(c.id)));
  fpBtn.title = t('falsePositiveTooltip');
  const moreActions = h('div', 'verdict-more-actions',
    inlineTracked && splitToggleBtn,
    fpBtn,
    origText ? btn('btn btn-ghost', t('pinBoundaryBtn'), stop(() => cb.onPinBoundary(origText))) : null);
  moreDrawer = h('div', 'more-drawer', h('div', 'more-drawer-inner', noteInput, moreActions));
  moreDrawer.dataset.open = String(isMoreOpen);

  actionsRow.append(leftGroup, rightGroup);
  card.replaceChildren(
    metaRow,
    ...notices,
    ...(diffEl ? [diffEl] : []),
    actionsRow,
    ...(partialDrawer ? [partialDrawer] : []),
    moreDrawer,
  );
  if (isNewCard) {
    card.dataset.entered = 'true';
    card.addEventListener('pointermove', (ev) => {
      if (ev.pointerType !== 'mouse') return;
      const r = card.getBoundingClientRect();
      if (!r.width || !r.height) return;
      card.style.setProperty('--mx', `${Math.round(((ev.clientX - r.left) / r.width) * 100)}%`);
      card.style.setProperty('--my', `${Math.round(((ev.clientY - r.top) / r.height) * 100)}%`);
    }, { passive: true });
  }
}

function wirePaperPointerMotion(paper: HTMLElement, getCtx: () => RenderContext, cb: ProofsheetCallbacks): void {
  const already = wiredPointerPapers.has(paper);
  wiredPointerPapers.set(paper, { getCtx, cb });
  if (already) return;
  let rafId = 0;
  let lastEv: PointerEvent | null = null;

  const hideHover = (): void => {
    const hBar = document.getElementById('paper-margin-hover');
    if (hBar) hBar.dataset.visible = 'false';
  };

  const paintHover = (): void => {
    rafId = 0;
    const ev = lastEv;
    if (!ev) { hideHover(); return; }
    const stage = paper.parentElement;
    const hBar = document.getElementById('paper-margin-hover');
    const wired = wiredPointerPapers.get(paper);
    const ctx = wired?.getCtx();
    if (!stage || !hBar || !ctx) { hideHover(); return; }
    const span = spanFrom(ev);
    if (!span || span.isContentEditable) { hideHover(); return; }
    const cid = Number(span.dataset.cid);
    const c = ctx.tape.changes[cid];
    if (!c || cid === ctx.activeCid || !ctx.filters[c.signals.tier]) { hideHover(); return; }
    const para = span.closest<HTMLElement>('p[data-para]') ?? span;
    const stageR = stage.getBoundingClientRect();
    const paraR = para.getBoundingClientRect();
    if (stageR.width === 0 || paraR.height === 0) { hideHover(); return; }

    const top = Math.max(8, Math.round(paraR.top - stageR.top));
    const height = Math.max(20, Math.round(paraR.height));
    hBar.style.transform = `translate3d(0, ${top}px, 0)`;
    hBar.style.height = `${height}px`;
    hBar.dataset.tier = c.signals.tier;
    hBar.dataset.visible = 'true';
  };

  paper.addEventListener('pointermove', (e) => {
    if (e.pointerType !== 'mouse' && e.pointerType !== 'pen') return;
    lastEv = e;
    if (!rafId) rafId = window.requestAnimationFrame(paintHover);
  }, { passive: true });
  paper.parentElement?.addEventListener('pointerleave', () => {
    lastEv = null;
    if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
    hideHover();
  });
  paper.addEventListener('pointerdown', () => { hideHover(); }, { passive: true });
}

export function startInlineEdit(
  span: HTMLElement, c: Change, ctx: RenderContext, cb: ProofsheetCallbacks, fromKey?: string,
): void {
  if (ctx.readOnly || span.isContentEditable || ctx.xray || span.classList.contains('is-xray')) return;
  const before = resolvedTextForChange(c, ctx.view, ctx.decisions[c.id], ctx.readOnly);
  const paper = span.closest<HTMLElement>('#manuscript-paper');

  span.classList.remove('is-deleted-marker', 'is-pending-insert', 'has-inline-phrases', 'is-inline-tracked');
  span.classList.add('is-editing');
  span.textContent = before;
  try { span.contentEditable = 'plaintext-only'; if (!span.isContentEditable) span.contentEditable = 'true'; }
  catch { span.contentEditable = 'true'; }

  const card = paper ? getActiveVerdictCard(paper) : null;
  const prevCardChildren = card ? Array.from(card.childNodes) : [];
  let composing = false;
  const ac = new AbortController();
  const opts = { signal: ac.signal };

  // Root-cause guard against the initiating shortcut key ('e') leaking into contenteditable.
  const openedAt = performance.now();
  if (fromKey) {
    span.addEventListener('beforeinput', (e) => {
      if (performance.now() - openedAt < 120 && e.data?.toLowerCase() === fromKey.toLowerCase()) {
        e.preventDefault();
      }
    }, opts);
  }

  const restoreCard = (): void => {
    if (card && prevCardChildren.length > 0) card.replaceChildren(...prevCardChildren);
  };

  const finish = (commit: boolean): void => {
    if (ac.signal.aborted) return;
    ac.abort();
    const edited = span.textContent ?? '';
    span.classList.remove('is-editing');
    span.removeAttribute('contenteditable');
    span.blur();
    if (commit && edited !== before) {
      cb.onCommitEdit(c.id, edited);
    } else {
      restoreCard();
      updateSpan(span, c, ctx);
      cb.onSelect(c.id);
    }
  };

  if (card) {
    const cancelBtn = btn('btn verdict-btn', tr(ctx.locale, 'editCancelBtn'), () => { finish(false); span.focus({ preventScroll: true }); });
    cancelBtn.title = `${tr(ctx.locale, 'editCancelBtn')} (Esc)`;
    cancelBtn.dataset.dockRole = 'edit-cancel';
    const saveBtn = btn('btn btn-primary verdict-save-btn', tr(ctx.locale, 'editSaveBtn'), () => { finish(true); span.focus({ preventScroll: true }); });
    saveBtn.title = `${tr(ctx.locale, 'editSaveBtn')} (↵)`;
    saveBtn.dataset.dockRole = 'edit-save';
    for (const b of [cancelBtn, saveBtn]) b.addEventListener('mousedown', (e) => e.preventDefault(), opts);
    card.replaceChildren(h('div', 'verdict-actions is-editing-bar',
      h('span', 'verdict-edit-label', tr(ctx.locale, 'editShort')),
      h('div', 'verdict-primary-group', cancelBtn, saveBtn)));
  }

  // Defer focus & caret placement to next microtask so keydown/keypress finishes cleanly.
  queueMicrotask(() => {
    if (ac.signal.aborted) return;
    span.scrollIntoView({ block: 'center', behavior: 'auto' });
    span.focus();
    const sel = window.getSelection();
    if (sel) {
      const r = document.createRange();
      r.selectNodeContents(span);
      r.collapse(false);
      sel.removeAllRanges();
      sel.addRange(r);
    }
  });

  span.addEventListener('compositionstart', () => { composing = true; }, opts);
  span.addEventListener('compositionend', () => { composing = false; }, opts);
  const leaveEditor = (e: FocusEvent) => {
    if (composing || e.relatedTarget === span || (e.relatedTarget instanceof Node && card?.contains(e.relatedTarget))) return;
    finish(true);
  };
  span.addEventListener('blur', leaveEditor, opts);
  card?.addEventListener('focusout', leaveEditor, opts);
  card?.addEventListener('keydown', (e) => {
    if (e.isComposing || e.keyCode === 229 || e.key !== 'Escape') return;
    e.preventDefault();
    finish(false);
    span.focus({ preventScroll: true });
  }, opts);
  span.addEventListener('keydown', (e) => {
    if (composing || e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Tab' && card && !e.shiftKey) {
      e.preventDefault();
      card.querySelector('button')?.focus();
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      finish(true);
      span.focus({ preventScroll: true });
    } else if (e.key === 'Escape') {
      e.preventDefault();
      finish(false);
      span.focus({ preventScroll: true });
    }
  }, opts);
}

export const visibleChanges = (tape: DocumentTape, filters: Record<RiskTier, boolean>): Change[] =>
  tape.changes.filter((c) => filters[c.signals.tier]);

const STRUCT_KIND_KEY: Record<StructuralPartKind, TextKey> = {
  Footnote: 'structFootnote', Endnote: 'structEndnote', Media: 'structMedia',
  HeaderFooter: 'structHeaderFooter', Embedded: 'structEmbedded',
};

export function renderStructuralRows(
  items: StructuralChange[], approvedNotes: Record<string, string>, locale: Locale,
  onToggleNote: (sc: StructuralChange, checked: boolean) => void,
): HTMLElement[] {
  return items.map((sc) => {
    const headLabel = locale === 'en'
      ? `${tr(locale, STRUCT_KIND_KEY[sc.kind])} (${sc.part_name})${sc.risk_kind ? ` — ${tr(locale, sc.risk_kind)}` : ''}`
      : `${tr(locale, STRUCT_KIND_KEY[sc.kind])}（${sc.part_name}）${sc.risk_kind ? `：${tr(locale, sc.risk_kind)}` : ''}`;
    let control: HTMLElement;
    if (sc.patchable) {
      const cb = Object.assign(h('input'), { type: 'checkbox', checked: approvedNotes[sc.id] === sc.rev_text });
      cb.addEventListener('change', () => onToggleNote(sc, cb.checked));
      control = h('label', 'pending-opt', cb, h('span', undefined, tr(locale, 'structApplyNote')));
    } else {
      control = h('span', 'rule-meta', tr(locale, 'structReadonly'));
    }
    const showTextDiff = sc.kind === 'Footnote'
      || sc.kind === 'Endnote'
      || (sc.kind === 'HeaderFooter' && (sc.patchable || Boolean(sc.risk_kind)));
    const diffLine = showTextDiff
      ? h('p', 'group-occ-text', `${tr(locale, 'origTag')}: ${clip(sc.orig_text || '∅', 48)} → ${tr(locale, 'revTag')}: ${clip(sc.rev_text || '∅', 48)}`)
      : null;
    return h('div', 'struct-row', h('div', 'group-occ-head', h('span', 'sweep-item-text', headLabel), control), diffLine);
  });
}

export function formatStructuralAlertHead(items: StructuralChange[], locale: Locale): string {
  const kinds = [...new Set(items.map((x) => x.kind))];
  if (kinds.length === 0) return tr(locale, 'structAlertHead', 0);
  const sep = locale === 'en' ? ' & ' : '、';
  const kindLabel = kinds.map((k) => tr(locale, STRUCT_KIND_KEY[k])).join(sep);
  return tr(locale, 'structKindCount', kindLabel, items.length);
}

export function renderStructuralAlerts(
  el: HTMLElement, tape: DocumentTape, approvedNotes: Record<string, string>, locale: Locale,
  onToggleNote: (sc: StructuralChange, checked: boolean) => void,
): void {
  const items = tape.structural_changes ?? [];
  el.hidden = items.length === 0;
  if (items.length === 0) { el.replaceChildren(); return; }
  el.replaceChildren(
    h('summary', undefined, formatStructuralAlertHead(items, locale)),
    h('div', 'struct-list', ...renderStructuralRows(items, approvedNotes, locale, onToggleNote)),
  );
}
