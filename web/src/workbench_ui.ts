import { tr, type TextKey } from './i18n';
import { btn, displayKindLabel, formatDeltaPill, h, visibleChanges, type ProofsheetCallbacks, type RenderContext } from './proofsheet';
import {
  decisionTag, isResolved, pendingParts, reviewStatus,
  type Change, type DocMeta, type RiskTier,
} from './types';

export interface TriageSidebarOpts {
  pendingOnly: boolean;
  onTogglePendingOnly: (pendingOnly: boolean) => void;
  onBatchRevertSlop: () => void;
  onBatchRevertReverted: () => void;
  onSelectItem: (cid: number) => void;
}

export interface CompletionCardOpts {
  meta: DocMeta;
  roundNum: number;
  hasDeliveryUnchanged: boolean;
  tabConflict: boolean;
  onDownloadFinal: () => void;
  onNextRound: () => void;
  onMoreExports: () => void;
}

const clip = (s: string, max: number): string => (s.length <= max ? s : `${s.slice(0, max)}…`);
const STATE_KEY: Partial<Record<ReturnType<typeof decisionTag>, TextKey>> = {
  Accepted: 'stateAccepted', Rejected: 'stateRejected', PartialRevert: 'statePartial', Edited: 'stateEdited',
};

export const isFullySettled = isResolved;

