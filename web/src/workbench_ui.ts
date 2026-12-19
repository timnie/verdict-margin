import { tr, type TextKey } from './i18n';
import { displayKindLabel, formatDeltaPill, h, type ProofsheetCallbacks, type RenderContext } from './proofsheet';
import {
  decisionTag, isResolved, pendingParts, reviewStatus,
  type Change, type DocMeta, type Locale, type RiskTier,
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
  let best = pool[0];
  let bestScore = -1;
  for (const d of pool) {
    const len = Math.max(d.orig_text.length, d.rev_text.length);
    const score = (/[0-9０-９%]/.test(d.orig_text + d.rev_text) ? 200 : 0)
      + (d.kind === 'Delete' && len >= 6 ? 120 : 0)
      + len;
    if (score > bestScore) {
      bestScore = score;
      best = d;
    }
  }
  return formatDeltaPill(best);
}

interface CachedRowCopy {
  locale: Locale;
  title: string;
  snippet: string;
}
const rowCopyCache = new WeakMap<Change, CachedRowCopy>();

function getRowCopy(c: Change, ctx: RenderContext): CachedRowCopy {
  const hit = rowCopyCache.get(c);
  if (hit && hit.locale === ctx.locale) return hit;
  const next: CachedRowCopy = {
    locale: ctx.locale,
    title: displayKindLabel(c, ctx.locale),
    snippet: summarizeDeltas(c, ctx),
  };
  rowCopyCache.set(c, next);
  return next;
}

const TIER_ORDER: readonly { tier: RiskTier; labelKey: TextKey }[] = [
  { tier: 'SemanticRisk', labelKey: 'tier1Short' },
  { tier: 'VoiceSlop', labelKey: 'tier2Short' },
  { tier: 'SurfaceCopyedit', labelKey: 'tier3Short' },
];

type RailEntry =
  | {
      kind: 'group';
      tier: RiskTier;
      label: string;
      count: number;
      actionKind: 'slop' | 'reverted' | null;
      actionLabel: string;
    }
  | {
      kind: 'row';
      change: Change;
      tier: RiskTier;
    };

interface RowHandle {
  el: HTMLButtonElement;
  dot: HTMLSpanElement;
  title: HTMLSpanElement;
  para: HTMLSpanElement;
  snippet: HTMLSpanElement;
  cid: number;
  tier: RiskTier | '';
  resolved: boolean | null;
  active: boolean | null;
  titleText: string;
  paraText: string;
  snippetText: string;
}

interface GroupHandle {
  el: HTMLDivElement;
  labelText: Text;
  countEl: HTMLSpanElement;
  actionBtn: HTMLButtonElement | null;
  actionKind: 'slop' | 'reverted' | null;
  labelStr: string;
  countStr: string;
  actionStr: string;
}

interface RailMetrics {
  padTop: number;
  rowHeight: number;
  headHeight: number;
  headActionHeight: number;
  measuredRow: boolean;
  measuredHead: boolean;
  measuredHeadAction: boolean;
}

interface RailController {
  rail: HTMLElement;
  pill: HTMLDivElement;
  track: HTMLDivElement;
  emptyEl: HTMLParagraphElement | null;
  entries: RailEntry[];
  offsets: Float64Array;
  totalHeight: number;
  activeIdx: number;
  virtualized: boolean;
  startIdx: number;
  endIdx: number;
  scrollTop: number;
  viewportHeight: number;
  metrics: RailMetrics;
  mountedRows: Map<number, RowHandle>;
  rowPool: RowHandle[];
  groupsByTier: Map<RiskTier, GroupHandle>;
  ctx: RenderContext | null;
  opts: TriageSidebarOpts | null;
  lastActiveCid: number | null;
  lastTape: RenderContext['tape'] | null;
  lastPendingOnly: boolean | null;
  scrollRaf: number;
  measureRaf: number;
}

const VIRTUAL_THRESHOLD = 48;
const OVERSCAN_ROWS = 8;
const ROW_GAP = 2;

const railControllers = new WeakMap<HTMLElement, RailController>();

