import { filterValidApprovedNotes, finalize, matchPrevious, baselineChoices, unchanged } from './versions';
import { alignmentKeys, restoreChoices } from './anchors';
import {
  audit, bindSkillFile, broadcastTabSync, db, ensureWasm, getSamplePairSync,
  isWasmReady, loadSamplePair, mergeDocument, onTabSync, pinBoundary, recordFalsePositive,
  recordRoundRulebook, reclassify, sha256Bytes, sha256Hex, syncSkillFile, textForStorageDigest, Utf8TapeView,
} from './engine';
import { clearSniperStorage } from './sniper';
import {
  confirmAction, downloadBlob, downloadCleanFinal, installDialogAndPopoverFallbacks, renderExportDialog,
  renderRulebookDialog, renderSniperDialog, wireIntakeDialog, type IntakeController, type IntakePayload,
} from './dialogs';
import { applyStaticI18n, parseLocale, tr } from './i18n';
import { initLanding, type LandingController } from './landing';
import {
  byId, closeCardMoreDrawer, flashCardKey, getActiveVerdictCard, GROUPABLE_KINDS, proofDrafts, h, renderProofsheet,
  renderStructuralAlerts, startInlineEdit, syncChangedSpans, syncPaperMarginBarOnly, syncPaperMarginIndicator,
  syncSpans, togglePartialDrawer, tryPatchProofsheetLayout, visibleChanges, type RenderContext,
} from './proofsheet';
import {
  isFullySettled, renderCompletionCard, renderTriageSidebar, scrollPaperIfNeeded, syncMobileNavSheet,
  syncSidebarGlidePill,
} from './workbench_ui';
import {
  confirmedWording, needsReview, reviewStatus, restrictRestoredProofs, typographyIds, type Change, pendingParts, partialChoice, pendingUsesRevisionByDefault, type Delivery, type PriorClaim, type ChainParent, type Decision, type DocMeta, type DocumentTape,
  type Locale, type PersonalRulebook, type RiskTier, type SavedRound,
  type SkillFileHandle, type StructuralChange,
} from './types';

type UndoEntry = Array<{ cid: number; prev: Decision }>;
interface Round {
  history?: SavedRound['history'];
  storageKey?: string; delivery?: Delivery; previous?: PriorClaim[];
  alignmentKeys: string[];
  tape: DocumentTape; view: Utf8TapeView; decisions: Decision[]; notes: Record<number, string>;
  approvedNotes: Record<string, string>; allowedOnce: Set<number>; recordedDecisions: Decision[];
}
interface AppState {
  sessionEpoch: number; locale: Locale; round: Round | null;
  cumulativeView: Round | null; cumulativeMode: 'final' | 'raw' | null; meta: DocMeta;
  undo: UndoEntry[]; redo: UndoEntry[]; filters: Record<RiskTier, boolean>;
  activeCid: number | null; justDecidedCids: Set<number>; justRestoredCids: Set<number>; autoAdvance: boolean;
  pendingOnly: boolean;
  xray: boolean; xrayPinned: boolean; focusMode: boolean;
  spans: Map<number, HTMLElement>;
  rulebook: PersonalRulebook; skillHandleName: string | null;
  roundNum: number; parentKey: string | null; rootOrigText: string | null;
  origDocxHash: string | null; revDocxHash: string | null; cancelSniper: (() => void) | null; lastSaved: SavedRound | null;
  blobsPersisted: boolean; lastMergedHash: string;
  roundRev: number; tabConflict: boolean; tabConflictCleared: boolean;
}

const TIER_FILTERS = [
  ['filter-t1', 'count-t1', 'SemanticRisk'], ['filter-t2', 'count-t2', 'VoiceSlop'], ['filter-t3', 'count-t3', 'SurfaceCopyedit'],
] as const;

const storageGet = (key: string): string | null => { try { return localStorage.getItem(key); } catch { return null; } };
const storageSet = (key: string, val: string): void => { try { localStorage.setItem(key, val); } catch {} };
const storageDel = (key: string): void => { try { localStorage.removeItem(key); } catch {} };

const state: AppState = {
  sessionEpoch: 0, locale: parseLocale(storageGet('ad-locale')), round: null,
  cumulativeView: null, cumulativeMode: null,
  meta: { title: '', ext: '.txt', origDocxBytes: null, revDocxBytes: null, isBuiltInSample: true },
  undo: [], redo: [], filters: { SemanticRisk: true, VoiceSlop: true, SurfaceCopyedit: false },
  activeCid: null, justDecidedCids: new Set(), justRestoredCids: new Set(), autoAdvance: storageGet('ad-auto-advance') !== '0',
  pendingOnly: true,
  xray: false, xrayPinned: false, focusMode: false,
  spans: new Map(),
  rulebook: { terms: {}, rejected_claims: [], pinned_boundaries: [], dismissed_anchors: [], custom_notes: [] }, skillHandleName: null,
  roundNum: 1, parentKey: null, rootOrigText: null, origDocxHash: null, revDocxHash: null, cancelSniper: null, lastSaved: null,
  blobsPersisted: false, lastMergedHash: '',
  roundRev: 0, tabConflict: false, tabConflictCleared: false,
};

const landingShellEl = byId('landing-shell');
const workspaceWrapEl = byId('workspace-wrap');
const paperEl = byId('manuscript-paper');
const judgePaneEl = byId('judge-pane');
const railEl = byId('margin-rail');
const scopeToggleBtn = byId<HTMLButtonElement>('scope-toggle-btn');
const completionCardEl = byId('completion-card');
const drawerScrimEl = byId('drawer-scrim');
const mobileNavSheetEl = byId('mobile-nav-sheet');
const mobileSheetLabelEl = byId('mobile-sheet-label');
const mobileSheetPosEl = byId('mobile-sheet-pos');
const mobilePrevBtn = byId<HTMLButtonElement>('mobile-prev-btn');
const mobileNextBtn = byId<HTMLButtonElement>('mobile-next-btn');
const structAlertsEl = byId('struct-alerts');
const conflictBannerEl = byId('conflict-banner');
const cumulBannerEl = byId('cumul-banner');
const gridEl = byId('workspace-grid');
const pinFloatEl = byId<HTMLButtonElement>('pin-float');
const toastEl = byId('toast-bar');
let mobileDrawerOpen = false;
let batchSlopAction: () => void = () => {};
let batchRevertedAction: () => void = () => {};
let downloadFinalAction: () => void = () => {};
let openExportAction: () => void = () => {};
let toastTimer: number | undefined;
let toastHold = false;
let toastDismissMs = 2600;
let settleTimer: number | undefined;
let mergedHashTimer: number | undefined;
let persistChain: Promise<void> = Promise.resolve();
let persistInFlight = false;
interface PendingPersist { epoch: number; key: string; rollbacks: Array<() => void>; }
let pendingPersist: PendingPersist | null = null;
const cancelPendingPersist = (): void => {
  clearTimeout(mergedHashTimer);
  mergedHashTimer = undefined;
  pendingPersist = null;
};
const hideToast = (): void => {
  clearTimeout(toastTimer);
  toastTimer = undefined;
  toastHold = false;
  toastEl.hidden = true;
  delete toastEl.dataset.open;
};
const scheduleToastHide = (ms: number): void => {
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => { if (!toastHold) hideToast(); }, ms);
};
const showToast = (msg: string, action?: { label: string; onClick: () => void }): void => {
  const nodes: Array<HTMLElement | string> = [h('span', undefined, msg)];
  if (action) {
    const actBtn = h('button', 'toast-undo-btn', action.label);
    actBtn.type = 'button';
    actBtn.onclick = () => { hideToast(); action.onClick(); };
    nodes.push(actBtn);
  }
  toastEl.replaceChildren(...nodes);
  toastEl.hidden = false;
  toastEl.dataset.open = 'true';
  toastDismissMs = action ? 4500 : 2200;
  toastHold = toastEl.matches(':hover, :focus-within');
  if (!toastHold) scheduleToastHide(toastDismissMs);
};
const dlgs = {
  export: byId<HTMLDialogElement>('export-dialog'),
  intake: byId<HTMLDialogElement>('intake-dialog'),
  rulebook: byId<HTMLDialogElement>('rulebook-dialog'),
  sniper: byId<HTMLDialogElement>('sniper-dialog'),
  confirm: byId<HTMLDialogElement>('confirm-dialog'),
  shortcuts: byId<HTMLDialogElement>('shortcuts-dialog'),
};
const setMobileDrawer = (open: boolean): void => {
  mobileDrawerOpen = open && window.innerWidth <= 760;
  gridEl.classList.toggle('is-drawer-open', mobileDrawerOpen);
  drawerScrimEl.hidden = !mobileDrawerOpen;
};
let intakeCtl: IntakeController | null = null;
let landingCtl: LandingController | null = null;

const pendingDecisions = (tape: DocumentTape): Decision[] => tape.changes.map(() => 'Pending');
const makeRound = (tape: DocumentTape): Round => ({
  tape, alignmentKeys: alignmentKeys(tape), view: new Utf8TapeView(tape), decisions: pendingDecisions(tape), notes: {},
  approvedNotes: {}, allowedOnce: new Set(), recordedDecisions: pendingDecisions(tape),
});
const resetExportAuth = (): void => { byId<HTMLInputElement>('export-include-pending').checked = false; };
const displayedRound = (): Round | null => state.cumulativeView ?? state.round;
// Navigation is a projection. Never reorder the tape or write a decision here.
function pendingQueue(changes: Change[], decisions: Decision[], anchor?: number | null): Change[] {
  // A just-settled sentence still gives J/K their starting position.
  // It must not become a review item or affect group priorities.
  const pending = changes.filter(c => c.id === anchor || pendingParts(decisions[c.id] ?? 'Pending', c) > 0);
  const counts = new Map<string, number>();
  for (const { id, signals: s } of pending) {
    if (id === anchor && isFullySettled(decisions[id])) continue;
    if (!s.reverted_before && GROUPABLE_KINDS.has(s.primary_kind))
      counts.set(s.primary_kind, (counts.get(s.primary_kind) ?? 0) + 1);
  }
  const priority = ({ signals: s, prior }: Change): number => {
    if (prior?.exact) return -2;
    if (prior) return -1;
    if (s.reverted_before) return 0;
    if (s.tier === 'SemanticRisk') {
      return s.kinds.some(k => k !== 'SubstantiveRewrite' && k !== 'SubstantialDeletion') ? 1 : 2;
    }
    if (s.sniper_folded) return 2;
    if ((counts.get(s.primary_kind) ?? 0) > 1) return 3;
    return 4;
  };
  return pending.sort((a, b) => priority(a) - priority(b));
}

function firstCid(tape: DocumentTape, decisions: Decision[] = []): number | null {
  const visible = visibleChanges(tape, state.filters);
  return pendingQueue(visible, decisions)[0]?.id ?? visible[0]?.id ?? tape.changes[0]?.id ?? null;
}
const roundKey = (): string => (state.round ? state.round.storageKey ?? `${state.meta.origFileHash ?? state.round.tape.orig_hash}:${state.meta.revFileHash ?? state.round.tape.rev_hash}` : '');
const ctxOf = (): RenderContext | null => {
  const r = displayedRound();
  const redo = state.redo.at(-1);
  return r ? {
    undone: redo?.length === 1 ? redo[0] : undefined,
    ...r, round: {roundNum: state.roundNum, parentKey: state.parentKey}, locale: state.locale, activeCid: state.activeCid,
    justDecidedCids: state.justDecidedCids, justRestoredCids: state.justRestoredCids,
    focusMode: state.focusMode, xray: state.xray, filters: state.filters,
    readOnly: Boolean(state.cumulativeView), cumulMode: state.cumulativeMode,
  } : null;
};
const abortInFlightSniper = (): void => { state.cancelSniper?.(); state.cancelSniper = null; };
const guardWritable = (): boolean => {
  if (!state.tabConflict) return true;
  showToast(tr(state.locale, 'conflictBlockedToast'));
  conflictBannerEl.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth', block: 'nearest' });
  return false;
};
const enterTabConflict = (cleared: boolean): void => {
  state.tabConflict = true;
  state.tabConflictCleared = cleared;
  abortInFlightSniper();
  if (dlgs.export.open) dlgs.export.close();
  if (dlgs.sniper.open) dlgs.sniper.close();
};