const PUNCT_ONLY_RE = /^[\s,.;:!?()'"\[\]{}\-–—/，。、；：！？（）“”‘’《》【】·…0-9０-９第零〇一二两三四五六七八九十]+$/;

function scrollPaperIfNeeded(span: HTMLElement | undefined, forceCenter = false): void {
  if (!span) return;
  const mobile = window.innerWidth <= 760;
  const para = span.closest<HTMLElement>('p[data-para]') ?? span;
  const card = para.nextElementSibling?.classList.contains('verdict-card')
    ? (para.nextElementSibling as HTMLElement)
    : null;
  const r = span.getBoundingClientRect();
  const cardBottom = card ? card.getBoundingClientRect().bottom : r.bottom;
  const topBound = mobile ? 68 : 84;
  const bottomClearance = mobile ? 84 : 112;
  const bottomBound = window.innerHeight - bottomClearance;
  if (!forceCenter && r.top >= topBound && cardBottom <= bottomBound) return;
  const targetY = mobile
    ? window.scrollY + r.top - 76
    : window.scrollY + r.top - Math.max(96, Math.round(window.innerHeight * 0.26));
  window.scrollTo({
    top: Math.max(0, targetY),
    behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth',
  });
}
export { scrollPaperIfNeeded };

function scrollRowIfNeeded(row: HTMLElement | null, container: HTMLElement): void {
  if (!row || row.hidden) return;
  const rr = row.getBoundingClientRect();
  const cr = container.getBoundingClientRect();
  if (rr.top >= cr.top + 8 && rr.bottom <= cr.bottom - 8) return;
  row.scrollIntoView({ block: 'nearest', behavior: 'auto' });
}

function isPunctOnlyDelta(d: Change['signals']['deltas'][number]): boolean {
  const o = d.orig_text.trim();
  const r = d.rev_text.trim();
  return (!o || PUNCT_ONLY_RE.test(o)) && (!r || PUNCT_ONLY_RE.test(r));
}

function summarizeDeltas(c: Change, ctx: RenderContext): string {
  const deltas = c.signals.deltas;
  if (deltas.length === 0) return clip(ctx.view.orig(c.orig) || ctx.view.rev(c.rev), 26);
  if (deltas.length === 1) return formatDeltaPill(deltas[0]);
  const meaningful = deltas.filter((d) => !isPunctOnlyDelta(d));
  const pool = meaningful.length > 0 ? meaningful : deltas;
  // Prefer substantive deletions / content changes over tiny punctuation diffs.
  const ranked = [...pool].sort((a, b) => {
    const score = (d: typeof a): number => {
      const len = Math.max(d.orig_text.length, d.rev_text.length);
      return (/[0-9０-９%]/.test(d.orig_text + d.rev_text) ? 200 : 0) + (d.kind === 'Delete' && len >= 6 ? 120 : 0) + len;
    };
    return score(b) - score(a);
  });
  const first = formatDeltaPill(ranked[0]);
  return first;
}

function syncGlidePill(rail: HTMLElement, activeRow: HTMLElement | null): void {
  let pill = rail.querySelector<HTMLElement>(':scope > .sidebar-glide-pill');
  if (!pill) {
    pill = h('div', 'sidebar-glide-pill');
    pill.setAttribute('aria-hidden', 'true');
    rail.prepend(pill);
  }
  if (!activeRow || activeRow.hidden) {
    pill.dataset.visible = 'false';
    return;
  }
  const top = activeRow.offsetTop;
  const height = activeRow.offsetHeight;
  if (height === 0) {
    pill.dataset.visible = 'false';
    return;
  }
  pill.style.transform = `translate3d(0, ${top}px, 0)`;
  pill.style.height = `${height}px`;
  pill.dataset.visible = 'true';
}

const TIER_ORDER: readonly { tier: RiskTier; labelKey: TextKey }[] = [
  { tier: 'SemanticRisk', labelKey: 'tier1Short' },
  { tier: 'VoiceSlop', labelKey: 'tier2Short' },
  { tier: 'SurfaceCopyedit', labelKey: 'tier3Short' },
];

export function renderTriageSidebar(
  els: { rail: HTMLElement; scopeBtn: HTMLButtonElement },
  ctx: RenderContext,
  _cb: ProofsheetCallbacks,
  opts: TriageSidebarOpts,
): void {
  const t = (k: TextKey, ...a: (string | number)[]): string => tr(ctx.locale, k, ...a);
  const allItems = visibleChanges(ctx.tape, ctx.filters);

  if (allItems.length === 0) {
    const emptyKey: TextKey = ctx.cumulMode === 'final' ? 'cumulEmptyFinal' : ctx.cumulMode === 'raw' ? 'cumulEmptyRaw' : 'emptyMargin';
    els.rail.replaceChildren(h('p', 'empty-state', t(emptyKey)));
    els.scopeBtn.hidden = true;
    return;
  }

  let resolvedCount = 0;
  for (const c of allItems) {
    if (isFullySettled(ctx.decisions[c.id])) resolvedCount += 1;
  }

  const prevPill = els.rail.querySelector<HTMLElement>(':scope > .sidebar-glide-pill');
  const frag = document.createDocumentFragment();
  if (prevPill) frag.append(prevPill);

  let activeRowEl: HTMLButtonElement | null = null;
  let renderedCount = 0;

  for (const { tier, labelKey } of TIER_ORDER) {
    if (!ctx.filters[tier]) continue;
    const tierItems = allItems.filter((c) => c.signals.tier === tier);
    const openCount = tierItems.filter((c) => pendingParts(ctx.decisions[c.id], c) > 0).length;
    const shownItems = opts.pendingOnly
      ? (openCount === 0 ? [] : tierItems.filter((c) => !isFullySettled(ctx.decisions[c.id]) || c.id === ctx.activeCid))
      : tierItems;
    if (shownItems.length === 0) continue;
    const groupCount = opts.pendingOnly ? openCount : shownItems.length;
    const groupHead = h('div', 'sidebar-group-head',
      h('span', 'sidebar-group-label', t(labelKey), h('span', 'sidebar-group-count', String(groupCount))));

    if (!ctx.readOnly && tier === 'VoiceSlop' && openCount > 0) {
      groupHead.append(btn('sidebar-group-action', t('batchRevertAll'), (e) => {
        e.stopPropagation();
        opts.onBatchRevertSlop();
      }));
    } else if (!ctx.readOnly && tier === 'SemanticRisk') {
      const revertedOpen = tierItems.filter((c) => c.signals.reverted_before && pendingParts(ctx.decisions[c.id], c) > 0).length;
      if (revertedOpen > 0) {
        groupHead.append(btn('sidebar-group-action', t('railBatchReverted', revertedOpen), (e) => {
          e.stopPropagation();
          opts.onBatchRevertReverted();
        }));
      }
    }
    frag.append(groupHead);

    for (const c of shownItems) {
      const dec = ctx.decisions[c.id];
      const settled = isFullySettled(dec);
      const active = ctx.activeCid === c.id;
      const paraIdx = c.orig.paragraph ?? c.rev.paragraph ?? 0;
      const dot = h('span', 'risk-dot');
      dot.dataset.tier = tier;
      dot.dataset.resolved = String(settled);

      const stKey = !ctx.readOnly && settled ? STATE_KEY[decisionTag(dec)] : undefined;
      const rightLabel = stKey ? t(stKey) : t('paraRef', paraIdx + 1);
      const row = Object.assign(
        h('button', active ? 'index-row is-active' : 'index-row',
          dot,
          h('span', 'index-title', displayKindLabel(c, ctx.locale)),
          h('span', 'index-para', rightLabel),
          h('span', 'index-snippet', summarizeDeltas(c, ctx))),
        { type: 'button', tabIndex: 0 },
      );
      row.dataset.cid = String(c.id);
      row.dataset.resolved = String(settled);
      row.setAttribute('aria-current', active ? 'true' : 'false');
      row.addEventListener('click', () => opts.onSelectItem(c.id));
      frag.append(row);
      if (active) activeRowEl = row;
      renderedCount += 1;
    }
  }

  if (renderedCount === 0) {
    frag.append(h('p', 'empty-state', t('deckDone')));
  }

  els.rail.replaceChildren(frag);
  scrollRowIfNeeded(activeRowEl, els.rail);
  syncGlidePill(els.rail, activeRowEl);
  requestAnimationFrame(() => syncGlidePill(els.rail, activeRowEl));

  if (ctx.readOnly || resolvedCount === 0) {
    els.scopeBtn.hidden = true;
  } else {
    els.scopeBtn.hidden = false;
    els.scopeBtn.textContent = opts.pendingOnly
      ? `${t('resolvedFoldLabel', resolvedCount)} ›`
      : t('onlyPendingToggle');
    els.scopeBtn.onclick = () => opts.onTogglePendingOnly(!opts.pendingOnly);
  }
}

export function renderCompletionCard(
  el: HTMLElement, ctx: RenderContext, opts: CompletionCardOpts,
): boolean {
  if (ctx.readOnly) {
    el.hidden = true;
    return false;
  }
  let pendingRisk = 0;
  let adopted = 0;
  let kept = 0;
  let wordingKept = 0;
  for (const c of ctx.tape.changes) {
    const st = reviewStatus(c, ctx.decisions[c.id]);
    if (st === 'review') pendingRisk += 1;
    else if (st === 'PartialRevert') {
      if (pendingParts(ctx.decisions[c.id], c)) pendingRisk += 1;
      else adopted += 1;
    } else if (st === 'Accepted' || st === 'Edited') adopted += 1;
    else if (st === 'Rejected') kept += 1;
    else if (st === 'wording') wordingKept += 1;
  }

  const totalReviewed = adopted + kept;
  if (pendingRisk > 0 || totalReviewed === 0) {
    el.hidden = true;
    return false;
  }

  const t = (k: TextKey, ...a: (string | number)[]): string => tr(ctx.locale, k, ...a);
  const wasHidden = el.hidden;
  el.hidden = false;

  const checkSvg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  checkSvg.setAttribute('class', 'completion-check-svg');
  checkSvg.setAttribute('viewBox', '0 0 24 24');
  checkSvg.setAttribute('width', '20');
  checkSvg.setAttribute('height', '20');
  checkSvg.setAttribute('fill', 'none');
  checkSvg.setAttribute('aria-hidden', 'true');
  const circle = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
  circle.setAttribute('class', 'completion-ring-path');
  circle.setAttribute('cx', '12');
  circle.setAttribute('cy', '12');
  circle.setAttribute('r', '10');
  circle.setAttribute('stroke', 'currentColor');
  circle.setAttribute('stroke-width', '1.6');
  circle.setAttribute('opacity', '0.45');
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('class', 'completion-check-path');
  path.setAttribute('d', 'M7.75 12.25 10.6 15.1 16.5 9');
  path.setAttribute('stroke', 'currentColor');
  path.setAttribute('stroke-width', '2');
  path.setAttribute('stroke-linecap', 'round');
  path.setAttribute('stroke-linejoin', 'round');
  checkSvg.append(circle, path);

  const subText = wordingKept > 0
    ? t('allReviewedSubWording', adopted, kept, wordingKept)
    : t('allReviewedSub', adopted, kept);
  const dlLabel = opts.meta.origDocxBytes ? t('dlFinalDocx') : t('dlFinalMd');
  const dlBtn = btn('btn btn-primary completion-dl-btn', dlLabel, opts.onDownloadFinal);
  dlBtn.disabled = opts.tabConflict;

  const nextBtn = !opts.meta.isBuiltInSample
    ? btn('btn btn-subtle completion-next-btn',
      t(opts.hasDeliveryUnchanged ? 'fromDelivery' : 'railNextBtn', opts.roundNum + 1),
      opts.onNextRound)
    : null;
  if (nextBtn) nextBtn.disabled = opts.tabConflict;

  const moreBtn = btn('verdict-link completion-more-btn', t('moreExportsShort'), opts.onMoreExports);

  el.replaceChildren(
    h('div', 'completion-head', checkSvg, h('h3', 'completion-title', t('allReviewedTitle', totalReviewed))),
    h('p', 'completion-sub', subText),
    h('div', 'completion-actions',
      h('div', 'verdict-primary-group', dlBtn, nextBtn),
      moreBtn),
  );
  if (wasHidden) el.dataset.justRevealed = 'true';
  return true;
}

export function syncMobileNavSheet(
  els: { sheet: HTMLElement; label: HTMLElement; pos: HTMLElement; prevBtn: HTMLButtonElement; nextBtn: HTMLButtonElement },
  ctx: RenderContext,
): void {
  const items = visibleChanges(ctx.tape, ctx.filters);
  if (items.length === 0 || ctx.readOnly) {
    els.sheet.hidden = true;
    return;
  }
  const openItems = items.filter((c) => !isFullySettled(ctx.decisions[c.id]));
  const active = ctx.activeCid !== null ? ctx.tape.changes[ctx.activeCid] : undefined;
  const pool = openItems.length > 0 ? openItems : items;
  const idx = active ? Math.max(0, pool.findIndex((c) => c.id === active.id)) : 0;
  const shown = active ?? pool[0];
  els.sheet.hidden = false;
  els.label.textContent = displayKindLabel(shown, ctx.locale);
  els.pos.textContent = `${idx + 1} / ${pool.length}`;
  els.prevBtn.disabled = items.length <= 1;
  els.nextBtn.disabled = items.length <= 1;
}