function createRowHandle(): RowHandle {
  const dot = h('span', 'risk-dot');
  const title = h('span', 'index-title');
  const para = h('span', 'index-para');
  const snippet = h('span', 'index-snippet');
  const el = Object.assign(
    h('button', 'index-row', dot, title, para, snippet),
    { type: 'button', tabIndex: 0 },
  );
  return {
    el, dot, title, para, snippet,
    cid: -1, tier: '', resolved: null, active: null,
    titleText: '', paraText: '', snippetText: '',
  };
}

function patchRowHandle(handle: RowHandle, c: Change, tier: RiskTier, ctx: RenderContext): void {
  const dec = ctx.decisions[c.id];
  const settled = isFullySettled(dec);
  const active = ctx.activeCid === c.id;

  if (handle.cid !== c.id) {
    handle.cid = c.id;
    handle.el.dataset.cid = String(c.id);
  }
  if (handle.tier !== tier) {
    handle.tier = tier;
    handle.dot.dataset.tier = tier;
  }
  if (handle.resolved !== settled) {
    handle.resolved = settled;
    const s = String(settled);
    handle.el.dataset.resolved = s;
    handle.dot.dataset.resolved = s;
  }
  if (handle.active !== active) {
    handle.active = active;
    handle.el.classList.toggle('is-active', active);
    handle.el.setAttribute('aria-current', active ? 'true' : 'false');
  }

  const copy = getRowCopy(c, ctx);
  if (handle.titleText !== copy.title) {
    handle.titleText = copy.title;
    handle.title.textContent = copy.title;
  }
  if (handle.snippetText !== copy.snippet) {
    handle.snippetText = copy.snippet;
    handle.snippet.textContent = copy.snippet;
  }

  const stKey = !ctx.readOnly && settled ? STATE_KEY[decisionTag(dec)] : undefined;
  const rightLabel = stKey
    ? tr(ctx.locale, stKey)
    : tr(ctx.locale, 'paraRef', (c.orig.paragraph ?? c.rev.paragraph ?? 0) + 1);
  if (handle.paraText !== rightLabel) {
    handle.paraText = rightLabel;
    handle.para.textContent = rightLabel;
  }
}

function getOrPatchGroupHandle(
  ctrl: RailController,
  entry: Extract<RailEntry, { kind: 'group' }>,
): GroupHandle {
  let handle = ctrl.groupsByTier.get(entry.tier);
  if (!handle) {
    const labelText = document.createTextNode(entry.label);
    const countEl = h('span', 'sidebar-group-count', String(entry.count));
    const el = h('div', 'sidebar-group-head', h('span', 'sidebar-group-label', labelText, countEl));
    handle = {
      el, labelText, countEl, actionBtn: null, actionKind: null,
      labelStr: entry.label, countStr: String(entry.count), actionStr: '',
    };
    ctrl.groupsByTier.set(entry.tier, handle);
  }
  if (handle.labelStr !== entry.label) {
    handle.labelStr = entry.label;
    handle.labelText.data = entry.label;
  }
  const countStr = String(entry.count);
  if (handle.countStr !== countStr) {
    handle.countStr = countStr;
    handle.countEl.textContent = countStr;
  }
  if (entry.actionKind) {
    if (!handle.actionBtn) {
      const b = Object.assign(h('button', 'sidebar-group-action'), { type: 'button', tabIndex: 0 });
      handle.actionBtn = b;
      handle.el.append(b);
    }
    if (handle.actionKind !== entry.actionKind) {
      handle.actionKind = entry.actionKind;
      handle.actionBtn.dataset.batchAction = entry.actionKind;
    }
    if (handle.actionStr !== entry.actionLabel) {
      handle.actionStr = entry.actionLabel;
      handle.actionBtn.textContent = entry.actionLabel;
    }
  } else if (handle.actionBtn) {
    handle.actionBtn.remove();
    handle.actionBtn = null;
    handle.actionKind = null;
    handle.actionStr = '';
  }
  return handle;
}

function entryHeight(e: RailEntry, m: RailMetrics): number {
  if (e.kind === 'row') return m.rowHeight;
  return e.actionKind ? m.headActionHeight : m.headHeight;
}