function navigatePending(dir: 1 | -1, riskOnly = false): void {
  const r = displayedRound();
  if (!r) return;
  const candidates = riskOnly
    ? r.tape.changes.filter(c => needsReview(c, r.decisions[c.id]))
    : visibleChanges(r.tape, state.filters);
  const queue = pendingQueue(candidates, r.decisions, state.focusMode ? state.activeCid : null);
  if (!queue.length) return;
  const pos = queue.findIndex(c => c.id === state.activeCid);
  const index = dir === 1 ? pos + 1 : (pos < 0 ? -1 : pos - 1);
  const next = queue[(index + queue.length) % queue.length];
  if (next.id === state.activeCid && !pendingParts(r.decisions[next.id],next)) return;
  if (riskOnly) state.filters[next.signals.tier] = true;
  selectChange(next.id, true);
  const span = state.spans.get(next.id);
  span?.focus({ preventScroll: true });
  if (innerWidth <= 760) span?.scrollIntoView({ block: 'center' });
}

const TIER_WALK_ORDER: readonly RiskTier[] = ['SemanticRisk', 'VoiceSlop', 'SurfaceCopyedit'];

let cachedOrderTape: DocumentTape | null = null;
let cachedOrderMask = -1;
let cachedOrdered: Change[] = [];
let cachedOrderPos = new Map<number, number>();

function getSidebarOrderCache(tape: DocumentTape, filters: Record<RiskTier, boolean>): { ordered: Change[]; pos: Map<number, number> } {
  const mask = (filters.SemanticRisk ? 1 : 0) | (filters.VoiceSlop ? 2 : 0) | (filters.SurfaceCopyedit ? 4 : 0);
  if (cachedOrderTape === tape && cachedOrderMask === mask) {
    return { ordered: cachedOrdered, pos: cachedOrderPos };
  }
  const ordered: Change[] = [];
  const pos = new Map<number, number>();
  for (const tier of TIER_WALK_ORDER) {
    if (!filters[tier]) continue;
    for (const c of tape.changes) {
      if (c.signals.tier === tier) {
        pos.set(c.id, ordered.length);
        ordered.push(c);
      }
    }
  }
  cachedOrderTape = tape;
  cachedOrderMask = mask;
  cachedOrdered = ordered;
  cachedOrderPos = pos;
  return { ordered, pos };
}

function findNextPendingCid(cid: number): number | null {
  const r = state.round;
  if (!r) return null;
  const { ordered, pos: posMap } = getSidebarOrderCache(r.tape, state.filters);
  const len = ordered.length;
  if (len <= 1) return null;
  const pos = posMap.get(cid) ?? -1;
  for (let i = 1; i < len; i += 1) {
    const cand = ordered[(pos + i + len) % len];
    if (cand.id !== cid && pendingParts(r.decisions[cand.id], cand) > 0) return cand.id;
  }
  return null;
}

function advanceAfterVerdict(cid: number, quietDone = false): void {
  const r = state.round;
  if (!r) return;
  const nextCid = findNextPendingCid(cid);
  if (nextCid !== null) {
    const prevActive = state.activeCid;
    state.activeCid = nextCid;
    renderIncremental(prevActive !== null ? [prevActive, nextCid] : [nextCid]);
    scrollPaperIfNeeded(state.spans.get(nextCid), state.focusMode);
  } else if (!quietDone && r.tape.changes.every((c) => !needsReview(c, r.decisions[c.id]))) {
    showToast(tr(state.locale, 'deckDone'));
  }
}

function clearSpanFlashes(): number[] {
  clearTimeout(settleTimer);
  settleTimer = undefined;
  const prev = [...state.justDecidedCids, ...state.justRestoredCids];
  state.justDecidedCids = new Set();
  state.justRestoredCids = new Set();
  return prev;
}

function flashSpans(cids: number[], kind: 'settled' | 'restored'): number[] {
  const prev = clearSpanFlashes();
  const nextSet = new Set(cids);
  if (kind === 'settled') state.justDecidedCids = nextSet;
  else state.justRestoredCids = nextSet;
  settleTimer = window.setTimeout(() => {
    settleTimer = undefined;
    const active = kind === 'settled' ? state.justDecidedCids : state.justRestoredCids;
    if (active !== nextSet) return;
    if (kind === 'settled') state.justDecidedCids = new Set();
    else state.justRestoredCids = new Set();
    const ctx = ctxOf();
    if (ctx) syncChangedSpans(state.spans, nextSet, ctx);
  }, 380);
  return prev;
}

const decide = (cid: number, next: Decision): void => {
  if (state.cumulativeView || !guardWritable()) return;
  const prevWasPending = state.round ? !isFullySettled(state.round.decisions[cid]) : false;
  const prevActive = state.activeCid;
  const prevFlashed = next !== 'Pending' ? flashSpans([cid], 'settled') : clearSpanFlashes();
  const applied = applyBatch([{ cid, next }], state.undo, true, true);
  if (!applied && prevActive === cid) return;
  const shouldAdvance = state.autoAdvance && prevWasPending && (next === 'Accepted' || next === 'Rejected');
  const nextCid = shouldAdvance ? findNextPendingCid(cid) : null;
  const wasFocusOnPrev = prevActive !== null && document.activeElement === state.spans.get(prevActive);
  const allRisksClear = nextCid === null && shouldAdvance
    && Boolean(state.round && state.round.tape.changes.every((c) => !needsReview(c, state.round!.decisions[c.id])));
  state.activeCid = nextCid ?? (allRisksClear ? null : cid);
  const dirty: number[] = [cid, ...prevFlashed];
  if (prevActive !== null) dirty.push(prevActive);
  if (nextCid !== null) dirty.push(nextCid);
  renderIncremental(dirty);
  if (shouldAdvance) {
    showToast(tr(state.locale, next === 'Rejected' ? 'stateRejected' : 'stateAccepted'), {
      label: tr(state.locale, 'undoShort'),
      onClick: () => { if (!state.cumulativeView && guardWritable()) undoRedo(false); },
    });
    if (nextCid !== null) {
      const nextSpan = state.spans.get(nextCid);
      if (wasFocusOnPrev) nextSpan?.focus({ preventScroll: true });
      requestAnimationFrame(() => scrollPaperIfNeeded(nextSpan, state.focusMode));
    } else if (!completionCardEl.hidden) {
      window.scrollTo({
        top: 0,
        behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth',
      });
    }
  } else if (prevActive !== cid) {
    requestAnimationFrame(() => scrollPaperIfNeeded(state.spans.get(cid)));
  }
};

let workbenchSkelTimer: number | undefined;
const clearWorkbenchSkeleton = (): void => {
  clearTimeout(workbenchSkelTimer);
  workbenchSkelTimer = undefined;
  workspaceWrapEl.classList.remove('is-skeleton');
};

const renderWorkbenchSkeleton = (): void => {
  workspaceWrapEl.classList.add('is-skeleton');
  const skLine = (w: string): HTMLElement => {
    const el = h('span', 'skel-line');
    el.style.width = w;
    return el;
  };
  paperEl.replaceChildren(
    h('div', 'skel-group',
      h('span', 'skel-line skel-heading'),
      h('div', 'skel-para', skLine('96%'), skLine('92%'), skLine('98%'), skLine('74%')),
      h('div', 'skel-para', skLine('94%'), skLine('89%'), skLine('95%'), skLine('62%')),
      h('div', 'skel-para', skLine('91%'), skLine('86%'), skLine('58%')),
    ),
  );
  railEl.replaceChildren(
    h('div', 'skel-row', skLine('68%')),
    h('div', 'skel-row', skLine('54%')),
    h('div', 'skel-row', skLine('62%')),
  );
};

// Shows a 1:1 layout-aligned skeleton screen ONLY if full-view workbench loading exceeds 1000ms.
// Never used for single-button in-place actions.
const scheduleWorkbenchSkeleton = (delayMs = 1000): void => {
  clearWorkbenchSkeleton();
  landingShellEl.hidden = true;
  workspaceWrapEl.hidden = false;
  workbenchSkelTimer = window.setTimeout(() => {
    workbenchSkelTimer = undefined;
    if (!state.round && !workspaceWrapEl.hidden) renderWorkbenchSkeleton();
  }, delayMs);
};

function enterLanding(resetFields: boolean): void {
  clearWorkbenchSkeleton();
  abortInFlightSniper();
  cancelPendingPersist();
  resetExportAuth();
  if (dlgs.export.open) dlgs.export.close();
  if (dlgs.sniper.open) dlgs.sniper.close();
  Object.assign(state, {
    sessionEpoch: state.sessionEpoch + 1, round: null, cumulativeView: null, cumulativeMode: null,
    meta: { title: '', ext: '.txt', origDocxBytes: null, revDocxBytes: null, isBuiltInSample: false },
    undo: [], redo: [], activeCid: null, justDecidedCids: new Set(), justRestoredCids: new Set(), xray: false, xrayPinned: false, focusMode: false,
    spans: new Map(), roundNum: 1, parentKey: null, rootOrigText: null,
    origDocxHash: null, revDocxHash: null, blobsPersisted: false, lastMergedHash: '',
    roundRev: 0, tabConflict: false, tabConflictCleared: false,
  });
  setMobileDrawer(false);
  if (resetFields) { intakeCtl?.resetAndMountLanding(); landingCtl?.resetState(); } else intakeCtl?.mountLanding();
  syncChrome();
  window.scrollTo(0, 0);
}

async function ensureDocxBlob(bytes: Uint8Array | null, existing: string | null): Promise<string | null> {
  if (!bytes) return existing;
  const hash = existing || await sha256Bytes(bytes);
  if (!hash) return null;
  await db.put('blobs', hash, bytes);
  return hash;
}

function patchMergedHashQuietly(epoch: number, key: string, text: string): void {
  if (state.meta.isBuiltInSample) return;
  void sha256Hex(text).then((h) => {
    if (state.sessionEpoch !== epoch || roundKey() !== key || state.tabConflict || state.meta.isBuiltInSample || !h || h === state.lastMergedHash) return;
    state.lastMergedHash = h;
    const expectedRev = state.roundRev;
    if (expectedRev <= 0) return;
    persistChain = persistChain.catch(() => {}).then(async () => {
      if (state.sessionEpoch !== epoch || roundKey() !== key || state.tabConflict) return;
      await db.patchRoundMergedHash(key, expectedRev, h);
    });
  });
}

function scheduleMergedHash(epoch: number, key: string): void {
  clearTimeout(mergedHashTimer);
  mergedHashTimer = window.setTimeout(() => {
    mergedHashTimer = undefined;
    const r = state.round;
    if (!r || state.sessionEpoch !== epoch || roundKey() !== key || state.cumulativeView || state.tabConflict || state.meta.isBuiltInSample) return;
    const text = r.delivery && unchanged(r, r.delivery) ? r.delivery.text : textForStorageDigest(r.tape, r.decisions);
    patchMergedHashQuietly(epoch, key, text);
  }, 600);
}

async function drainPersistQueue(): Promise<void> {
  while (pendingPersist) {
    const job = pendingPersist;
    pendingPersist = null;
    const r = state.round;
    if (!r || state.sessionEpoch !== job.epoch || roundKey() !== job.key || state.cumulativeView || state.tabConflict || state.meta.isBuiltInSample) continue;
    const { origDocxBytes, revDocxBytes, title, ext } = state.meta;
    let origDocxHash = state.meta.origFileHash ?? state.origDocxHash;
    let revDocxHash = state.meta.revFileHash ?? state.revDocxHash;
    if (!state.blobsPersisted && (origDocxBytes || revDocxBytes)) {
      const [oh, rh] = await Promise.all([
        ensureDocxBlob(origDocxBytes, origDocxHash),
        ensureDocxBlob(revDocxBytes, revDocxHash),
      ]);
      if (state.sessionEpoch !== job.epoch || state.tabConflict) continue;
      if (oh) { origDocxHash = oh; state.origDocxHash = oh; }
      if (rh) { revDocxHash = rh; state.revDocxHash = rh; }
      state.blobsPersisted = true;
    }
    if (state.sessionEpoch !== job.epoch || state.tabConflict) continue;
    const snapBase = {
      history: r.history, typographyIds: typographyIds(r.tape),
      storageKey: job.key, delivery: r.delivery, previous: r.previous,
      alignmentKeys: r.alignmentKeys,
      origHash: r.tape.orig_hash, revHash: r.tape.rev_hash, origText: r.tape.orig, revText: r.tape.rev,
      approvedNotes: filterValidApprovedNotes(r.tape, r.approvedNotes),
      allowedOnce: [...r.allowedOnce], recordedDecisions: [...r.recordedDecisions],
      parentKey: state.parentKey, rootOrigText: state.rootOrigText ?? r.tape.orig, roundNum: state.roundNum,
      decisions: [...r.decisions], notes: { ...r.notes }, title, ext,
    };
    const res = await db.putRoundIfCurrent(job.key, state.roundRev, () => ({
      ...snapBase, mergedHash: state.lastMergedHash,
      origDocxHash: origDocxHash ?? undefined, revDocxHash: revDocxHash ?? undefined,
      updatedAt: Date.now(),
    }));
    if (!res) continue;
    if (res.ok) {
      if (state.round && roundKey() === job.key && !state.meta.isBuiltInSample) {
        state.roundRev = Math.max(state.roundRev, res.rev);
        state.lastSaved = res.record;
      }
      broadcastTabSync({ type: 'round-saved', key: job.key, rev: res.rev });
      continue;
    }
    if (state.sessionEpoch !== job.epoch) continue;
    pendingPersist = null;
    enterTabConflict(false);
    for (const rb of [...job.rollbacks].reverse()) rb();
    renderAll(false);
    showToast(tr(state.locale, 'conflictBlockedToast'));
    return;
  }
}

function persist(onConflictRollback?: () => void, skipHashSchedule = false): void {
  const r = state.round;
  if (!r || state.cumulativeView || state.tabConflict || state.meta.isBuiltInSample) return;
  const epoch = state.sessionEpoch;
  const key = roundKey();
  if (pendingPersist && pendingPersist.epoch === epoch && pendingPersist.key === key) {
    if (onConflictRollback) pendingPersist.rollbacks.push(onConflictRollback);
  } else {
    pendingPersist = { epoch, key, rollbacks: onConflictRollback ? [onConflictRollback] : [] };
  }
  if (!skipHashSchedule) scheduleMergedHash(epoch, key);
  if (!persistInFlight) {
    persistInFlight = true;
    persistChain = persistChain
      .catch(() => {})
      .then(drainPersistQueue)
      .finally(() => {
        persistInFlight = false;
        if (pendingPersist) persist(undefined, true);
      });
  }
}

function restoreRound(r: Round, saved: SavedRound): void {
  const { tape } = r;
  const sameInput = saved.origText === tape.orig && saved.revText === tape.rev;
  const { typographyIds: proofs, ...choices } = restoreChoices(tape, r.alignmentKeys, saved);
  Object.assign(r, choices);
  restrictRestoredProofs(tape, proofs);
  r.approvedNotes = filterValidApprovedNotes(tape, sameInput ? saved.approvedNotes : undefined);
  r.delivery = sameInput && saved.typographyIds && saved.alignmentKeys?.length === r.alignmentKeys.length &&
    r.alignmentKeys.every((key,i) => key === saved.alignmentKeys![i]) &&
    JSON.stringify(typographyIds(tape)) === JSON.stringify(saved.typographyIds) &&
    JSON.stringify(r.decisions) === JSON.stringify(saved.decisions) ? saved.delivery : undefined;
  r.previous = sameInput ? saved.previous : undefined;
  matchPrevious(tape, r.previous ?? []);
}

async function reloadLatestRound(): Promise<void> {
  if (state.tabConflictCleared) {
    state.lastSaved = null;
    enterLanding(true);
    return;
  }
  const r = state.round;
  if (!r) return;
  const key = roundKey();
  const [saved, rb] = await Promise.all([
    db.get<SavedRound>('rounds', key),
    db.get<PersonalRulebook>('meta', 'rulebook'),
  ]);
  if (!state.round || roundKey() !== key) return;
  if (rb) state.rulebook = rb;
  if (saved) {
    restoreRound(state.round, saved);
    state.lastMergedHash = saved.mergedHash;
    state.roundRev = saved.rev ?? 0;
    for (const c of state.round.tape.changes) proofDrafts.delete(c);
  } else {
    state.lastSaved = null;
    enterLanding(true);
    return;
  }
  state.tabConflict = false;
  state.tabConflictCleared = false;
  state.undo = [];
  state.redo = [];
  renderAll(false);
  showToast(tr(state.locale, 'conflictReloadedToast'));
}

function updateRulebook(next: PersonalRulebook, reaudit: boolean): void {
  state.rulebook = next;
  void db.put('meta', 'rulebook', next);
  void syncSkillFile(next, state.locale);
  if (reaudit && state.round) {
    abortInFlightSniper();
    const key = roundKey();
    const hadUnsavedPersist = Boolean(
      !state.meta.isBuiltInSample
      && !state.cumulativeView
      && !state.tabConflict
      && ((pendingPersist && pendingPersist.key === key) || persistInFlight),
    );
    const carriedRollbacks = pendingPersist && pendingPersist.key === key ? pendingPersist.rollbacks : [];
    state.sessionEpoch += 1;
    const prev = state.round;
    const prevTypo = typographyIds(prev.tape);
    const tape = reclassify(prev.tape, next);
    matchPrevious(tape, prev.previous ?? []);
    // Rule changes operate on the existing alignment. Never reassign undo entries
    // or sentence state if a future classifier breaks this contract.
    const keys = alignmentKeys(tape);
    let rebuilt = false;
    if (tape.orig !== prev.tape.orig || tape.rev !== prev.tape.rev ||
        new Set(keys).size !== keys.length || keys.length !== prev.alignmentKeys.length ||
        keys.some((k, i) => k !== prev.alignmentKeys[i])) {
      rebuilt = true;
      const round = makeRound(tape);
      round.storageKey = prev.storageKey;
      round.previous = prev.previous;
      const { typographyIds: proofs, ...choices } = restoreChoices(tape, keys, {
        typographyIds: prevTypo,
        ...prev, allowedOnce: [...prev.allowedOnce], origText: prev.tape.orig, revText: prev.tape.rev,
      });
      Object.assign(round, choices);
      restrictRestoredProofs(tape, proofs);
      round.approvedNotes = filterValidApprovedNotes(tape, prev.approvedNotes);
      state.round = round;
      state.undo = []; state.redo = [];
      state.activeCid = firstCid(tape, round.decisions);
    } else {
      prev.tape = tape;
    }
    const nextTypo = typographyIds(state.round.tape);
    const typoChanged = nextTypo.length !== prevTypo.length || nextTypo.some((id, i) => id !== prevTypo[i]);
    state.cumulativeView = null;
    state.cumulativeMode = null;
    if (hadUnsavedPersist || rebuilt || typoChanged) {
      const rollback = !rebuilt && carriedRollbacks.length > 0
        ? () => { for (const fn of [...carriedRollbacks].reverse()) fn(); }
        : undefined;
      persist(rollback);
    }
    renderAll(true);
  }
  if (dlgs.rulebook.open) refreshRulebook();
}

function commitRoundToRulebook(): PersonalRulebook {
  const r = state.round;
  if (!r || state.cumulativeView || state.meta.isBuiltInSample || !guardWritable()) return state.rulebook;
  const effectiveNext: Decision[] = r.decisions.map((d, idx) => (r.allowedOnce.has(idx) ? 'Pending' : d));
  const changed = effectiveNext.some((d, idx) => JSON.stringify(d) !== JSON.stringify(r.recordedDecisions[idx] ?? 'Pending'));
  const hasNewNote = Object.values(r.notes).some((n) => {
    const clean = n.trim();
    return Boolean(clean) && !state.rulebook.custom_notes.includes(clean);
  });
  if (!changed && !hasNewNote) return state.rulebook;
  const next = recordRoundRulebook(state.rulebook, r.tape, r.recordedDecisions, effectiveNext, r.notes);
  r.recordedDecisions = [...effectiveNext];
  updateRulebook(next, false);
  persist();
  return next;
}

let chromeLastLocale: Locale | null = null;
let chromeLastSniperKey = '';
let chromeLastFoldedKey = '';

const chromeEls = {
  historyBanner: byId('history-banner'),
  historyWarning: byId('history-warning'),
  historyDownload: byId('history-download'),
  roundBtn: byId<HTMLButtonElement>('round-btn'),
  expBtn: byId<HTMLButtonElement>('export-btn'),
  resumeBtn: byId<HTMLButtonElement>('resume-btn'),
  sampleCtaBtn: byId<HTMLButtonElement>('demo-audit-mine-btn'),
  progressWrap: byId('progress-wrap'),
  progressFill: byId('progress-fill'),
  progressEl: byId<HTMLButtonElement>('progress-stat'),
  sidebarToggleBtn: byId<HTMLButtonElement>('sidebar-toggle-btn'),
  titlePill: byId('doc-title-pill'),
  titleEl: byId('doc-title'),
  titleInput: byId<HTMLInputElement>('doc-title-input'),
  titleEditIcon: byId('doc-title-edit-icon'),
  landResume: byId('landing-resume'),
  landResumeText: byId('landing-resume-text'),
  undoBtn: byId<HTMLButtonElement>('undo-btn'),
  redoBtn: byId<HTMLButtonElement>('redo-btn'),
  sniperBtn: byId<HTMLButtonElement>('sniper-btn'),
  foldedBtn: byId<HTMLButtonElement>('sniper-folded-btn'),
  autoAdvanceWrap: byId('auto-advance-wrap'),
  autoAdvanceCheck: byId<HTMLInputElement>('auto-advance-check'),
  renameDocMenuBtn: byId<HTMLButtonElement>('rename-doc-menu-btn'),
  settingsXrayCheck: byId<HTMLInputElement>('settings-xray-check'),
  batchRevMenu: byId<HTMLButtonElement>('batch-reject-reverted'),
  batchSlopMenu: byId<HTMLButtonElement>('batch-reject-slop'),
  batchSurfMenu: byId<HTMLButtonElement>('batch-accept-surface'),
  conflictBannerText: byId('conflict-banner-text'),
  conflictReloadBtn: byId('conflict-reload-btn'),
  cumulBannerText: byId('cumul-banner-text'),
  cumulReturnBtn: byId('cumul-return-btn'),
  paperBar: byId('paper-bar'),
  paperBarLabel: byId('paper-bar-label'),
  paperBarExit: byId('paper-bar-exit'),
  localeBtns: Array.from(document.querySelectorAll<HTMLButtonElement>('#locale-group .seg-btn')),
  cumulModeBtns: Array.from(document.querySelectorAll<HTMLButtonElement>('#cumul-mode-group .seg-btn')),
  tierFilters: TIER_FILTERS.map(([filterId, countId, tier]) => ({
    filterEl: byId(filterId),
    countEl: byId(countId),
    tier,
  })),
};