function computeLayout(ctrl: RailController): void {
  const { entries, metrics } = ctrl;
  const n = entries.length;
  if (ctrl.offsets.length < n) {
    ctrl.offsets = new Float64Array(Math.max(n, 64));
  }
  let y = 0;
  for (let i = 0; i < n; i += 1) {
    ctrl.offsets[i] = y;
    y += entryHeight(entries[i], metrics);
    if (i + 1 < n) y += ROW_GAP;
  }
  ctrl.totalHeight = y;
}

function findFirstVisibleIndex(ctrl: RailController, targetY: number): number {
  const n = ctrl.entries.length;
  let lo = 0;
  let hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    const bottom = ctrl.offsets[mid] + entryHeight(ctrl.entries[mid], ctrl.metrics);
    if (bottom < targetY) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function updatePillFromModel(ctrl: RailController): void {
  const { pill, activeIdx, entries, offsets, metrics, startIdx } = ctrl;
  if (activeIdx < 0 || activeIdx >= entries.length) {
    pill.dataset.visible = 'false';
    return;
  }
  if (!ctrl.virtualized) {
    const activeEntry = entries[activeIdx];
    const row = activeEntry.kind === 'row' ? ctrl.mountedRows.get(activeEntry.change.id)?.el : null;
    if (row && row.offsetHeight > 0) {
      pill.style.transform = `translate3d(0, ${row.offsetTop}px, 0)`;
      pill.style.height = `${row.offsetHeight}px`;
      pill.dataset.visible = 'true';
      return;
    }
  }
  // Exact pixel offset relative to #margin-rail without forcing synchronous reflow.
  const basePad = ctrl.virtualized ? Math.round(offsets[startIdx] ?? 0) : 0;
  const relOffset = ctrl.virtualized ? (offsets[activeIdx] - (offsets[startIdx] ?? 0)) : offsets[activeIdx];
  const top = metrics.padTop + basePad + relOffset;
  pill.style.transform = `translate3d(0, ${Math.round(top)}px, 0)`;
  pill.style.height = `${Math.round(metrics.rowHeight)}px`;
  pill.dataset.visible = 'true';
}

function scheduleMeasureAndAlign(ctrl: RailController): void {
  if (ctrl.measureRaf) return;
  ctrl.measureRaf = window.requestAnimationFrame(() => {
    ctrl.measureRaf = 0;
    if (!ctrl.rail.isConnected || !ctrl.track.isConnected) return;
    const { rail, metrics } = ctrl;
    const ch = rail.clientHeight;
    if (ch === 0) return;
    ctrl.viewportHeight = ch;

    let metricsChanged = false;
    const padTop = parseFloat(getComputedStyle(rail).paddingTop);
    if (Number.isFinite(padTop) && Math.abs(padTop - metrics.padTop) > 0.25) {
      metrics.padTop = padTop;
      metricsChanged = true;
    }

    if (!metrics.measuredRow) {
      const anyRow = ctrl.mountedRows.values().next().value;
      if (anyRow) {
        const rh = anyRow.el.getBoundingClientRect().height;
        if (rh > 10) {
          metrics.measuredRow = true;
          if (Math.abs(rh - metrics.rowHeight) > 0.05) {
            metrics.rowHeight = rh;
            metricsChanged = true;
          }
        }
      }
    }

    for (const gh of ctrl.groupsByTier.values()) {
      if (!gh.el.isConnected) continue;
      const hh = gh.el.getBoundingClientRect().height;
      if (hh <= 10) continue;
      if (gh.actionBtn) {
        if (!metrics.measuredHeadAction || Math.abs(hh - metrics.headActionHeight) > 0.05) {
          metrics.measuredHeadAction = true;
          if (Math.abs(hh - metrics.headActionHeight) > 0.05) {
            metrics.headActionHeight = hh;
            metricsChanged = true;
          }
        }
      } else if (!metrics.measuredHead || Math.abs(hh - metrics.headHeight) > 0.05) {
        metrics.measuredHead = true;
        if (Math.abs(hh - metrics.headHeight) > 0.05) {
          metrics.headHeight = hh;
          metricsChanged = true;
        }
      }
    }

    if (metricsChanged && ctrl.entries.length > 0) {
      computeLayout(ctrl);
      if (ctrl.virtualized) {
        ctrl.track.style.height = `${Math.ceil(ctrl.totalHeight)}px`;
        ctrl.track.style.paddingTop = `${Math.round(ctrl.offsets[ctrl.startIdx] ?? 0)}px`;
      }
    }

    // Snap pill to exact live DOM geometry if active row is mounted and visible.
    if (ctrl.activeIdx >= 0 && ctrl.activeIdx < ctrl.entries.length) {
      const activeEntry = ctrl.entries[ctrl.activeIdx];
      const activeRow = activeEntry.kind === 'row' ? ctrl.mountedRows.get(activeEntry.change.id)?.el : null;
      if (activeRow && activeRow.offsetHeight > 0) {
        ctrl.pill.style.transform = `translate3d(0, ${activeRow.offsetTop}px, 0)`;
        ctrl.pill.style.height = `${activeRow.offsetHeight}px`;
        ctrl.pill.dataset.visible = 'true';
        return;
      }
    }
    updatePillFromModel(ctrl);
  });
}

function clearTrackNodes(ctrl: RailController): void {
  for (const rh of ctrl.mountedRows.values()) {
    rh.el.remove();
    ctrl.rowPool.push(rh);
  }
  ctrl.mountedRows.clear();
  for (const gh of ctrl.groupsByTier.values()) {
    if (gh.el.parentElement === ctrl.track) gh.el.remove();
  }
  if (ctrl.emptyEl && ctrl.emptyEl.parentElement === ctrl.track) {
    ctrl.emptyEl.remove();
  }
}

function reconcileWindow(ctrl: RailController, forcePatch: boolean): void {
  const { entries, track, ctx } = ctrl;
  if (!ctx || entries.length === 0) return;

  if (ctrl.emptyEl && ctrl.emptyEl.parentElement === track) {
    ctrl.emptyEl.remove();
  }

  let startIdx = 0;
  let endIdx = entries.length;
  if (ctrl.virtualized) {
    const viewH = ctrl.viewportHeight > 0 ? ctrl.viewportHeight : (ctrl.rail.clientHeight || 800);
    if (ctrl.viewportHeight === 0 && viewH > 0) ctrl.viewportHeight = viewH;
    const overscanPx = OVERSCAN_ROWS * (ctrl.metrics.rowHeight + ROW_GAP);
    const topBound = Math.max(0, ctrl.scrollTop - ctrl.metrics.padTop - overscanPx);
    const botBound = Math.max(0, ctrl.scrollTop - ctrl.metrics.padTop + viewH + overscanPx);
    startIdx = findFirstVisibleIndex(ctrl, topBound);
    endIdx = Math.min(entries.length, findFirstVisibleIndex(ctrl, botBound) + 1);
    if (endIdx <= startIdx) endIdx = Math.min(entries.length, startIdx + 1);
  }

  if (!forcePatch && startIdx === ctrl.startIdx && endIdx === ctrl.endIdx) {
    return;
  }
  ctrl.startIdx = startIdx;
  ctrl.endIdx = endIdx;

  if (ctrl.virtualized) {
    track.style.height = `${Math.ceil(ctrl.totalHeight)}px`;
    track.style.paddingTop = `${Math.round(ctrl.offsets[startIdx] ?? 0)}px`;
  } else {
    if (track.style.height) track.style.height = '';
    if (track.style.paddingTop) track.style.paddingTop = '';
  }

  // Collect keys needed in this window so we recycle departing rows BEFORE acquiring new ones.
  const keepCids = new Set<number>();
  const keepTiers = new Set<RiskTier>();
  for (let i = startIdx; i < endIdx; i += 1) {
    const e = entries[i];
    if (e.kind === 'row') keepCids.add(e.change.id);
    else keepTiers.add(e.tier);
  }

  for (const [cid, rh] of ctrl.mountedRows) {
    if (!keepCids.has(cid)) {
      rh.el.remove();
      ctrl.mountedRows.delete(cid);
      ctrl.rowPool.push(rh);
    }
  }
  for (const [tier, gh] of ctrl.groupsByTier) {
    if (!keepTiers.has(tier) && gh.el.parentElement === track) {
      gh.el.remove();
    }
  }

  const desired: HTMLElement[] = new Array(endIdx - startIdx);
  for (let i = startIdx; i < endIdx; i += 1) {
    const e = entries[i];
    if (e.kind === 'group') {
      desired[i - startIdx] = getOrPatchGroupHandle(ctrl, e).el;
    } else {
      let rh = ctrl.mountedRows.get(e.change.id);
      if (!rh) {
        rh = ctrl.rowPool.pop() ?? createRowHandle();
        ctrl.mountedRows.set(e.change.id, rh);
      }
      patchRowHandle(rh, e.change, e.tier, ctx);
      desired[i - startIdx] = rh.el;
    }
  }

  // Minimal in-place DOM child reconciliation (preserves untouched sibling nodes!).
  for (let i = 0; i < desired.length; i += 1) {
    const want = desired[i];
    const cur = track.children[i];
    if (cur !== want) {
      track.insertBefore(want, cur ?? null);
    }
  }
  while (track.children.length > desired.length) {
    track.lastElementChild?.remove();
  }
}

function getRailController(rail: HTMLElement): RailController {
  let ctrl = railControllers.get(rail);
  if (!ctrl) {
    const pill = h('div', 'sidebar-glide-pill');
    pill.setAttribute('aria-hidden', 'true');
    const track = h('div', 'rail-virtual-track');
    ctrl = {
      rail,
      pill,
      track,
      emptyEl: null,
      entries: [],
      offsets: new Float64Array(64),
      totalHeight: 0,
      activeIdx: -1,
      virtualized: false,
      startIdx: -1,
      endIdx: -1,
      scrollTop: 0,
      viewportHeight: 0,
      metrics: {
        padTop: 12,
        rowHeight: 50,
        headHeight: 37.25,
        headActionHeight: 40,
        measuredRow: false,
        measuredHead: false,
        measuredHeadAction: false,
      },
      mountedRows: new Map(),
      rowPool: [],
      groupsByTier: new Map(),
      ctx: null,
      opts: null,
      lastActiveCid: null,
      lastTape: null,
      lastPendingOnly: null,
      scrollRaf: 0,
      measureRaf: 0,
    };
    railControllers.set(rail, ctrl);

    const c = ctrl;
    rail.addEventListener('click', (e) => {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || !c.opts) return;
      const actionBtn = target.closest<HTMLButtonElement>('.sidebar-group-action');
      if (actionBtn) {
        e.stopPropagation();
        if (actionBtn.dataset.batchAction === 'slop') c.opts.onBatchRevertSlop();
        else if (actionBtn.dataset.batchAction === 'reverted') c.opts.onBatchRevertReverted();
        return;
      }
      const row = target.closest<HTMLElement>('.index-row');
      if (row && row.dataset.cid !== undefined) {
        c.opts.onSelectItem(Number(row.dataset.cid));
      }
    });

    rail.addEventListener('scroll', () => {
      c.scrollTop = rail.scrollTop;
      if (!c.virtualized || c.entries.length === 0) return;
      if (c.scrollRaf) return;
      c.scrollRaf = window.requestAnimationFrame(() => {
        c.scrollRaf = 0;
        c.scrollTop = rail.scrollTop;
        reconcileWindow(c, false);
      });
    }, { passive: true });

    if (typeof ResizeObserver !== 'undefined') {
      new ResizeObserver(() => {
        const ch = rail.clientHeight;
        if (ch === 0) return;
        const heightChanged = Math.abs(ch - c.viewportHeight) > 1;
        c.viewportHeight = ch;
        c.metrics.measuredRow = false;
        c.metrics.measuredHead = false;
        c.metrics.measuredHeadAction = false;
        if (heightChanged && c.virtualized && c.entries.length > 0) {
          reconcileWindow(c, false);
        }
        if (c.entries.length > 0) scheduleMeasureAndAlign(c);
      }).observe(rail);
    }
  }

  // Re-attach shell if skeleton or external code replaced #margin-rail children.
  if (ctrl.pill.parentElement !== rail || ctrl.track.parentElement !== rail) {
    clearTrackNodes(ctrl);
    ctrl.startIdx = -1;
    ctrl.endIdx = -1;
    rail.replaceChildren(ctrl.pill, ctrl.track);
  }
  return ctrl;
}