function syncChrome(): void {
  const r = displayedRound();
  const history = r?.history;
  chromeEls.historyBanner.hidden = !history?.length;
  if (history?.length) {
    chromeEls.historyWarning.textContent = tr(state.locale, 'historyWarning', history.reduce((n,h) => n + h.unmatched.length, 0));
    chromeEls.historyDownload.onclick = () => downloadBlob(JSON.stringify(history, null, 2), 'prior-decisions.json', 'application/json');
  }
  const inLanding = !r;
  if (landingShellEl.hidden !== !inLanding) landingShellEl.hidden = !inLanding;
  if (workspaceWrapEl.hidden !== inLanding) workspaceWrapEl.hidden = inLanding;
  syncThemeChrome();
  const {
    roundBtn, expBtn, resumeBtn, sampleCtaBtn, progressWrap, progressFill, progressEl,
    sidebarToggleBtn, titlePill, titleEl, titleInput, titleEditIcon,
  } = chromeEls;
  if (chromeLastLocale !== state.locale) {
    chromeLastLocale = state.locale;
    for (const b of chromeEls.localeBtns) b.setAttribute('aria-pressed', String(b.dataset.locale === state.locale));
  }
  if (inLanding) {
    titleInput.hidden = true;
    titleEl.hidden = false;
    titleEditIcon.hidden = true;
    titlePill.classList.remove('is-renaming');
    delete titlePill.dataset.editable;
    titleEl.textContent = tr(state.locale, 'appName');
    titleEl.removeAttribute('title');
    delete titleEl.dataset.editable;
    titleEl.removeAttribute('role');
    titleEl.removeAttribute('tabindex');
    roundBtn.hidden = true;
    progressWrap.hidden = true;
    sampleCtaBtn.hidden = true;
    delete progressEl.dataset.done;
    expBtn.hidden = true;
    resumeBtn.hidden = true;
    mobileNavSheetEl.hidden = true;
    completionCardEl.hidden = true;
    chromeEls.landResume.hidden = !state.lastSaved;
    if (state.lastSaved) {
      chromeEls.landResumeText.textContent = tr(state.locale, 'landingResumeLead', state.lastSaved.title);
    }
    chromeEls.undoBtn.disabled = true;
    chromeEls.redoBtn.disabled = true;
    return;
  }
  const isCumul = Boolean(state.cumulativeView);
  const counts: Record<RiskTier, number> = { SemanticRisk: 0, VoiceSlop: 0, SurfaceCopyedit: 0 };
  const openCounts: Record<RiskTier, number> = { SemanticRisk: 0, VoiceSlop: 0, SurfaceCopyedit: 0 };
  let totalRisk = 0; let pendingRisk = 0; let sniperCount = 0; let foldedCount = 0;
  let pendingSlop = 0; let pendingSurface = 0; let pendingReverted = 0;
  for (const c of r.tape.changes) {
    const tier = c.signals.tier;
    const dec = r.decisions[c.id];
    counts[tier] += 1;
    if (pendingParts(dec, c) > 0) openCounts[tier] += 1;
    const status = reviewStatus(c, dec);
    if (tier !== 'SurfaceCopyedit') totalRisk += 1;
    if (status === 'review' || (status === 'PartialRevert' && pendingParts(dec, c) > 0)) pendingRisk += 1;
    if (c.signals.reverted_before && c.prior?.exact !== false && dec === 'Pending') pendingReverted += 1;
    if (tier === 'VoiceSlop' && dec === 'Pending') pendingSlop += 1;
    if (status === 'wording') pendingSurface += 1;
    if (c.signals.primary_kind === 'SubstantiveRewrite' && !c.signals.reverted_before && !c.signals.sniper_folded) sniperCount += 1;
    if (c.signals.sniper_folded) foldedCount += 1;
  }
  const { sniperBtn, foldedBtn } = chromeEls;
  sniperBtn.hidden = isCumul || sniperCount === 0;
  if (sniperCount > 0) {
    const key = `${state.locale}:${sniperCount}`;
    if (chromeLastSniperKey !== key) {
      chromeLastSniperKey = key;
      sniperBtn.replaceChildren(tr(state.locale, 'sniperBtn'), h('span', 'foot-count', String(sniperCount)));
    }
  }
  foldedBtn.hidden = isCumul || foldedCount === 0;
  if (foldedCount > 0) {
    const key = `${state.locale}:${foldedCount}`;
    if (chromeLastFoldedKey !== key) {
      chromeLastFoldedKey = key;
      foldedBtn.replaceChildren(tr(state.locale, 'sniperFolded'), h('span', 'foot-count', String(foldedCount)));
    }
  }
  chromeEls.autoAdvanceWrap.hidden = isCumul;
  chromeEls.autoAdvanceCheck.checked = state.autoAdvance;
  const canRename = !isCumul && !state.tabConflict;
  titlePill.dataset.editable = String(canRename);
  titleEditIcon.hidden = !canRename || !titleInput.hidden;
  if (titleInput.hidden) {
    titlePill.classList.remove('is-renaming');
    if (titleEl.textContent !== state.meta.title) titleEl.textContent = state.meta.title;
    titleEl.title = canRename ? tr(state.locale, 'renameDocHint') : state.meta.title;
    titleEl.dataset.editable = String(canRename);
    if (canRename) {
      titleEl.setAttribute('role', 'button');
      titleEl.tabIndex = 0;
    } else {
      titleEl.removeAttribute('role');
      titleEl.removeAttribute('tabindex');
    }
  }
  chromeEls.renameDocMenuBtn.disabled = !canRename;
  const multi = state.roundNum >= 2 && Boolean(state.rootOrigText);
  roundBtn.hidden = !multi;
  roundBtn.setAttribute('aria-pressed', String(multi && isCumul));
  if (multi) {
    roundBtn.textContent = tr(state.locale, !isCumul ? 'roundBadge' : state.cumulativeMode === 'raw' ? 'totalRawBadge' : 'totalBadge', state.roundNum);
  }
  chromeEls.settingsXrayCheck.checked = state.xray;
  const { batchRevMenu, batchSlopMenu, batchSurfMenu } = chromeEls;
  batchRevMenu.hidden = isCumul || pendingReverted === 0;
  batchRevMenu.disabled = state.tabConflict || pendingReverted === 0;
  batchRevMenu.textContent = pendingReverted > 0 ? `${tr(state.locale, 'batchRejectReverted')} (${pendingReverted})` : tr(state.locale, 'batchRejectReverted');
  batchSlopMenu.hidden = isCumul || pendingSlop === 0;
  batchSlopMenu.disabled = state.tabConflict || pendingSlop === 0;
  batchSlopMenu.textContent = pendingSlop > 0 ? `${tr(state.locale, 'batchRejectSlop')} (${pendingSlop})` : tr(state.locale, 'batchRejectSlop');
  batchSurfMenu.hidden = isCumul || pendingSurface === 0;
  batchSurfMenu.disabled = state.tabConflict || pendingSurface === 0;
  batchSurfMenu.textContent = pendingSurface > 0 ? `${tr(state.locale, 'batchAcceptSurface')} (${pendingSurface})` : tr(state.locale, 'batchAcceptSurface');
  conflictBannerEl.hidden = !state.tabConflict;
  if (state.tabConflict) {
    chromeEls.conflictBannerText.textContent = tr(state.locale, state.tabConflictCleared ? 'conflictClearedBanner' : 'conflictBanner');
    chromeEls.conflictReloadBtn.textContent = tr(state.locale, state.tabConflictCleared ? 'conflictClearedBtn' : 'conflictReloadBtn');
  }
  cumulBannerEl.hidden = !isCumul;
  if (isCumul) {
    chromeEls.cumulBannerText.textContent = tr(state.locale, state.cumulativeMode === 'raw' ? 'cumulBannerRaw' : 'cumulBannerFinal', state.roundNum);
    chromeEls.cumulReturnBtn.textContent = tr(state.locale, 'cumulReturn', state.roundNum);
    for (const b of chromeEls.cumulModeBtns) b.setAttribute('aria-pressed', String(b.dataset.cumulMode === state.cumulativeMode));
  }
  const isSample = state.meta.isBuiltInSample;
  sampleCtaBtn.hidden = !isSample || isCumul;
  resumeBtn.hidden = !isSample || !state.lastSaved;
  if (state.lastSaved) resumeBtn.title = state.lastSaved.title;

  let showCompletion = false;
  if (isCumul || pendingRisk > 0) {
    if (!completionCardEl.hidden) completionCardEl.hidden = true;
  } else {
    const ctx = ctxOf();
    showCompletion = ctx ? renderCompletionCard(completionCardEl, ctx, {
      meta: state.meta,
      roundNum: state.roundNum,
      hasDeliveryUnchanged: Boolean(r.delivery && unchanged(r, r.delivery)),
      tabConflict: state.tabConflict,
      onDownloadFinal: () => downloadFinalAction(),
      onNextRound: () => startNextRound(),
      onMoreExports: () => openExportAction(),
    }) : false;
  }

  const pct = totalRisk > 0 ? Math.max(0, Math.min(1, (totalRisk - pendingRisk) / totalRisk)) : 1;
  progressWrap.hidden = false;
  progressFill.style.transform = `scaleX(${pct})`;
  progressFill.dataset.done = String(!isCumul && pendingRisk === 0);
  progressEl.disabled = isCumul || pendingRisk === 0;
  progressEl.title = isCumul || pendingRisk === 0
    ? ''
    : pendingSurface > 0
      ? tr(state.locale, 'reviewCountHint', pendingRisk, pendingSurface)
      : tr(state.locale, 'reviewCountHintOnly', pendingRisk);
  const prevProgText = progressEl.textContent;
  const nextProgText = isCumul
    ? tr(state.locale, state.cumulativeMode === 'raw' ? 'cumulProgressRaw' : 'cumulProgressFinal', r.tape.changes.length)
    : pendingRisk === 0 && totalRisk > 0
      ? tr(state.locale, 'progressDoneStat', totalRisk)
      : tr(state.locale, 'progressStat', pendingRisk);
  if (prevProgText !== nextProgText) {
    progressEl.textContent = nextProgText;
    if (prevProgText && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      progressEl.animate?.(
        [{ opacity: 0.35, transform: 'translateY(-4px)' }, { opacity: 1, transform: 'translateY(0)' }],
        { duration: 220, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' },
      );
    }
  }
  progressEl.dataset.done = String(!isCumul && pendingRisk === 0);

  expBtn.hidden = false;
  const nextExpClass = showCompletion ? 'btn btn-subtle' : 'btn btn-primary';
  if (expBtn.className !== nextExpClass) expBtn.className = nextExpClass;
  expBtn.disabled = isCumul || state.tabConflict;
  for (const { filterEl, countEl, tier } of chromeEls.tierFilters) {
    filterEl.setAttribute('aria-pressed', String(state.filters[tier]));
    const cStr = String(state.pendingOnly && !isCumul ? openCounts[tier] : counts[tier]);
    if (countEl.textContent !== cStr) countEl.textContent = cStr;
  }
  chromeEls.paperBar.hidden = !state.xray && !isCumul;
  chromeEls.paperBarLabel.textContent = state.xray
    ? tr(state.locale, 'paperLabelOrig')
    : isCumul ? tr(state.locale, 'paperLabelCumul') : '';
  chromeEls.paperBarExit.hidden = !state.xrayPinned;
  chromeEls.undoBtn.disabled = isCumul || state.tabConflict || state.undo.length === 0;
  chromeEls.redoBtn.hidden = isCumul || state.redo.length === 0;
  chromeEls.redoBtn.disabled = state.tabConflict || state.redo.length === 0;
  const sidebarOpen = window.innerWidth <= 760 ? mobileDrawerOpen : !state.focusMode;
  sidebarToggleBtn.setAttribute('aria-pressed', String(sidebarOpen));
  gridEl.classList.toggle('is-focus-mode', state.focusMode);
  judgePaneEl.inert = window.innerWidth > 760 && state.focusMode;
  paperEl.classList.toggle('show-surface', state.filters.SurfaceCopyedit);
}

const callbacks = {
  onSelect: (cid: number, scroll = false) => selectChange(cid, scroll),
  onDecide: decide,
  onContinue: () => navigatePending(1),
  onBatchDecide: (cids: number[], next: Decision, group?: number[]) => {
    if (state.cumulativeView || !guardWritable() || cids.length === 0) return;
    const prevActive = state.activeCid;
    const prevFlashed = next !== 'Pending' ? flashSpans(cids, 'settled') : clearSpanFlashes();
    const applied = applyBatch(cids.map((cid) => ({ cid, next })), state.undo, true, true);
    if (!applied) return;
    const shouldAdvance = state.autoAdvance && (next === 'Accepted' || next === 'Rejected');
    const remaining = group?.find(id => !isFullySettled(state.round!.decisions[id]));
    const nextCid = shouldAdvance ? remaining ?? findNextPendingCid(cids[cids.length - 1]) : null;
    if (nextCid !== null) state.activeCid = nextCid;
    const dirty = [...cids, ...prevFlashed];
    if (prevActive !== null) dirty.push(prevActive);
    if (nextCid !== null) dirty.push(nextCid);
    renderIncremental(dirty);
    if (shouldAdvance) {
      showToast(tr(state.locale, next === 'Rejected' ? 'stateRejected' : 'stateAccepted'), {
        label: tr(state.locale, 'undoShort'),
        onClick: () => { if (!state.cumulativeView && guardWritable()) undoRedo(false); },
      });
      if (nextCid !== null) scrollPaperIfNeeded(state.spans.get(nextCid), state.focusMode);
    }
  },
  onUndo: (cid: number) => {
    if (state.cumulativeView || !guardWritable()) return;
    const top = state.undo[state.undo.length - 1];
    if (top && top.length === 1 && top[0].cid === cid) undoRedo(false);
    else decide(cid, 'Pending');
  },
  onNextPending: (cid: number) => advanceAfterVerdict(cid),
  onApplyPartial: applyPartialSelection,
  onCommitEdit: (cid: number, text: string) => {
    const r = state.round;
    if (!r || !guardWritable()) return;
    const prevFlashed = flashSpans([cid], 'settled');
    const applied = applyBatch([{ cid, next: { Edited: text } }], state.undo, true, true);
    if (!applied) return;
    renderIncremental([cid, ...prevFlashed]);
    showToast(tr(state.locale, 'editSavedToast'));
  },
  onSetNote: (cid: number, note: string) => {
    if (!state.round || !guardWritable()) return;
    const prev = state.round.notes[cid];
    const clean = note.trim();
    if (clean === (prev ?? '')) return;
    if (clean) state.round.notes[cid] = clean; else delete state.round.notes[cid];
    persist(() => {
      if (!state.round) return;
      if (prev !== undefined) state.round.notes[cid] = prev; else delete state.round.notes[cid];
    });
    if (clean) showToast(tr(state.locale, 'noteSavedToast'));
  },
  onAllowThisRound: (cid: number) => {
    if (!state.round || state.cumulativeView || !guardWritable()) return;
    state.round.allowedOnce.add(cid);
    decide(cid, 'Accepted');
  },
  onFalsePositive: (cid: number) => {
    if (!state.round || !guardWritable()) return;
    decide(cid, 'Accepted');
    if (state.meta.isBuiltInSample) return;
    updateRulebook(recordFalsePositive(state.rulebook, state.round.tape, cid), true);
  },
  onPinBoundary: (text: string) => {
    pinFloatEl.hidden = true;
    if (state.meta.isBuiltInSample) {
      showToast(tr(state.locale, 'sampleRuleHint'));
      return;
    }
    updateRulebook(pinBoundary(state.rulebook, text), false);
    showToast(tr(state.locale, 'pinnedToast'));
  },
};

function toggleStructuralNote(sc: StructuralChange, checked: boolean): void {
  if (!state.round || state.cumulativeView || !sc.patchable || !guardWritable()) return;
  const prev = state.round.approvedNotes[sc.id];
  if (checked) state.round.approvedNotes[sc.id] = sc.rev_text;
  else delete state.round.approvedNotes[sc.id];
  persist(() => {
    if (!state.round) return;
    if (prev !== undefined) state.round.approvedNotes[sc.id] = prev; else delete state.round.approvedNotes[sc.id];
  });
  renderAll(false);
}

function renderPane(ctx: RenderContext): void {
  renderTriageSidebar(
    { rail: railEl, scopeBtn: scopeToggleBtn },
    ctx,
    callbacks,
    {
      pendingOnly: state.pendingOnly,
      onTogglePendingOnly: (pendingOnly) => {
        state.pendingOnly = pendingOnly;
        const live = ctxOf();
        if (live) {
          renderPane(live);
          syncChrome();
        }
      },
      onBatchRevertSlop: () => batchSlopAction(),
      onBatchRevertReverted: () => batchRevertedAction(),
      onSelectItem: (cid) => {
        setMobileDrawer(false);
        selectChange(cid, true);
      },
    },
  );
  syncMobileNavSheet(
    { sheet: mobileNavSheetEl, label: mobileSheetLabelEl, pos: mobileSheetPosEl, prevBtn: mobilePrevBtn, nextBtn: mobileNextBtn },
    ctx,
  );
}

let reflowPending = false;
function renderIncremental(dirtyCids: Iterable<number>): void {
  const ctx = ctxOf();
  if (!ctx) return;
  const card = getActiveVerdictCard(paperEl);
  const sameCard = card && card.dataset.cid === String(ctx.activeCid) ? card : null;
  const top = sameCard ? sameCard.getBoundingClientRect().top : undefined;
  if (reflowPending) {
    reflowPending = false;
    if (!tryPatchProofsheetLayout(paperEl, state.spans, dirtyCids, ctx)) {
      state.spans = renderProofsheet(paperEl, () => ctxOf() ?? ctx, callbacks);
    }
  } else syncChangedSpans(state.spans, dirtyCids, ctx);
  renderPane(ctx);
  syncChrome();
  syncPaperMarginIndicator(paperEl, state.spans, ctx);
  if (sameCard?.isConnected && top !== undefined && top >= 0 && top < innerHeight) {
    window.scrollBy({ top: sameCard.getBoundingClientRect().top - top, behavior: 'instant' });
  }
  if (dlgs.export.open) refreshExport();
}

function renderAll(rebuildPaper = true): void {
  const ctx = ctxOf();
  if (!ctx) return;
  if (rebuildPaper || ctx.view.variableGaps) state.spans = renderProofsheet(paperEl, () => ctxOf() ?? ctx, callbacks);
  else syncSpans(state.spans, ctx);
  renderStructuralAlerts(structAlertsEl, ctx.tape, state.round?.approvedNotes ?? {}, ctx.locale, toggleStructuralNote);
  renderPane(ctx);
  syncChrome();
  queueMicrotask(() => {
    const live = ctxOf();
    if (live && !workspaceWrapEl.hidden) syncPaperMarginIndicator(paperEl, state.spans, live);
  });
  if (dlgs.export.open) refreshExport();
}

function selectChange(cid: number, scroll: boolean): void {
  const prevActive = state.activeCid;
  const anchor = state.spans.get(cid);
  const top = !scroll && anchor ? anchor.getBoundingClientRect().top : undefined;
  state.activeCid = cid;
  renderIncremental(prevActive !== null ? [prevActive, cid] : [cid]);
  if (scroll) requestAnimationFrame(() => scrollPaperIfNeeded(anchor));
  else if (anchor && top !== undefined && top >= 0 && top < innerHeight) {
    window.scrollBy({ top: anchor.getBoundingClientRect().top - top, behavior: 'instant' });
  }
}

const layoutSig = (c: Change, d: Decision): number => {
  if (d === 'Rejected') return c.orig.start < c.orig.end ? 1 : 0;
  if (d === 'Pending') {
    const rev = pendingUsesRevisionByDefault(c.signals);
    const nonEmpty = rev ? c.rev.start < c.rev.end : c.orig.start < c.orig.end;
    return (rev ? 2 : 0) | (nonEmpty ? 1 : 0);
  }
  if (d === 'Accepted') return 2 | (c.rev.start < c.rev.end ? 1 : 0);
  if ('Edited' in d) return 2 | (d.Edited.length > 0 ? 1 : 0);
  return 4;
};

function applyBatch(
  updates: Array<{ cid: number; next: Decision }>,
  pushTo = state.undo, clearRedo = true, deferRender = false,
): boolean {
  const r = state.round;
  if (!r || !guardWritable()) return false;
  const batch: UndoEntry = [];
  for (const { cid, next } of updates) {
    const prev = r.decisions[cid];
    if (JSON.stringify(prev) === JSON.stringify(next)) continue;
    batch.push({ cid, prev });
    proofDrafts.delete(r.tape.changes[cid]);
    r.decisions[cid] = next;
  }
  if (batch.length === 0) return false;
  reflowPending = r.view.variableGaps && batch.some(({ cid, prev }) => {
    const cur = r.decisions[cid];
    const c = r.tape.changes[cid];
    const prevSig = layoutSig(c, prev);
    const curSig = layoutSig(c, cur);
    if (prevSig === curSig && prevSig !== 4) return false;
    return !r.view.canPatchSpan(cid, r.decisions) || typeof prev === 'object' || typeof cur === 'object';
  });
  pushTo.push(batch);
  if (clearRedo) state.redo = [];
  persist(() => {
    if (state.round !== r) return;
    for (const u of [...batch].reverse()) {
      r.decisions[u.cid] = u.prev;
    }
    if (pushTo[pushTo.length - 1] === batch) pushTo.pop();
  });
  if (!deferRender) renderIncremental(batch.map((u) => u.cid));
  return true;
}

function undoRedo(redo: boolean): void {
  const batch = (redo ? state.redo : state.undo).pop();
  if (!batch) return;
  const fromHistory = document.activeElement?.matches('#undo-btn, #redo-btn');
  const focusInPaper = fromHistory || Boolean(!document.activeElement || document.activeElement === document.body || document.activeElement.closest('#manuscript-paper'));
  hideToast();
  const prevActive = state.activeCid;
  const restoredIds = batch.map((u) => u.cid);
  const targetCid = restoredIds[0];
  const prevFlashed = flashSpans(restoredIds, redo ? 'settled' : 'restored');
  const applied = applyBatch([...batch].reverse().map((u) => ({ cid: u.cid, next: u.prev })), redo ? state.undo : state.redo, false, true);
  if (!applied) return;
  if (targetCid !== undefined) state.activeCid = targetCid;
  const dirty = [...restoredIds, ...prevFlashed];
  if (prevActive !== null) dirty.push(prevActive);
  renderIncremental(dirty);
  if (targetCid !== undefined) {
    const targetSpan = state.spans.get(targetCid);
    if (focusInPaper) targetSpan?.focus({ preventScroll: true });
    if (targetCid !== prevActive) requestAnimationFrame(() => scrollPaperIfNeeded(targetSpan));
  }
}

function applyPartialSelection(cid: number, adoptedDeltaIds: number[]): void {
  const r = state.round;
  if (!r) return;
  const allIds = r.tape.changes[cid].signals.deltas.map((d) => d.id);
  const adopted = new Set(adoptedDeltaIds);
  const reverted = allIds.filter((id) => !adopted.has(id));
  decide(cid, partialChoice(r.decisions[cid], reverted, allIds.length));
}

function setXray(active: boolean): void {
  const ctx = ctxOf();
  if (state.xray === active || !ctx) return;
  state.xray = active;
  if (ctx.view.variableGaps) state.spans = renderProofsheet(paperEl, () => ctxOf() ?? ctx, callbacks);
  else syncSpans(state.spans, { ...ctx, xray: active });
  syncChrome();
}

function setFocusMode(active: boolean): void {
  const prevActive = state.activeCid;
  state.focusMode = active;
  if (active && state.round && (state.activeCid === null || isFullySettled(state.round.decisions[state.activeCid]))) {
    const next = pendingQueue(visibleChanges(state.round.tape, state.filters), state.round.decisions)[0];
    if (next) state.activeCid = next.id;
  }
  if (state.activeCid !== prevActive) {
    const dirty: number[] = [];
    if (prevActive !== null) dirty.push(prevActive);
    if (state.activeCid !== null) dirty.push(state.activeCid);
    renderIncremental(dirty);
  } else {
    syncChrome();
    const ctx = ctxOf();
    if (ctx && !workspaceWrapEl.hidden) syncPaperMarginBarOnly(paperEl, state.spans, ctx);
  }
  if (active && state.activeCid !== null) {
    const sentence = state.spans.get(state.activeCid);
    scrollPaperIfNeeded(sentence, true);
    sentence?.focus({ preventScroll: true });
  } else if (!active) {
    // Re-align sidebar gliding pill after the grid expansion finishes.
    window.setTimeout(() => syncSidebarGlidePill(railEl), 360);
  }
}

function openCumulativeView(mode: 'final' | 'raw'): void {
  if (state.roundNum < 2 || !state.rootOrigText || !state.round) return;
  abortInFlightSniper();
  resetExportAuth();
  const target = mode === 'final'
    ? activeText(state.round)
    : state.round.tape.rev;
  state.cumulativeMode = mode;
  state.cumulativeView = makeRound(audit(state.rootOrigText, target, state.rulebook));
  state.activeCid = firstCid(state.cumulativeView.tape);
  renderAll(true);
}

function toggleRoundView(): void {
  if (state.roundNum < 2 || !state.rootOrigText || !state.round) return;
  if (!state.cumulativeView) {
    openCumulativeView('final');
    return;
  }
  abortInFlightSniper();
  resetExportAuth();
  state.cumulativeView = null;
  state.cumulativeMode = null;
  state.activeCid = firstCid(state.round.tape, state.round.decisions);
  renderAll(true);
}

function activeText(r: Round): string {
  return r.delivery && unchanged(r, r.delivery) ? r.delivery.text : mergeDocument(r.tape, r.decisions, 'safe');
}

function rememberDelivery(version: Delivery): void {
  if (!state.round || state.meta.isBuiltInSample) return;
  state.round.delivery = version;
  syncChrome();
  if (dlgs.export.open) byId('next-round-btn').textContent = tr(state.locale, 'fromDelivery', state.roundNum + 1);
  patchMergedHashQuietly(state.sessionEpoch, roundKey(), version.text);
  persist(undefined, true);
}

function currentVersion(r: Round): Delivery {
  return finalize(r.tape, r.decisions, state.meta.origDocxBytes, 'safe', filterValidApprovedNotes(r.tape, r.approvedNotes),
    {roundNum: state.roundNum, parentKey: state.parentKey}, state.rulebook);
}

function startNextRound(): void {
  const r = state.round;
  if (!r || state.cumulativeView || state.meta.isBuiltInSample || !guardWritable()) return;
  const [last, current] = baselineChoices(r, () => currentVersion(r));
  if (!current) return advanceRound(r, last);
  const choice = h('dialog', 'modal-dialog modal-confirm baseline-choice');
  const pick = (key: 'lastDelivery' | 'currentDraft', version: Delivery) => {
    const button = h('button', 'btn btn-subtle', tr(state.locale, key));
    button.onclick = () => { choice.close(); advanceRound(r, version); };
    return h('div', undefined, button, h('p', 'group-occ-text', version.text),
      ...Object.entries(version.notes).map(([id, text]) => h('p', 'group-occ-text', `${id}：${text}`)));
  };
  const cancel = h('button', 'btn btn-subtle', tr(state.locale, 'editCancelBtn'));
  cancel.onclick = () => choice.close();
  choice.append(
    h('div', 'dialog-body', pick('lastDelivery', last), pick('currentDraft', current)),
    h('div', 'dialog-foot', cancel),
  );
  choice.onclose = () => choice.remove();
  document.body.append(choice);
  choice.showModal();
}

function advanceRound(r: Round, version: Delivery): void {
  if (state.round !== r || state.cumulativeView || !guardWritable()) return;
  if (unchanged(r, version)) commitRoundToRulebook();
  const { text: mergedText, word: nextOrigDocx } = version;
  clearTimeout(mergedHashTimer);
  patchMergedHashQuietly(state.sessionEpoch, roundKey(), mergedText);
  persist(undefined, true);
  const chain: ChainParent = { previous: version.claims, parentKey: roundKey(), rootOrigText: state.rootOrigText ?? r.tape.orig, roundNum: state.roundNum };
  if (dlgs.export.open) dlgs.export.close();
  if (nextOrigDocx) {
    void sha256Bytes(nextOrigDocx).then((h) => {
      if (state.round !== r || state.tabConflict) return;
      if (h) void db.put('blobs', h, nextOrigDocx);
      intakeCtl?.prefillNextRound(mergedText, nextOrigDocx, h || undefined, state.meta.title, state.meta.ext, chain);
    });
  } else {
    intakeCtl?.prefillNextRound(mergedText, null, undefined, state.meta.title, state.meta.ext, chain);
  }
}

function refreshExport(): void {
  const r = state.round;
  const ctx = ctxOf();
  if (!r || !ctx || state.cumulativeView || state.tabConflict) return;
  byId('next-round-btn').textContent = tr(state.locale, r.delivery && unchanged(r,r.delivery) ? 'fromDelivery' : 'railNextBtn', state.roundNum + 1);
  renderExportDialog(
    ctx, state.meta, state.rulebook, r.approvedNotes,
    (cid) => decide(cid, 'Accepted'),
    (cids) => applyBatch(cids.map((cid) => ({ cid, next: 'Accepted' }))),
    toggleStructuralNote,
    startNextRound, rememberDelivery,
    () => !state.tabConflict && !state.cumulativeView,
  );
}

function refreshRulebook(): void {
  renderRulebookDialog(state.rulebook, state.locale, state.skillHandleName, {
    hasRound: Boolean(state.round && !state.cumulativeView),
    onChange: (next) => updateRulebook(next, true),
    onBind: () => { void bindSkillFile(state.rulebook, state.locale).then((name) => { if (name) { state.skillHandleName = name; refreshRulebook(); } }); },
    onRecord: () => {
      if (state.meta.isBuiltInSample) {
        showToast(tr(state.locale, 'sampleRuleHint'));
        return;
      }
      const before = state.rulebook;
      const after = commitRoundToRulebook();
      refreshRulebook();
      showToast(tr(state.locale, after === before ? 'ruleNothingToRecordToast' : 'ruleRecordedToast'));
    },
  });
}

async function hydrateRound(epoch: number, key: string, tape: DocumentTape, chain: ChainParent | undefined, isSample: boolean): Promise<void> {
  if (isSample) return;
  const saved = await db.get<SavedRound>('rounds', key);
  if (state.sessionEpoch !== epoch || roundKey() !== key || !state.round) return;
  if (saved) {
    restoreRound(state.round, saved);
    if (!chain && saved.roundNum > 1) Object.assign(state, { roundNum: saved.roundNum, parentKey: saved.parentKey, rootOrigText: saved.rootOrigText });
    state.lastMergedHash = saved.mergedHash;
    state.roundRev = saved.rev ?? 0;
    state.activeCid = firstCid(tape, state.round.decisions);
    renderAll(false);
    if (state.activeCid !== null) scrollPaperIfNeeded(state.spans.get(state.activeCid));
    return;
  }
  if (chain) { persist(); return; }
  const parents = (await db.all<SavedRound>('rounds'))?.filter(r => r.mergedHash && r.mergedHash === tape.orig_hash);
  const parent = parents?.length === 1 ? parents[0] : undefined;
  if (state.sessionEpoch !== epoch || roundKey() !== key) return;
  if (parent) {
    Object.assign(state, { roundNum: parent.roundNum + 1, parentKey: parent.storageKey ?? `${parent.origHash}:${parent.revHash}`, rootOrigText: parent.rootOrigText || parent.origText });
    if (parent.alignmentKeys && parent.delivery?.text === tape.orig && state.round) {
      state.round.previous = parent.delivery.claims;
      matchPrevious(tape, state.round.previous);
      state.activeCid = firstCid(tape);
      renderAll(false);
    } else syncChrome();
  }
  persist();
}

function mountTape(tape: DocumentTape, meta: DocMeta, chain?: ChainParent, initialSaved?: SavedRound): void {
  clearWorkbenchSkeleton();
  abortInFlightSniper();
  cancelPendingPersist();
  resetExportAuth();
  if (dlgs.sniper.open) dlgs.sniper.close();
  if (dlgs.export.open) dlgs.export.close();
  if (dlgs.shortcuts.open) dlgs.shortcuts.close();
  setMobileDrawer(false);
  const epoch = state.sessionEpoch + 1;
  const round = makeRound(tape);
  // A fresh R2 may have exactly the same file pair as R1. It must not hydrate R1 verdicts.
  round.storageKey = initialSaved?.storageKey ?? (chain && !initialSaved ? `round-${crypto.randomUUID?.() ?? Date.now()}` : undefined);
  if (initialSaved) restoreRound(round, initialSaved);
  else if (chain) {
    round.previous = chain.previous;
    matchPrevious(tape, round.previous ?? []);
  }
  Object.assign(state, {
    sessionEpoch: epoch, round, cumulativeView: null, cumulativeMode: null, meta, undo: [], redo: [], focusMode: false,
    origDocxHash: meta.origFileHash ?? initialSaved?.origDocxHash ?? null,
    revDocxHash: meta.revFileHash ?? initialSaved?.revDocxHash ?? null,
    blobsPersisted: false, lastMergedHash: initialSaved?.mergedHash ?? '',
    roundNum: chain ? chain.roundNum + 1 : 1, parentKey: chain ? chain.parentKey : null,
    rootOrigText: chain ? chain.rootOrigText : tape.orig, activeCid: firstCid(tape, round.decisions),
    roundRev: initialSaved?.rev ?? 0, tabConflict: false, tabConflictCleared: false,
  });
  if (meta.origDocxBytes) {
    if (meta.origFileHash) void db.put('blobs', meta.origFileHash, meta.origDocxBytes);
    else void ensureDocxBlob(meta.origDocxBytes, null).then((h) => { if (state.sessionEpoch === epoch && h) state.origDocxHash = h; });
  }
  if (meta.revDocxBytes) {
    if (meta.revFileHash) void db.put('blobs', meta.revFileHash, meta.revDocxBytes);
    else void ensureDocxBlob(meta.revDocxBytes, null).then((h) => { if (state.sessionEpoch === epoch && h) state.revDocxHash = h; });
  }
  renderAll(true);
  if (state.activeCid !== null) scrollPaperIfNeeded(state.spans.get(state.activeCid));
  if (!initialSaved) void hydrateRound(epoch, roundKey(), tape, chain, meta.isBuiltInSample);
}

function loadSample(locale: Locale): void {
  const finish = async (): Promise<void> => {
    const [{ orig, rev }] = await Promise.all([loadSamplePair(locale), ensureWasm()]);
    mountTape(audit(orig, rev), { title: tr(locale, 'sampleTitle'), ext: '.txt', origDocxBytes: null, revDocxBytes: null, isBuiltInSample: true });
  };
  if (!isWasmReady()) scheduleWorkbenchSkeleton(1000);
  void finish();
}

function openPartialDemo(adopted?: [boolean, boolean]): void {
  const mount = (orig: string, rev: string): void => {
    const tape = audit(orig, rev);
    mountTape(
      tape,
      { title: tr(state.locale, 'sampleTitle'), ext: '.txt', origDocxBytes: null, revDocxBytes: null, isBuiltInSample: true },
    );
    const deltas = tape.changes[0]?.signals.deltas ?? [];
    if (adopted && state.round && deltas.length > 0) {
      const revertedIds: number[] = [];
      if (!adopted[0]) revertedIds.push(deltas[0].id);
      if (!adopted[1]) {
        for (let i = 1; i < deltas.length; i += 1) revertedIds.push(deltas[i].id);
      }
      state.round.decisions[0] = revertedIds.length === 0
        ? 'Accepted'
        : revertedIds.length === deltas.length
          ? 'Rejected'
          : { PartialRevert: revertedIds, pending: revertedIds };
      renderAll(true);
    }
    queueMicrotask(() => togglePartialDrawer(paperEl, true));
  };
  const cached = getSamplePairSync(state.locale);
  if (isWasmReady() && cached) { mount(cached.orig, cached.rev); return; }
  if (!isWasmReady()) scheduleWorkbenchSkeleton(1000);
  void Promise.all([loadSamplePair(state.locale), ensureWasm()]).then(([{ orig, rev }]) => mount(orig, rev));
}

function setLocale(next: Locale, forceSample: boolean): void {
  if (!forceSample && next === state.locale) return;
  state.locale = next;
  storageSet('ad-locale', next);
  applyStaticI18n(next);
  landingCtl?.syncLocale(next);
  intakeCtl?.syncButton();
  if (forceSample || (state.round && state.meta.isBuiltInSample)) loadSample(next);
  else if (state.round) renderAll(false);
  else syncChrome();
}

function syncThemeChrome(): void {
  const osDark = Boolean(window.matchMedia?.('(prefers-color-scheme: dark)').matches);
  const stored = storageGet('ad-theme');
  const isDark = stored === 'dark' || (stored !== 'light' && osDark);
  const inLanding = !landingShellEl.hidden;
  const tc = document.getElementById('meta-theme-color') as HTMLMetaElement | null;
  if (tc) {
    tc.content = isDark
      ? (inLanding ? '#101114' : '#0f1013')
      : (inLanding ? '#f8f6f2' : '#f2f0ec');
  }
}

let themeSwitchTimer: number | undefined;
function toggleTheme(): void {
  const apply = (): void => {
    const osDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
    const stored = storageGet('ad-theme');
    const target = (stored ? stored === 'dark' : osDark) ? 'light' : 'dark';
    const useOs = (target === 'dark') === osDark;
    if (useOs) { storageDel('ad-theme'); delete document.documentElement.dataset.theme; }
    else { storageSet('ad-theme', target); document.documentElement.dataset.theme = target; }
    const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
    if (meta) meta.content = useOs ? 'light dark' : target;
    syncThemeChrome();
  };
  const reduced = Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)').matches);
  const startVT = (document as Document & { startViewTransition?: (cb: () => void) => unknown }).startViewTransition;
  if (!reduced && typeof startVT === 'function') {
    document.documentElement.dataset.themeTransition = 'true';
    const vt = startVT.call(document, apply) as { finished?: Promise<void> } | undefined;
    void vt?.finished?.finally(() => { delete document.documentElement.dataset.themeTransition; });
    return;
  }
  if (!reduced) {
    clearTimeout(themeSwitchTimer);
    document.documentElement.classList.add('is-theme-switching');
    apply();
    themeSwitchTimer = window.setTimeout(() => { document.documentElement.classList.remove('is-theme-switching'); }, 300);
    return;
  }
  apply();
}

function stepChange(dir: 1 | -1): void {
  const r = displayedRound();
  if (!r) return;
  const items = visibleChanges(r.tape, state.filters);
  if (items.length > 0) selectChange(items[(items.findIndex((c) => c.id === state.activeCid) + dir + items.length) % items.length].id, true);
}

async function resumeLastSession(): Promise<void> {
  const saved = state.lastSaved;
  if (!saved) return;
  if (!isWasmReady()) { scheduleWorkbenchSkeleton(1000); await ensureWasm(); }
  const [cachedOrig, cachedRev] = await Promise.all([
    saved.origDocxHash ? db.get<Uint8Array>('blobs', saved.origDocxHash) : Promise.resolve(null),
    saved.revDocxHash ? db.get<Uint8Array>('blobs', saved.revDocxHash) : Promise.resolve(null),
  ]);
  const tape = audit(cachedOrig ?? saved.origText, cachedRev ?? saved.revText, state.rulebook);
  if ((saved.origDocxHash && !cachedOrig) || (saved.revDocxHash && !cachedRev) || (saved.ext === '.docx' && !cachedOrig)) {
    for (const c of tape.changes) c.signals.adoption = null;
  }
  mountTape(
    tape,
    {
      title: saved.title, ext: saved.ext, origDocxBytes: cachedOrig, revDocxBytes: cachedRev,
      origFileHash: saved.origDocxHash, revFileHash: saved.revDocxHash, isBuiltInSample: false,
    },
    saved.roundNum > 1 && saved.parentKey ? { parentKey: saved.parentKey, rootOrigText: saved.rootOrigText, roundNum: saved.roundNum - 1 } : undefined,
    saved,
  );
  if (saved.ext === '.docx' && !cachedOrig) showToast(tr(state.locale, 'resumeDocxHint'));
}