export function syncSidebarGlidePill(rail: HTMLElement): void {
  const ctrl = railControllers.get(rail);
  if (!ctrl || ctrl.entries.length === 0) return;
  scheduleMeasureAndAlign(ctrl);
}

export function renderTriageSidebar(
  els: { rail: HTMLElement; scopeBtn: HTMLButtonElement },
  ctx: RenderContext,
  _cb: ProofsheetCallbacks,
  opts: TriageSidebarOpts,
): void {
  const ctrl = getRailController(els.rail);
  ctrl.ctx = ctx;
  ctrl.opts = opts;

  const t = (k: TextKey, ...a: (string | number)[]): string => tr(ctx.locale, k, ...a);

  // Single-pass tier bucketing & counts (zero intermediate array churn across 1,000+ changes).
  const byTier: Record<RiskTier, Change[]> = {
    SemanticRisk: [],
    VoiceSlop: [],
    SurfaceCopyedit: [],
  };
  const openByTier: Record<RiskTier, number> = {
    SemanticRisk: 0,
    VoiceSlop: 0,
    SurfaceCopyedit: 0,
  };
  let totalVisible = 0;
  let resolvedCount = 0;
  let revertedOpen = 0;

  for (const c of ctx.tape.changes) {
    const tier = c.signals.tier;
    if (!ctx.filters[tier]) continue;
    totalVisible += 1;
    const dec = ctx.decisions[c.id];
    const settled = isFullySettled(dec);
    if (settled) resolvedCount += 1;
    const isOpen = pendingParts(dec, c) > 0;
    if (isOpen) {
      openByTier[tier] += 1;
      if (tier === 'SemanticRisk' && c.signals.reverted_before) revertedOpen += 1;
    }
    if (!opts.pendingOnly || !settled || c.id === ctx.activeCid) {
      byTier[tier].push(c);
    }
  }

  if (totalVisible === 0) {
    const emptyKey: TextKey = ctx.cumulMode === 'final' ? 'cumulEmptyFinal' : ctx.cumulMode === 'raw' ? 'cumulEmptyRaw' : 'emptyMargin';
    clearTrackNodes(ctrl);
    ctrl.entries = [];
    ctrl.activeIdx = -1;
    ctrl.virtualized = false;
    ctrl.startIdx = -1;
    ctrl.endIdx = -1;
    ctrl.track.style.height = '';
    ctrl.track.style.paddingTop = '';
    ctrl.pill.dataset.visible = 'false';
    const empty = ctrl.emptyEl ?? (ctrl.emptyEl = h('p', 'empty-state'));
    empty.textContent = t(emptyKey);
    ctrl.track.append(empty);
    els.scopeBtn.hidden = true;
    ctrl.lastActiveCid = ctx.activeCid;
    ctrl.lastTape = ctx.tape;
    ctrl.lastPendingOnly = opts.pendingOnly;
    return;
  }

  const entries: RailEntry[] = [];
  let activeIdx = -1;
  let rowCount = 0;

  for (const { tier, labelKey } of TIER_ORDER) {
    if (!ctx.filters[tier]) continue;
    const openCount = openByTier[tier];
    const shownItems = opts.pendingOnly && openCount === 0 ? [] : byTier[tier];
    if (shownItems.length === 0) continue;

    let actionKind: 'slop' | 'reverted' | null = null;
    let actionLabel = '';
    if (!ctx.readOnly && tier === 'VoiceSlop' && openCount > 0) {
      actionKind = 'slop';
      actionLabel = t('batchRevertAll');
    } else if (!ctx.readOnly && tier === 'SemanticRisk' && revertedOpen > 0) {
      actionKind = 'reverted';
      actionLabel = t('railBatchReverted', revertedOpen);
    }

    entries.push({
      kind: 'group',
      tier,
      label: t(labelKey),
      count: opts.pendingOnly ? openCount : shownItems.length,
      actionKind,
      actionLabel,
    });

    for (const c of shownItems) {
      if (c.id === ctx.activeCid) activeIdx = entries.length;
      entries.push({ kind: 'row', change: c, tier });
      rowCount += 1;
    }
  }

  if (rowCount === 0) {
    clearTrackNodes(ctrl);
    ctrl.entries = [];
    ctrl.activeIdx = -1;
    ctrl.virtualized = false;
    ctrl.startIdx = -1;
    ctrl.endIdx = -1;
    ctrl.track.style.height = '';
    ctrl.track.style.paddingTop = '';
    ctrl.pill.dataset.visible = 'false';
    const empty = ctrl.emptyEl ?? (ctrl.emptyEl = h('p', 'empty-state'));
    empty.textContent = t('deckDone');
    ctrl.track.append(empty);
  } else {
    const navChanged = ctrl.lastActiveCid !== ctx.activeCid
      || ctrl.lastTape !== ctx.tape
      || ctrl.lastPendingOnly !== opts.pendingOnly;
    const tapeChanged = ctrl.lastTape !== ctx.tape;

    ctrl.entries = entries;
    ctrl.activeIdx = activeIdx;
    ctrl.virtualized = entries.length > VIRTUAL_THRESHOLD;
    computeLayout(ctrl);

    if (tapeChanged) {
      ctrl.scrollTop = 0;
      els.rail.scrollTop = 0;
      ctrl.metrics.measuredRow = false;
      ctrl.metrics.measuredHead = false;
      ctrl.metrics.measuredHeadAction = false;
    } else {
      ctrl.scrollTop = els.rail.scrollTop;
    }

    // Ensure virtual track height is set BEFORE adjusting scrollTop so programmatic scroll clamps accurately.
    if (ctrl.virtualized) {
      const nextH = `${Math.ceil(ctrl.totalHeight)}px`;
      if (ctrl.track.style.height !== nextH) ctrl.track.style.height = nextH;
    } else if (ctrl.track.style.height) {
      ctrl.track.style.height = '';
    }

    const viewH = ctrl.viewportHeight > 0 ? ctrl.viewportHeight : (els.rail.clientHeight || 760);
    if (ctrl.viewportHeight === 0 && viewH > 0) ctrl.viewportHeight = viewH;
    if (ctrl.virtualized) {
      const maxScroll = Math.max(0, Math.ceil(ctrl.totalHeight + ctrl.metrics.padTop + 16 - viewH));
      if (ctrl.scrollTop > maxScroll) {
        ctrl.scrollTop = maxScroll;
        els.rail.scrollTop = maxScroll;
      }
    }

    if (navChanged && activeIdx >= 0) {
      const activeEntry = entries[activeIdx];
      const mountedRow = !ctrl.virtualized && activeEntry.kind === 'row'
        ? ctrl.mountedRows.get(activeEntry.change.id)?.el
        : null;
      const itemTop = mountedRow && mountedRow.offsetHeight > 0
        ? mountedRow.offsetTop
        : ctrl.metrics.padTop + ctrl.offsets[activeIdx];
      const itemH = mountedRow && mountedRow.offsetHeight > 0
        ? mountedRow.offsetHeight
        : ctrl.metrics.rowHeight;
      const itemBottom = itemTop + itemH;
      const curScroll = ctrl.scrollTop;
      if (itemTop < curScroll + 8) {
        const nextScroll = Math.max(0, Math.round(itemTop - 8));
        els.rail.scrollTop = nextScroll;
        ctrl.scrollTop = nextScroll;
      } else if (itemBottom > curScroll + viewH - 8) {
        const nextScroll = Math.max(0, Math.round(itemBottom - viewH + 8));
        els.rail.scrollTop = nextScroll;
        ctrl.scrollTop = nextScroll;
      }
    }

    reconcileWindow(ctrl, true);
    updatePillFromModel(ctrl);

    const needsHeadMeasure = !ctrl.metrics.measuredHead
      || (!ctrl.metrics.measuredHeadAction && [...ctrl.groupsByTier.values()].some((g) => g.el.isConnected && Boolean(g.actionBtn)));
    if (!ctrl.metrics.measuredRow || needsHeadMeasure || !ctrl.virtualized || tapeChanged) {
      scheduleMeasureAndAlign(ctrl);
    }
  }

  ctrl.lastActiveCid = ctx.activeCid;
  ctrl.lastTape = ctx.tape;
  ctrl.lastPendingOnly = opts.pendingOnly;

  if (ctx.readOnly || resolvedCount === 0) {
    if (!els.scopeBtn.hidden) els.scopeBtn.hidden = true;
  } else {
    if (els.scopeBtn.hidden) els.scopeBtn.hidden = false;
    const nextLabel = opts.pendingOnly
      ? `${t('resolvedFoldLabel', resolvedCount)} ›`
      : t('onlyPendingToggle');
    if (els.scopeBtn.textContent !== nextLabel) els.scopeBtn.textContent = nextLabel;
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
  const dlBtn = Object.assign(h('button', 'btn btn-primary completion-dl-btn', dlLabel), { type: 'button', tabIndex: 0 });
  dlBtn.addEventListener('click', opts.onDownloadFinal);
  dlBtn.disabled = opts.tabConflict;

  let nextBtn: HTMLButtonElement | null = null;
  if (!opts.meta.isBuiltInSample) {
    nextBtn = Object.assign(
      h('button', 'btn btn-subtle completion-next-btn', t(opts.hasDeliveryUnchanged ? 'fromDelivery' : 'railNextBtn', opts.roundNum + 1)),
      { type: 'button', tabIndex: 0 },
    );
    nextBtn.addEventListener('click', opts.onNextRound);
    nextBtn.disabled = opts.tabConflict;
  }

  const moreBtn = Object.assign(h('button', 'verdict-link completion-more-btn', t('moreExportsShort')), { type: 'button', tabIndex: 0 });
  moreBtn.addEventListener('click', opts.onMoreExports);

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
  if (ctx.readOnly) {
    if (!els.sheet.hidden) els.sheet.hidden = true;
    return;
  }
  let totalVisible = 0;
  let openCount = 0;
  let activeIdxInAll = -1;
  let activeIdxInOpen = -1;
  let firstVisible: Change | undefined;
  let firstOpen: Change | undefined;
  const active = ctx.activeCid !== null ? ctx.tape.changes[ctx.activeCid] : undefined;

  for (const c of ctx.tape.changes) {
    if (!ctx.filters[c.signals.tier]) continue;
    if (!firstVisible) firstVisible = c;
    if (active && c.id === active.id) activeIdxInAll = totalVisible;
    totalVisible += 1;
    if (!isFullySettled(ctx.decisions[c.id])) {
      if (!firstOpen) firstOpen = c;
      if (active && c.id === active.id) activeIdxInOpen = openCount;
      openCount += 1;
    }
  }

  if (totalVisible === 0) {
    if (!els.sheet.hidden) els.sheet.hidden = true;
    return;
  }
  const poolLen = openCount > 0 ? openCount : totalVisible;
  const idx = openCount > 0 ? Math.max(0, activeIdxInOpen) : Math.max(0, activeIdxInAll);
  const shown = active ?? firstOpen ?? firstVisible!;
  if (els.sheet.hidden) els.sheet.hidden = false;
  const label = getRowCopy(shown, ctx).title;
  const pos = `${idx + 1} / ${poolLen}`;
  if (els.label.textContent !== label) els.label.textContent = label;
  if (els.pos.textContent !== pos) els.pos.textContent = pos;
  const disabled = totalVisible <= 1;
  if (els.prevBtn.disabled !== disabled) els.prevBtn.disabled = disabled;
  if (els.nextBtn.disabled !== disabled) els.nextBtn.disabled = disabled;
}