function startDocRename(): void {
  if (!state.round || state.cumulativeView || !guardWritable()) return;
  const pill = byId('doc-title-pill');
  const titleEl = byId('doc-title');
  const input = byId<HTMLInputElement>('doc-title-input');
  const editIcon = byId('doc-title-edit-icon');
  if (!input.hidden) return;
  const prev = state.meta.title;
  pill.classList.add('is-renaming');
  titleEl.hidden = true;
  editIcon.hidden = true;
  input.hidden = false;
  input.value = prev;
  input.focus();
  input.select();
  let done = false;
  const finish = (commit: boolean): void => {
    if (done) return;
    done = true;
    pill.classList.remove('is-renaming');
    input.hidden = true;
    titleEl.hidden = false;
    input.onkeydown = null;
    input.onblur = null;
    const next = input.value.trim();
    if (commit && next && next !== prev) {
      state.meta.title = next;
      if (state.lastSaved && (state.lastSaved.storageKey ?? `${state.lastSaved.origHash}:${state.lastSaved.revHash}`) === roundKey()) {
        state.lastSaved = { ...state.lastSaved, title: next };
      }
      persist();
      syncChrome();
      showToast(tr(state.locale, 'renamedToast', next));
    } else {
      syncChrome();
    }
  };
  input.onblur = () => finish(true);
  input.onkeydown = (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      finish(true);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      finish(false);
    }
  };
}

function wireControls(): void {
  installDialogAndPopoverFallbacks();
  intakeCtl = wireIntakeDialog((p: IntakePayload) => {
    mountTape(audit(p.origDocx ?? p.origText, p.revDocx ?? p.revText, state.rulebook),
      {
        title: p.title, ext: p.ext, origDocxBytes: p.origDocx, revDocxBytes: p.revDocx,
        origFileHash: p.origFileHash, revFileHash: p.revFileHash, isBuiltInSample: false,
      }, p.chainParent);
  }, (loc) => setLocale(loc, true));

  onTabSync((ev) => {
    if (ev.type === 'local-cleared') {
      state.lastSaved = null;
      if (state.round && !state.meta.isBuiltInSample) enterTabConflict(true);
      syncChrome();
      return;
    }
    if (ev.type === 'round-saved' && state.round && !state.meta.isBuiltInSample && ev.key === roundKey() && (ev.rev ?? 0) > state.roundRev) {
      enterTabConflict(false);
      syncChrome();
    }
  });

  const runBatchWithUndo = (updates: Array<{ cid: number; next: Decision }>, next: Decision): void => {
    if (updates.length === 0 || !guardWritable()) return;
    if (applyBatch(updates, state.undo, true, true)) {
      const r = state.round;
      const allClear = Boolean(r && r.tape.changes.every((c) => !needsReview(c, r.decisions[c.id])));
      if (allClear) state.activeCid = null;
      else if (state.activeCid !== null && updates.some((u) => u.cid === state.activeCid)) {
        state.activeCid = findNextPendingCid(state.activeCid) ?? state.activeCid;
      }
      renderIncremental(updates.map((u) => u.cid));
      if (allClear && !completionCardEl.hidden) {
        window.scrollTo({
          top: 0,
          behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth',
        });
      }
      const msg = tr(state.locale, next === 'Rejected' ? 'batchRevertedToast' : 'batchAdoptedToast', updates.length);
      showToast(msg, { label: tr(state.locale, 'undoShort'), onClick: () => { if (!state.cumulativeView && guardWritable()) undoRedo(false); } });
    }
  };
  const batchPending = (tier: RiskTier, next: Decision): void => {
    const r = state.round;
    if (!r) return;
    runBatchWithUndo(r.tape.changes.filter((c) => c.signals.tier === tier && r.decisions[c.id] === 'Pending').map((c) => ({ cid: c.id, next })), next);
  };
  const batchReverted = (): void => {
    const r = state.round;
    if (!r) return;
    runBatchWithUndo(r.tape.changes.filter((c) => c.signals.reverted_before && c.prior?.exact !== false && r.decisions[c.id] === 'Pending').map((c) => ({ cid: c.id, next: 'Rejected' as Decision })), 'Rejected');
  };

  dlgs.sniper.addEventListener('close', abortInFlightSniper);
  const openExportDialog = (): void => {
    if (!state.round || state.cumulativeView || !guardWritable()) return;
    resetExportAuth();
    byId<HTMLDetailsElement>('more-exports-details').open = false;
    refreshExport();
    dlgs.export.showModal();
  };
  const triggerFinalDownloadOrCheckout = (): void => {
    const r = state.round;
    if (!r || state.cumulativeView || !guardWritable()) return;
    const needsCheckout = r.tape.changes.some((c) => pendingParts(r.decisions[c.id], c) > 0);
    const hasStructChanges = (r.tape.structural_changes?.length ?? 0) > 0;
    if (needsCheckout || hasStructChanges) {
      openExportDialog();
      return;
    }
    const version = currentVersion(r);
    downloadCleanFinal(version, state.meta);
    rememberDelivery(version);
    showToast(tr(state.locale, 'downloadedFinalToast'));
  };
  batchSlopAction = () => { if (!state.cumulativeView) batchPending('VoiceSlop', 'Rejected'); };
  batchRevertedAction = () => { if (!state.cumulativeView) batchReverted(); };
  downloadFinalAction = () => triggerFinalDownloadOrCheckout();
  openExportAction = () => openExportDialog();

  const clicks: Record<string, () => void> = {
    'sidebar-toggle-btn': () => {
      if (window.innerWidth <= 760) {
        setMobileDrawer(!mobileDrawerOpen);
        syncChrome();
      } else {
        setFocusMode(!state.focusMode);
      }
    },
    'drawer-close-btn': () => { setMobileDrawer(false); syncChrome(); },
    'drawer-scrim': () => { setMobileDrawer(false); syncChrome(); },
    'mobile-drawer-btn': () => { setMobileDrawer(!mobileDrawerOpen); syncChrome(); },
    'mobile-prev-btn': () => stepChange(-1),
    'mobile-next-btn': () => stepChange(1),
    'paper-bar-exit': () => { state.xrayPinned = false; setXray(false); },
    'round-btn': toggleRoundView, 'cumul-return-btn': toggleRoundView,
    'progress-stat': () => navigatePending(1, true),
    'shortcuts-btn': () => { if (state.round) dlgs.shortcuts.showModal(); },
    'conflict-reload-btn': () => { void reloadLatestRound(); },
    'intake-btn': () => { if (!state.round) byId('orig-file').focus(); else intakeCtl?.openFresh(); },
    'landing-sample-btn': () => loadSample(state.locale),
    'demo-audit-mine-btn': () => {
      if (window.location.search) {
        try { window.history.replaceState(null, '', window.location.pathname); } catch {}
      }
      enterLanding(true);
      byId('orig-file').focus();
    },
    'landing-resume-btn': () => { void resumeLastSession(); },
    'resume-btn': () => { void resumeLastSession(); },
    'export-btn': triggerFinalDownloadOrCheckout,
    'more-export-menu-btn': openExportDialog,
    'undo-btn': () => { if (!state.cumulativeView && guardWritable()) undoRedo(false); },
    'redo-btn': () => { if (!state.cumulativeView && guardWritable()) undoRedo(true); },
    'theme-btn': toggleTheme,
    'rename-doc-menu-btn': () => startDocRename(),
    'batch-reject-reverted': () => { if (!state.cumulativeView) batchReverted(); },
    'batch-reject-slop': () => { if (!state.cumulativeView) batchPending('VoiceSlop', 'Rejected'); },
    'batch-accept-surface': () => {
      openExportDialog();
      const sweep = byId<HTMLDetailsElement>('tier3-sweep-details');
      sweep.open = true;
      sweep.scrollIntoView({ block: 'nearest' });
    },
    'sweep-adopt': async () => {
      const r = state.round;
      if (!r || state.cumulativeView || !guardWritable()) return;
      const decisions = r.decisions;
      const batch = await confirmedWording(r.tape, decisions, (count) => confirmAction({
        title: tr(state.locale, 'wordingConfirm', count),
        lead: tr(state.locale, 'wordingScope'),
        confirmLabel: tr(state.locale, 'wordingAdopt', count),
        primary: true,
      }));
      if (!batch.length || state.round !== r || r.decisions !== decisions || state.cumulativeView || !guardWritable()) return;
      dlgs.export.close();
      runBatchWithUndo(batch.map((cid) => ({ cid, next: 'Accepted' })), 'Accepted');
    },
    'rulebook-btn': () => { refreshRulebook(); dlgs.rulebook.showModal(); },
    'sniper-btn': () => {
      if (!state.round || state.cumulativeView) return;
      abortInFlightSniper();
      const expectedEpoch = state.sessionEpoch;
      const expectedKey = roundKey();
      const isCurrent = (): boolean => state.sessionEpoch === expectedEpoch && roundKey() === expectedKey && !state.cumulativeView && Boolean(state.round);
      renderSniperDialog(state.round.tape, state.rulebook, state.locale, isCurrent, (fn) => { state.cancelSniper = fn; }, (res, summary) => {
        if (!isCurrent() || !state.round) return;
        if (res.tape.orig_hash !== state.round.tape.orig_hash || res.tape.rev_hash !== state.round.tape.rev_hash || res.tape.changes.length !== state.round.decisions.length) return;
        const keys = alignmentKeys(res.tape);
        if (keys.some((key, i) => key !== state.round!.alignmentKeys[i])) return;
        matchPrevious(res.tape, state.round.previous ?? []);
        state.round = { ...state.round, tape: res.tape, view: new Utf8TapeView(res.tape) };
        dlgs.sniper.close();
        renderAll(false);
        showToast(summary);
      });
      dlgs.sniper.showModal();
    },
    'sniper-folded-btn': () => {
      state.filters.SurfaceCopyedit = true;
      const first = displayedRound()?.tape.changes.find((c) => c.signals.sniper_folded);
      if (first) selectChange(first.id, true); else renderAll(false);
    },
    'reset-session-btn': () => {
      if (!state.round || state.cumulativeView || !guardWritable()) return;
      void confirmAction({
        title: tr(state.locale, 'confirmResetTitle'),
        lead: tr(state.locale, 'confirmResetLead'),
        note: tr(state.locale, 'confirmResetSafe'),
        confirmLabel: tr(state.locale, 'confirmResetBtn'),
      }).then((ok) => {
        if (!ok || !state.round || state.cumulativeView || !guardWritable()) return;
        for (const c of state.round.tape.changes) proofDrafts.delete(c);
        Object.assign(state.round, { delivery: undefined, decisions: pendingDecisions(state.round.tape), notes: {}, approvedNotes: {}, allowedOnce: new Set(), recordedDecisions: pendingDecisions(state.round.tape) });
        state.undo = []; state.redo = [];
        persist();
        renderAll(false);
      });
    },
    'clear-local-btn': () => {
      void confirmAction({
        title: tr(state.locale, 'confirmClearTitle'),
        lead: tr(state.locale, 'confirmClearLead'),
        items: [tr(state.locale, 'confirmClearItem1'), tr(state.locale, 'confirmClearItem2'), tr(state.locale, 'confirmClearItem3')],
        note: tr(state.locale, 'confirmClearSafe'),
        confirmLabel: tr(state.locale, 'confirmClearBtn'),
      }).then((ok) => {
        if (!ok) return;
        abortInFlightSniper();
        cancelPendingPersist();
        state.sessionEpoch += 1;
        if (dlgs.export.open) dlgs.export.close();
        if (dlgs.sniper.open) dlgs.sniper.close();
        if (dlgs.rulebook.open) dlgs.rulebook.close();
        persistChain = persistChain.catch(() => {}).then(async () => {
          await Promise.all([db.clear('rounds'), db.clear('blobs'), db.clear('meta')]);
          clearSniperStorage();
          state.rulebook = { terms: {}, rejected_claims: [], pinned_boundaries: [], dismissed_anchors: [], custom_notes: [] };
          state.skillHandleName = null;
          state.lastSaved = null;
          broadcastTabSync({ type: 'local-cleared' });
          enterLanding(true);
          showToast(tr(state.locale, 'clearedLocalToast'));
        });
      });
    },
  };
  for (const [id, , tier] of TIER_FILTERS) clicks[id] = () => {
    state.filters[tier] = !state.filters[tier];
    const r = displayedRound();
    if (r && (state.activeCid === null || !state.filters[r.tape.changes[state.activeCid].signals.tier])) {
      const visible = visibleChanges(r.tape, state.filters);
      state.activeCid = pendingQueue(visible, r.decisions)[0]?.id ?? visible[0]?.id ?? null;
    }
    const ctx = ctxOf();
    if (ctx) {
      syncSpans(state.spans, ctx);
      renderPane(ctx);
      syncChrome();
      syncPaperMarginIndicator(paperEl, state.spans, ctx);
    }
  };
  for (const [id, fn] of Object.entries(clicks)) byId(id).addEventListener('click', fn);

  const docTitlePill = byId('doc-title-pill');
  const docTitleEl = byId('doc-title');
  docTitlePill.addEventListener('click', (e) => {
    if (docTitlePill.dataset.editable !== 'true') return;
    if (e.target instanceof HTMLInputElement) return;
    startDocRename();
  });
  docTitleEl.addEventListener('keydown', (e) => {
    if (docTitleEl.dataset.editable === 'true' && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      startDocRename();
    }
  });
  document.documentElement.dataset.inputModality = 'pointer';
  const TACTILE_SELECTOR = 'button, .dropzone, .sweep-summary, .doc-title-pill[data-editable="true"]';
  window.addEventListener('pointerdown', (e) => {
    document.documentElement.dataset.inputModality = 'pointer';
    const el = e.target instanceof Element ? e.target.closest<HTMLElement>(TACTILE_SELECTOR) : null;
    if (!el || el.matches(':disabled')) return;
    el.classList.add('is-tactile-down');
    const clear = () => window.setTimeout(() => el.classList.remove('is-tactile-down'), e.pointerType === 'mouse' ? 60 : 120);
    window.addEventListener('pointerup', clear, { once: true });
    window.addEventListener('pointercancel', clear, { once: true });
  }, { capture: true, passive: true });
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Tab' || e.key.startsWith('Arrow')) document.documentElement.dataset.inputModality = 'keyboard';
  }, { capture: true, passive: true });

  landingCtl = initLanding(state.locale, {
    onOpenPartialDemo: openPartialDemo,
    onPasteToggle: () => intakeCtl?.syncButton(),
  });

  const isOfflineFile = Boolean((window as { __AD_WASM_B64?: string }).__AD_WASM_B64);
  for (const id of ['offline-dl-link', 'offline-dl-menu-link']) {
    const a = byId(id);
    a.hidden = isOfflineFile;
    a.addEventListener('click', () => showToast(tr(state.locale, 'downloadOfflineToast')));
  }
  const autoCheck = byId<HTMLInputElement>('auto-advance-check');
  autoCheck.checked = state.autoAdvance;
  autoCheck.addEventListener('change', () => {
    state.autoAdvance = autoCheck.checked;
    try { localStorage.setItem('ad-auto-advance', state.autoAdvance ? '1' : '0'); } catch {}
  });
  const xrayCheck = byId<HTMLInputElement>('settings-xray-check');
  xrayCheck.addEventListener('change', () => { state.xrayPinned = xrayCheck.checked; setXray(state.xrayPinned); });
  toastEl.addEventListener('pointerenter', () => { toastHold = true; clearTimeout(toastTimer); });
  toastEl.addEventListener('pointerleave', () => { toastHold = false; if (!toastEl.hidden) scheduleToastHide(Math.min(toastDismissMs, 1400)); });
  toastEl.addEventListener('focusin', () => { toastHold = true; clearTimeout(toastTimer); });
  toastEl.addEventListener('focusout', () => { if (!toastEl.contains(document.activeElement)) { toastHold = false; if (!toastEl.hidden) scheduleToastHide(Math.min(toastDismissMs, 1400)); } });

  document.querySelectorAll<HTMLButtonElement>('#cumul-mode-group .seg-btn').forEach((b) => {
    b.addEventListener('click', () => {
      const mode = b.dataset.cumulMode === 'raw' ? 'raw' : 'final';
      if (state.cumulativeMode !== mode) openCumulativeView(mode);
    });
  });

  document.querySelectorAll<HTMLButtonElement>('#locale-group .seg-btn').forEach((b) => b.addEventListener('click', () => setLocale(parseLocale(b.dataset.locale), false)));
  let pendingPinText = '';
  pinFloatEl.addEventListener('mousedown', (e) => e.preventDefault());
  pinFloatEl.addEventListener('click', () => { if (pendingPinText) { callbacks.onPinBoundary(pendingPinText); pendingPinText = ''; window.getSelection()?.removeAllRanges(); } });
  paperEl.addEventListener('mouseup', () => {
    if (state.meta.isBuiltInSample) { pinFloatEl.hidden = true; return; }
    const sel = window.getSelection();
    const txt = sel?.toString().trim() ?? '';
    if (!sel || sel.isCollapsed || txt.length < 4 || !paperEl.contains(sel.anchorNode)) { pinFloatEl.hidden = true; return; }
    const rect = sel.getRangeAt(0).getBoundingClientRect();
    pendingPinText = txt;
    pinFloatEl.style.left = `${Math.max(12, Math.min(window.innerWidth - 110, rect.left))}px`;
    pinFloatEl.style.top = `${Math.max(60, rect.top - 38)}px`;
    pinFloatEl.hidden = false;
  });
  document.addEventListener('mousedown', (e) => { if (e.target !== pinFloatEl) pinFloatEl.hidden = true; });

  window.matchMedia('(max-width: 760px)').addEventListener('change', () => {
    setMobileDrawer(false);
    const ctx = ctxOf();
    if (!ctx) return;
    renderPane(ctx);
    syncChrome();
    syncPaperMarginIndicator(paperEl, state.spans, ctx);
  });
  window.addEventListener('resize', () => {
    const ctx = ctxOf();
    if (ctx && !workspaceWrapEl.hidden) syncPaperMarginBarOnly(paperEl, state.spans, ctx);
  }, { passive: true });
  window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => syncThemeChrome());
  window.addEventListener('keydown', (e) => {
    if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || !state.round) return;
    const target = e.target instanceof HTMLElement ? e.target : null;
    if (target?.isContentEditable || target?.matches('textarea,select,input:not([type="checkbox"]):not([type="radio"])')) return;
    const key = e.key.toLowerCase();
    const modalOpen = Boolean(document.querySelector('dialog[open]'));
    if ((e.key === '?' || (e.key === '/' && e.shiftKey)) && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (!modalOpen) { e.preventDefault(); dlgs.shortcuts.showModal(); return; }
      if (dlgs.shortcuts.open) { e.preventDefault(); dlgs.shortcuts.close(); return; }
    }
    if (modalOpen || document.querySelector(':popover-open, .unit-span.is-editing')) return;
    if (key === 'escape') {
      if (mobileDrawerOpen) { e.preventDefault(); setMobileDrawer(false); syncChrome(); return; }
      if (closeCardMoreDrawer(paperEl)) { e.preventDefault(); return; }
      const drawer = paperEl.querySelector<HTMLElement>('.partial-drawer[data-open="true"]');
      if (drawer) {
        e.preventDefault();
        const cancelBtn = drawer.querySelector<HTMLButtonElement>('.partial-cancel-btn');
        if (cancelBtn && !cancelBtn.hidden) cancelBtn.click();
        else togglePartialDrawer(paperEl, false);
        return;
      }
      if (state.xrayPinned) { e.preventDefault(); state.xrayPinned = false; setXray(false); return; }
      if (state.focusMode) { e.preventDefault(); setFocusMode(false); }
      return;
    }
    const isInteractiveFocus = Boolean(
      target?.matches('input, select, textarea, summary, a')
      || (document.documentElement.dataset.inputModality === 'keyboard' && target?.closest('button')),
    );
    if (e.code === 'Space' && !isInteractiveFocus) {
      e.preventDefault();
      if (!e.repeat) setXray(true);
      return;
    }
    if ((e.metaKey || e.ctrlKey) && key === 'enter' && !e.shiftKey && !e.altKey && !e.repeat &&
        target?.closest('#manuscript-paper, #judge-pane')) {
      const download = byId<HTMLButtonElement>('export-btn');
      if (!download.hidden && !download.disabled) {
        e.preventDefault();
        download.focus();
      }
      return;
    }
    if (!state.cumulativeView && (e.metaKey || e.ctrlKey) && (key === 'z' || key === 'y')) {
      e.preventDefault();
      undoRedo(key === 'y' || e.shiftKey);
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey || (e.repeat && !key.startsWith('arrow'))) return;
    if (key === 'j' || key === 'k') {
      e.preventDefault();
      navigatePending(key === 'j' ? 1 : -1);
      return;
    }
    const enterSentence = key === 'enter' && (target === document.body || target?.matches('.unit-span'));
    const tabToReview = !e.shiftKey && key === 'tab' && target?.matches('.unit-span.is-active');
    if (enterSentence || tabToReview) {
      if (enterSentence && target?.dataset.cid && Number(target.dataset.cid) !== state.activeCid) {
        selectChange(Number(target.dataset.cid), false);
      }
      const card = getActiveVerdictCard(paperEl);
      const drawer = card?.querySelector<HTMLElement>('.partial-drawer');
      if (drawer) {
        e.preventDefault();
        if (enterSentence && drawer.dataset.open === 'true' && drawer.hasAttribute('data-previewing')) {
          drawer.querySelector<HTMLButtonElement>('.partial-confirm-btn')?.click();
        } else {
          togglePartialDrawer(paperEl, true);
          drawer.querySelector<HTMLElement>('.fragment-check')?.focus();
        }
        return;
      }
      if (enterSentence && card) {
        e.preventDefault();
        card.querySelector<HTMLElement>('[data-dock-role="keep"], button:enabled')?.focus();
        return;
      }
    }
    if (!state.cumulativeView && key === 'z') { e.preventDefault(); undoRedo(false); return; }
    if (target?.matches('.unit-span') && ['a', 'r', 'e'].includes(key) && Number(target.dataset.cid) !== state.activeCid) {
      selectChange(Number(target.dataset.cid), false);
    }
    const cid = state.activeCid ?? undefined;
    if ((key === 'r' || key === 'a') && cid !== undefined && !state.cumulativeView) {
      e.preventDefault();
      flashCardKey(paperEl, key === 'r' ? 'keep' : 'adopt');
      decide(cid, key === 'r' ? 'Rejected' : 'Accepted');
      return;
    }
    const isKeepKey = e.key === '-' || e.key === '_';
    const isAdoptKey = e.key === '+' || e.key === '=';
    if ((isKeepKey || isAdoptKey) && cid !== undefined && !state.cumulativeView) {
      e.preventDefault();
      flashCardKey(paperEl, isKeepKey ? 'keep' : 'adopt');
      decide(cid, isKeepKey ? 'Rejected' : 'Accepted');
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      stepChange(e.key === 'ArrowDown' ? 1 : -1);
      return;
    }
    if (key === 't') { e.preventDefault(); setFocusMode(!state.focusMode); }
    else if (key === 'e' && cid !== undefined) {
      const ctx = ctxOf();
      const span = state.spans.get(cid);
      if (ctx && span) {
        e.preventDefault();
        e.stopPropagation();
        flashCardKey(paperEl, 'edit');
        startInlineEdit(span, ctx.tape.changes[cid], ctx, callbacks, 'e');
      }
    }
  });
  window.addEventListener('blur', () => { if (!state.xrayPinned) setXray(false); });
  window.addEventListener('keyup', (e) => { if (e.code === 'Space' && !state.xrayPinned) setXray(false); });
}

function registerServiceWorker(): void {
  if (
    !import.meta.env.PROD
    || !('serviceWorker' in navigator)
    || location.protocol === 'file:'
    || Boolean((window as { __AD_WASM_B64?: string }).__AD_WASM_B64)
  ) return;
  const reg = (): void => {
    void navigator.serviceWorker.register('./sw.js', { scope: './' }).catch(() => {});
  };
  if (document.readyState === 'complete') reg();
  else window.addEventListener('load', reg, { once: true });
}

void (async () => {
  registerServiceWorker();
  const wasmPromise = ensureWasm();
  void loadSamplePair(state.locale);
  const dbPromise = Promise.all([
    db.get<PersonalRulebook>('meta', 'rulebook'),
    db.get<SkillFileHandle>('meta', 'skillHandle'),
    db.all<SavedRound>('rounds'),
  ]);
  applyStaticI18n(state.locale);
  wireControls();
  const demoParam = new URLSearchParams(window.location.search).get('demo');
  const isDemoBoot = demoParam === 'partial' || demoParam === 'sample';
  if (isDemoBoot) {
    scheduleWorkbenchSkeleton(1000);
  } else {
    enterLanding(false);
  }
  const [rb, handle, rounds] = await dbPromise;
  if (handle) state.skillHandleName = handle.name;
  const sampleTitles = new Set([
    '第三章 方法与结果', '第三章 方法與結果', 'Chapter 3: Methods & Results', 'Chapter 3 · Methods & Results',
    '社区图书馆使用与阅读习惯', '社區圖書館使用與閱讀習慣', 'Community Libraries and Reading Habits',
  ]);
  state.lastSaved = (rounds ?? []).filter((r) => !sampleTitles.has(r.title)).sort((a, b) => b.updatedAt - a.updatedAt)[0] ?? null;
  if (rb && (Object.keys(rb.terms).length || rb.rejected_claims.length || (rb.pinned_boundaries?.length ?? 0) || rb.custom_notes.length)) updateRulebook(rb, false);
  if (!isDemoBoot) {
    syncChrome();
    byId('main-content').removeAttribute('aria-busy');
    void wasmPromise;
    return;
  }
  await wasmPromise;
  syncChrome();
  byId('main-content').removeAttribute('aria-busy');
  if (demoParam === 'partial') {
    openPartialDemo();
  } else if (demoParam === 'sample') {
    loadSample(state.locale);
  }
})();
