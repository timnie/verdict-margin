import { filterValidApprovedNotes, finalize } from './versions';
import {
  applySniperResponse, docxPreview, buildSniperBatch, compileRevisionContract, ensureWasm, exportDocx, exportFeedbackMd,
  exportSkillMdFromRulebook, isWasmReady, applyPartialRevert, parseSkillMd, removeBoundary, sha256Bytes,
} from './engine';
import { parseLocale, tr, type TextKey } from './i18n';
import { btn, byId, formatDeltaPill, formatStructuralAlertHead, h, renderStructuralRows, type RenderContext } from './proofsheet';
import { loadSniperConfig, runDirectSniper, saveSniperConfig, SNIPER_PRESETS, type SniperPreset } from './sniper';
import {
  reviewStatus, pendingParts, projectDecision, resolveChangeText, type Delivery,  type ChainParent, type DocExt, type DocMeta, type DocumentTape,
  type Locale, type PendingPolicy, type PersonalRulebook, type SniperApplyResult, type StructuralChange,
} from './types';

export interface IntakePayload {
  origText: string; revText: string; origDocx: Uint8Array | null; revDocx: Uint8Array | null;
  origFileHash?: string; revFileHash?: string;
  title: string; ext: DocExt; chainParent?: ChainParent;
}
type PrefillNextRound = (
  origText: string, origDocx: Uint8Array | null, origFileHash: string | undefined,
  title: string, ext: DocExt, chain: ChainParent,
) => void;
export interface IntakeController {
  mountLanding: () => void;
  resetAndMountLanding: () => void;
  openFresh: () => void;
  syncButton: () => void;
  prefillNextRound: PrefillNextRound;
}

const DOCX_MIME = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
const MD_MIME = 'text/markdown;charset=utf-8';

export function downloadBlob(data: string | Uint8Array, filename: string, mime: string): void {
  const url = URL.createObjectURL(new Blob([typeof data === 'string' ? data : new Uint8Array(data)], { type: mime }));
  Object.assign(h('a'), { href: url, download: filename }).click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function downloadCleanFinal(version: Delivery, meta: DocMeta): void {
  const base = meta.title.replace(/[^\w\u4e00-\u9fff-]+/g, '_') || 'manuscript';
  if (version.word) downloadBlob(version.word, `${base}-clean.docx`, DOCX_MIME);
  else downloadBlob(version.text, `${base}-clean.md`, MD_MIME);
}

export function installDialogAndPopoverFallbacks(): void {
  document.querySelectorAll<HTMLButtonElement>('[data-close-dialog]').forEach((b) => b.addEventListener('click', () => b.closest('dialog')?.close()));
  if (!('closedBy' in HTMLDialogElement.prototype)) {
    const outside = (e: PointerEvent, d: HTMLDialogElement): boolean => {
      const r = d.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    document.querySelectorAll<HTMLDialogElement>('dialog[closedby="any"]').forEach((d) => {
      let pressedOut = false;
      d.addEventListener('pointerdown', (e) => { pressedOut = outside(e, d); });
      d.addEventListener('pointerup', (e) => { if (pressedOut && outside(e, d)) d.close(); pressedOut = false; });
    });
  }
  const menu = byId('tools-menu');
  menu.addEventListener('click', (e) => {
    const item = e.target instanceof Element ? e.target.closest('button.menu-item, a.menu-item') : null;
    if (!item || item.classList.contains('filter-opt')) return;
    if ('hidePopover' in menu && menu.matches(':popover-open')) menu.hidePopover(); else menu.classList.remove(':popover-open');
  }, true);
  if (!Object.hasOwn(HTMLElement.prototype, 'popover')) byId('more-btn').addEventListener('click', () => menu.classList.toggle(':popover-open'));
}

export function confirmAction(opts: { title: string; lead: string; items?: string[]; note?: string; primary?: boolean; confirmLabel: string }): Promise<boolean> {
  const dlg = byId<HTMLDialogElement>('confirm-dialog');
  const listEl = byId('confirm-list');
  const noteEl = byId('confirm-note');
  byId('confirm-title').textContent = opts.title;
  byId('confirm-lead').textContent = opts.lead;
  const items = opts.items ?? [];
  listEl.hidden = items.length === 0;
  listEl.replaceChildren(...items.map((txt) => h('li', undefined, txt)));
  noteEl.hidden = !opts.note;
  noteEl.textContent = opts.note ?? '';
  byId('confirm-ok-btn').className = opts.primary ? 'btn btn-primary' : 'btn btn-danger';
  byId('confirm-ok-btn').textContent = opts.confirmLabel;
  dlg.returnValue = '';
  return new Promise((resolve) => {
    dlg.addEventListener('close', () => {
      const ok = dlg.returnValue === 'confirm';
      dlg.returnValue = '';
      resolve(ok);
    }, { once: true });
    dlg.showModal();
    byId<HTMLButtonElement>('confirm-cancel-btn').focus();
  });
}

function isAiPreamble(para: string): boolean {
  const t = para.trim();
  if (!t || t.length > 100 || t.includes('\n')) return false;
  if (/^(好的|当然|没问题|已收到)?[，,。！!\s]*(以下是|这是为您|已为您|为您|下面[是为])[^。\n]{0,36}(修改|润色|改写|修订|调整|优化|版本|稿件|正文)[：:。！!]*$/.test(t)) return true;
  if (/^(好的|没问题)[，,！!\s]*(修改|润色|改写|修订)后(的)?(版本|正文|稿件|内容)?如下[：:。！!]*$/.test(t)) return true;
  if (/^((Sure|Certainly|Of course)[,!.\s]+)?(Here is|Below is)\s+(the\s+|your\s+)?(revised|edited|updated|polished)\b.{0,50}[:.!]$/.test(t)) return true;
  return false;
}

function isAiTrailingNote(para: string): boolean {
  const t = para.trim();
  return /^(---+\s*\n?)?(#{1,3}\s*|\*\*)?(修改说明|改动说明|主要修改|润色说明|修改要点|修订说明|Summary of changes|Changes made|Notes on changes|Key edits)(\*\*)?[：:\s]*(\n|$)/i.test(t);
}

function detectAiWrapper(raw: string): { cleaned: string; removed: string[] } {
  const paras = raw.trim().split(/\n{2,}/);
  if (paras.length < 2) return { cleaned: raw, removed: [] };
  let start = 0; let end = paras.length;
  if (isAiPreamble(paras[0])) start = 1;
  while (end - start > 1 && isAiTrailingNote(paras[end - 1])) end -= 1;
  const removed = [...paras.slice(0, start), ...paras.slice(end)];
  return removed.length > 0 ? { cleaned: paras.slice(start, end).join('\n\n'), removed } : { cleaned: raw, removed: [] };
}

// Advisory only. Two long openings without a single shared four-character run.
function disjointSamples(a: string, b: string): boolean {
  const sample = (s: string) => s.slice(0, 2048).replace(/\s/g, '').toLowerCase();
  const left = sample(a), right = sample(b);
  if (Math.min(left.length, right.length) < 64) return false;
  for (let i = 4; i <= left.length; i++) if (right.includes(left.slice(i - 4, i))) return false;
  return true;
}

export function wireIntakeDialog(onSubmit: (p: IntakePayload) => void, onPickSample: (loc: Locale) => void): IntakeController {
  const dialog = byId<HTMLDialogElement>('intake-dialog');
  const surface = byId('intake-surface');
  const landingSlot = byId('landing-intake-slot');
  const dialogSlot = byId('intake-dialog-slot');
  const grid = byId('intake-grid');
  const origPane = byId('orig-pane');
  const nextBanner = byId('next-round-banner');
  const nextBannerText = byId('next-round-baseline-text');
  const titleEl = byId('intake-title');
  const revLabelEl = byId('rev-pane-label');
  const sampleRow = byId('intake-sample-row');
  const submitBtn = byId<HTMLButtonElement>('run-audit-btn');
  const areas = { orig: byId<HTMLTextAreaElement>('orig-text'), rev: byId<HTMLTextAreaElement>('rev-text') };
  const errEl = byId('intake-error');
  const stripBox = byId('strip-ai-box');
  const stripPreview = byId('strip-ai-preview');
  const stripBtn = byId<HTMLButtonElement>('strip-ai-wrap-btn');
  const stripUndoBtn = byId<HTMLButtonElement>('strip-ai-undo-btn');
  type Side = 'orig' | 'rev';
  type Source = { name: string; preview: string; title: string; ext: DocExt; bytes: Uint8Array | null; hash?: string };
  const sources: Record<Side, Source | undefined> = { orig: undefined, rev: undefined };
  const loadingFiles: Record<Side, Promise<void> | null> = { orig: null, rev: null };
  const swap = byId<HTMLButtonElement>('swap-files');
  const warning = byId('pair-warning');
  let submitting = false;
  let pendingChain: ChainParent | undefined;
  let beforeStrip: string | null = null;
  let lastRemovedCount = 0;
  const setErr = (msg: string): void => { errEl.textContent = msg; errEl.hidden = !msg; };
  const hasOrig = (): boolean => Boolean(sources.orig?.bytes || areas.orig.value.trim());
  const hasRev = (): boolean => Boolean(sources.rev?.bytes || areas.rev.value.trim());
  const isPasteVis = (inModal = dialog.open): boolean => inModal || surface.dataset.pasteOpen === 'true';
  const landingHintOf = (loc: Locale): string => (loc === 'en' ? '.docx / .md' : loc === 'zh-TW' ? '選擇 .docx / .md' : '选择 .docx / .md');
  const syncDropzoneHints = (inModal: boolean): void => {
    const loc = parseLocale(document.documentElement.lang);
    const hint = inModal ? tr(loc, 'dropHint') : landingHintOf(loc);
    if (!byId('orig-dropzone').dataset.hasFile && !pendingChain) byId('orig-file-name').textContent = hint;
    if (!byId('rev-dropzone').dataset.hasFile) byId('rev-file-name').textContent = hint;
  };
  const syncSubmitBtn = (inModal = dialog.open): void => {
    const loc = parseLocale(document.documentElement.lang);
    if (!inModal) {
      const exhibit = byId('landing-exhibit');
      if (hasOrig() || hasRev() || isPasteVis(inModal)) exhibit.dataset.receded = 'true';
      else delete exhibit.dataset.receded;
    }
    swap.textContent = tr(loc, 'swapRoles');
    swap.hidden = Boolean(pendingChain || !hasOrig() || !hasRev());
    swap.disabled = Boolean(submitting || loadingFiles.orig || loadingFiles.rev || beforeStrip !== null);
    for (const side of ['orig', 'rev'] as const) {
      const source = sources[side];
      const zone = byId(`${side}-dropzone`);
      if (source) {
        zone.dataset.hasFile = 'true';
        byId(`${side}-file-name`).textContent = source.name;
      } else delete zone.dataset.hasFile;
      const preview = byId(`${side}-preview`);
      const body = source?.bytes ? source.preview : areas[side].value;
      preview.textContent = body.trim().slice(0, 96);
      preview.hidden = !preview.textContent || (!source?.bytes && isPasteVis(inModal));
    }
    syncDropzoneHints(inModal);
    const a = sources.orig?.bytes ? sources.orig.preview : areas.orig.value;
    const b = sources.rev?.bytes ? sources.rev.preview : areas.rev.value;
    warning.hidden = true;
    if (a && b) {
      const identical = a === b;
      if (identical || disjointSamples(a, b)) {
        warning.textContent = tr(loc, identical ? 'sameBody' : 'checkPair');
        warning.hidden = false;
      }
    }
    if (submitting) return;
    const paste = isPasteVis(inModal);
    if (pendingChain) {
      surface.dataset.nextStep = hasRev() ? 'ready' : 'rev';
      submitBtn.textContent = hasRev()
        ? tr(loc, 'startNextRoundSubmit', pendingChain.roundNum + 1)
        : tr(loc, paste ? 'ctaPasteRev' : 'ctaChooseRev');
    } else if (!hasOrig()) {
      surface.dataset.nextStep = 'orig';
      submitBtn.textContent = tr(loc, paste ? 'ctaPasteOrig' : 'ctaChooseOrig');
    } else if (!hasRev()) {
      surface.dataset.nextStep = 'rev';
      submitBtn.textContent = tr(loc, paste ? 'ctaPasteRev' : 'ctaChooseRev');
    } else {
      surface.dataset.nextStep = 'ready';
      submitBtn.textContent = tr(loc, 'startAudit');
    }
  };
  const setNextRoundChrome = (chain: ChainParent | undefined, inModal: boolean): void => {
    const loc = parseLocale(document.documentElement.lang);
    const isNext = Boolean(chain);
    origPane.hidden = isNext;
    nextBanner.hidden = !isNext;
    sampleRow.hidden = !inModal || isNext;
    grid.classList.toggle('is-next-round', isNext);
    if (chain) {
      const nextNum = chain.roundNum + 1;
      titleEl.textContent = tr(loc, 'nextRoundIntakeTitle', nextNum);
      revLabelEl.textContent = tr(loc, 'nextRoundRevLabel', nextNum);
      nextBannerText.textContent = tr(loc, 'nextRoundBaselineInfo', chain.roundNum);
    } else {
      titleEl.textContent = tr(loc, 'intakeTitle');
      revLabelEl.textContent = tr(loc, 'revLabel');
    }
    syncSubmitBtn(inModal);
  };
  const clearFields = (): void => {
    setErr(''); beforeStrip = null; lastRemovedCount = 0; pendingChain = undefined;
    sources.orig = sources.rev = undefined;
    loadingFiles.orig = loadingFiles.rev = null;
    areas.orig.value = ''; areas.rev.value = '';
    byId<HTMLInputElement>('orig-file').value = '';
    byId<HTMLInputElement>('rev-file').value = '';
    stripBox.hidden = true;
    syncSubmitBtn();
  };
  byId('unlock-orig-btn').addEventListener('click', () => {
    pendingChain = undefined;
    setNextRoundChrome(undefined, dialog.open);
    areas.orig.focus();
  });
  const refreshStrip = (): void => {
    const loc = parseLocale(document.documentElement.lang);
    const { removed } = detectAiWrapper(areas.rev.value);
    if (removed.length > 0) {
      stripBox.hidden = false;
      stripBtn.hidden = false;
      stripUndoBtn.hidden = beforeStrip === null;
      stripPreview.textContent = tr(loc, 'stripAiPreviewHead', removed.map((r) => `「${r.trim().slice(0, 120)}」`).join('\n'));
      stripBtn.textContent = tr(loc, 'stripAiWrap', removed.length);
    } else if (beforeStrip !== null) {
      stripBox.hidden = false;
      stripBtn.hidden = true;
      stripUndoBtn.hidden = false;
      stripPreview.textContent = tr(loc, 'stripAiDone', lastRemovedCount);
    } else {
      stripBox.hidden = true;
    }
  };
  stripBtn.addEventListener('click', () => {
    const res = detectAiWrapper(areas.rev.value);
    if (res.removed.length === 0) return;
    beforeStrip = areas.rev.value;
    lastRemovedCount = res.removed.length;
    areas.rev.value = res.cleaned;
    refreshStrip();
    syncSubmitBtn();
  });
  stripUndoBtn.addEventListener('click', () => {
    if (beforeStrip === null) return;
    areas.rev.value = beforeStrip;
    beforeStrip = null;
    lastRemovedCount = 0;
    refreshStrip();
    syncSubmitBtn();
  });

  swap.onclick = () => {
    [sources.orig, sources.rev] = [sources.rev, sources.orig];
    [areas.orig.value, areas.rev.value] = [areas.rev.value, areas.orig.value];
    refreshStrip();
    syncSubmitBtn();
  };
  const loadFile = (file: File, side: Side): void => {
    const focusAtPick = document.activeElement;
    const job = Promise.resolve().then(async () => {
      const lower = file.name.toLowerCase();
      const ext = lower.endsWith('.docx') ? '.docx' : lower.endsWith('.md') ? '.md' : '.txt';
      const bytes = ext === '.docx' ? new Uint8Array(await file.arrayBuffer()) : null;
      if (loadingFiles[side] !== job) return;
      if (bytes) await ensureWasm();
      const preview = bytes ? docxPreview(bytes) : await file.text();
      const hash = bytes ? (await sha256Bytes(bytes)) || undefined : undefined;
      if (loadingFiles[side] !== job) return;
      sources[side] = { name: file.name, preview, bytes, hash, title: file.name.replace(/\.[^.]+$/, ''), ext };
      areas[side].value = bytes ? '' : preview;
      if (side === 'rev') { beforeStrip = null; refreshStrip(); }
    }).catch(() => {
      if (loadingFiles[side] !== job) return;
      sources[side] = undefined;
      areas[side].value = '';
      if (side === 'rev') { beforeStrip = null; refreshStrip(); }
      setErr(file.name + ' · ' + tr(parseLocale(document.documentElement.lang), file.name.toLowerCase().endsWith('.docx') ? 'intakeBadDocx' : 'fileReadFailed'));
    }).finally(() => {
      if (loadingFiles[side] !== job) return;
      loadingFiles[side] = null;
      syncSubmitBtn();
      // Only advance from the picker. Never pull focus away from subsequent typing.
      if (hasOrig() && hasRev() && !submitBtn.disabled && warning.hidden && errEl.hidden &&
          document.activeElement === focusAtPick && (focusAtPick === document.body ||
          focusAtPick?.matches('input[type=file], #run-audit-btn'))) {
        submitBtn.focus({preventScroll: true});
      }
    });
    loadingFiles[side] = job;
    syncSubmitBtn();
  };
  const receive = (files: FileList, side: Side): void => {
    if (!files.length || submitting || (pendingChain && side === 'orig')) return;
    if (files.length > (pendingChain ? 1 : 2)) {
      setErr(tr(parseLocale(document.documentElement.lang), 'tooManyFiles'));
      return;
    }
    setErr('');
    if (files.length === 2) { loadFile(files[0], 'orig'); loadFile(files[1], 'rev'); }
    else loadFile(files[0], side);
  };
  byId('landing-shell').addEventListener('drop', (e) => {
    if ((e.target as Element).closest('.dropzone') || !e.dataTransfer?.files.length) return;
    e.preventDefault();
    receive(e.dataTransfer.files, hasOrig() || loadingFiles.orig ? 'rev' : 'orig');
  });
  for (const side of ['orig', 'rev'] as const) {
    const input = byId<HTMLInputElement>(`${side}-file`);
    const zone = byId(`${side}-dropzone`);
    input.addEventListener('change', () => { if (input.files) receive(input.files, side); input.value = ''; });
    zone.addEventListener('dragover', (e) => e.preventDefault());
    zone.addEventListener('drop', (e) => {
      e.preventDefault();
      if (e.dataTransfer) receive(e.dataTransfer.files, side);
    });
    areas[side].addEventListener('input', () => {
      setErr('');
      loadingFiles[side] = null;
      sources[side] = undefined;
      if (side === 'orig') pendingChain = undefined;
      else { beforeStrip = null; refreshStrip(); }
      syncSubmitBtn();
    });
    if (input.files?.length) receive(input.files, side);
  }
  byId('intake-sample-btn').addEventListener('click', () => {
    setErr(''); beforeStrip = null; pendingChain = undefined; dialog.close();
    onPickSample(parseLocale(document.documentElement.lang));
  });
  byId('run-audit-btn').addEventListener('click', () => {
    if (submitting) return;
    const pasteVis = isPasteVis();
    if (!loadingFiles.orig && !loadingFiles.rev) {
      if (!hasOrig()) {
        setErr('');
        if (pasteVis) areas.orig.focus();
        else byId<HTMLInputElement>('orig-file').click();
        return;
      }
      if (!hasRev()) {
        setErr('');
        if (pasteVis) areas.rev.focus();
        else byId<HTMLInputElement>('rev-file').click();
        return;
      }
    }
    void (async () => {
      submitting = true;
      swap.disabled = true;
      const loc = parseLocale(document.documentElement.lang);
      try {
        if (loadingFiles.orig || loadingFiles.rev) await Promise.all([loadingFiles.orig, loadingFiles.rev]);
        if (!hasOrig()) { (isPasteVis() ? areas.orig : byId('orig-file')).focus(); return; }
        if (!hasRev()) { (isPasteVis() ? areas.rev : byId('rev-file')).focus(); return; }
        setErr('');
        if (!isWasmReady()) {
          submitBtn.disabled = true;
          submitBtn.textContent = tr(loc, 'loadingEngine');
          await ensureWasm();
        }
        const chainParent = pendingChain;
        onSubmit({
          origText: areas.orig.value, revText: areas.rev.value, origDocx: sources.orig?.bytes ?? null, revDocx: sources.rev?.bytes ?? null,
          origFileHash: sources.orig?.hash, revFileHash: sources.rev?.hash,
          ext: sources.orig?.ext ?? '.txt',
          title: sources.orig?.title || areas.orig.value.trim().split('\n')[0]?.slice(0, 28) || 'Manuscript', chainParent,
        });
        pendingChain = undefined;
        beforeStrip = null;
        setNextRoundChrome(undefined, false);
        if (dialog.open) dialog.close();
      } catch (e) {
        const m = String(e).toLowerCase();
        setErr(m.includes('docx') || m.includes('zip') || m.includes('xml') ? tr(loc, 'intakeBadDocx') : String(e));
      } finally {
        submitting = false;
        submitBtn.disabled = false;
        syncSubmitBtn();
      }
    })();
  });
  syncSubmitBtn();
  return {
    mountLanding: () => {
      if (dialog.open) dialog.close();
      if (surface.parentElement !== landingSlot) landingSlot.appendChild(surface);
      setNextRoundChrome(undefined, false);
    },
    resetAndMountLanding: () => {
      if (dialog.open) dialog.close();
      clearFields();
      if (surface.parentElement !== landingSlot) landingSlot.appendChild(surface);
      setNextRoundChrome(undefined, false);
    },
    openFresh: () => {
      setErr(''); beforeStrip = null;
      if (pendingChain) {
        pendingChain = undefined;
        sources.orig = undefined;
        areas.orig.value = '';
        byId('orig-file-name').textContent = tr(parseLocale(document.documentElement.lang), 'dropHint');
      }
      if (surface.parentElement !== dialogSlot) dialogSlot.appendChild(surface);
      setNextRoundChrome(undefined, true);
      dialog.showModal();
    },
    syncButton: syncSubmitBtn,
    prefillNextRound: (origText, origDocx, origFileHash, nextTitle, nextExt, chain) => {
      clearFields();
      setErr(''); beforeStrip = null;
      loadingFiles.orig = loadingFiles.rev = null;
      sources.orig = { name: `${nextTitle}${nextExt} (R${chain.roundNum})`, bytes: origDocx, hash: origFileHash, preview: origText, title: nextTitle, ext: nextExt };
      sources.rev = undefined;
      pendingChain = chain;
      areas.orig.value = origText; areas.rev.value = '';
      stripBox.hidden = true;
      if (surface.parentElement !== dialogSlot) dialogSlot.appendChild(surface);
      setNextRoundChrome(chain, true);
      dialog.showModal();
      areas.rev.focus();
    },
  };
}

function bindCopy(
  target: HTMLButtonElement, payload: () => string, label: string, locale: Locale,
  onCopied?: () => void, isCurrent: () => boolean = () => true,
): void {
  const dialog = target.closest('dialog')!;
  let fallback: HTMLLabelElement | undefined;
  let timer: number | undefined;
  const reset = (): void => {
    clearTimeout(timer);
    target.textContent = label;
    target.classList.remove('is-copied');
    target.disabled = false;
    fallback?.remove();
    fallback = undefined;
  };
  const copy = async (): Promise<void> => {
    const current = () => target.onclick === copy && dialog.open && isCurrent();
    if (!current() || target.disabled) return;
    const text = payload();
    reset();
    target.disabled = true;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      if (!current()) return;
      target.disabled = false;
      fallback = h('label', 'copy-fallback', tr(locale, 'copyFailed'));
      const field = h('textarea', 'text-input');
      field.readOnly = true;
      field.value = text;
      fallback.append(field);
      target.after(fallback);
      field.focus();
      field.select();
      return;
    }
    if (!current()) return;
    target.disabled = false;
    target.textContent = tr(locale, 'copiedMark');
    target.classList.add('is-copied');
    onCopied?.();
    timer = window.setTimeout(() => { if (target.onclick === copy) reset(); }, 1400);
  };
  if (target.nextElementSibling?.matches('.copy-fallback')) target.nextElementSibling.remove();
  reset();
  target.onclick = copy;
  dialog.addEventListener('close', () => {
    if (target.onclick === copy && !dialog.open) { target.onclick = null; reset(); }
  }, { once: true });
}

export function renderExportDialog(
  ctx: RenderContext, meta: DocMeta, rb: PersonalRulebook, approvedNotes: Record<string, string>,
  onAdoptWording: (cid: number) => void, onConfirmAiFolded: (cids: number[]) => void,
  onToggleNote: (sc: StructuralChange, checked: boolean) => void, onNextRound: () => void, onDelivery: (version: Delivery) => void,
  canExport: () => boolean = () => true,
): void {
  const { tape, view, decisions, notes, locale } = ctx;
  let kept = 0; let adopted = 0; let edited = 0; let partial = 0; let systemCount = 0;
  const pendingAiIds: number[] = [];
  const t3: typeof tape.changes = [];
  let pendingRiskCount = 0, pendingTotalCount = 0, partialOpen = 0, fragments = 0;
  for (const c of tape.changes) {
    switch (reviewStatus(c, decisions[c.id])) {
      case 'Rejected': kept++; break;
      case 'Accepted': adopted++; break;
      case 'Edited': edited++; break;
      case 'PartialRevert': {
        const remaining = pendingParts(decisions[c.id], c);
        if (remaining) { pendingRiskCount++; pendingTotalCount++; partialOpen++; fragments += remaining; }
        else partial++;
        break;
      }
      case 'automatic': systemCount++; break;
      case 'wording': t3.push(c); pendingTotalCount++; break;
      case 'review':
        pendingRiskCount++;
        pendingTotalCount++;
        if (c.signals.sniper_folded) pendingAiIds.push(c.id);
        break;
    }
  }
  const rows: HTMLElement[] = [
    h('p', 'checkout-lead',
      pendingRiskCount > 0
        ? (pendingAiIds.length > 0
          ? tr(locale, 'checkoutRiskPendingWithAi', pendingRiskCount, pendingAiIds.length)
          : tr(locale, 'checkoutRiskPendingLead', pendingRiskCount))
        : tr(locale, 'checkoutAllClear')),
  ];
  const metaParts: string[] = [];
  if (partialOpen) metaParts.push(tr(locale, 'partialRemaining', partialOpen, fragments));
  const decided = kept + adopted + edited + partial;
  if (decided > 0) {
    const breakdown: string[] = [];
    if (kept > 0) breakdown.push(tr(locale, 'checkoutKeptPart', kept));
    if (adopted > 0) breakdown.push(tr(locale, 'checkoutAdoptedPart', adopted));
    if (partial > 0) breakdown.push(tr(locale, 'checkoutPartial', partial));
    if (edited > 0) breakdown.push(tr(locale, 'checkoutEditedPart', edited));
    metaParts.push(tr(locale, 'checkoutDecidedSummary', decided, breakdown.join(locale === 'en' ? ', ' : '、')));
  }

  if (systemCount > 0) metaParts.push(tr(locale, 'checkoutSystem', systemCount));
  if (metaParts.length > 0) rows.push(h('p', 'checkout-meta', metaParts.join('；')));
  if (pendingAiIds.length > 0) rows.push(btn('btn btn-subtle', tr(locale, 'confirmAiFolded', pendingAiIds.length), () => onConfirmAiFolded(pendingAiIds)));
  byId('checkout-summary').replaceChildren(...rows);
  const pendingWrap = byId('export-pending-wrap');
  const pendingCheck = byId<HTMLInputElement>('export-include-pending');
  pendingWrap.hidden = pendingTotalCount === 0;
  if (pendingTotalCount > 0) {
    byId('export-include-pending-label').textContent = pendingRiskCount > 0 && t3.length > 0
      ? tr(locale, 'checkoutIncludePendingMixed', pendingRiskCount, t3.length)
      : pendingRiskCount > 0
        ? tr(locale, 'checkoutIncludePendingRisks', pendingRiskCount)
        : tr(locale, 'checkoutIncludePendingWording', t3.length);
  }
  if (pendingTotalCount === 0) pendingCheck.checked = false;
  const policy = (): PendingPolicy => pendingTotalCount && pendingCheck.checked ? 'revised' : 'safe';
  const preview = h('div', 'checkout-preview');
  const previewLabel = h('summary', 'sweep-summary');
  const inspect = h('details', 'sheet-disclosure', previewLabel, preview);
  if (pendingTotalCount) byId('checkout-summary').append(inspect);
  const fillPreview = (): void => {
    if (!inspect.open || preview.childElementCount) return;
    for (const c of tape.changes) {
      const d = decisions[c.id];
      if (!pendingParts(d,c)) continue;
      const result = resolveChangeText(c, view.orig(c.orig), view.rev(c.rev), projectDecision(d, policy()), applyPartialRevert);
      preview.append(h('p', 'group-occ-text', result || '∅'));
    }
  };
  inspect.ontoggle = fillPreview;
  const refreshPreview = (): void => {
    preview.replaceChildren();
    previewLabel.textContent = tr(locale, policy() === 'revised' ? 'releasePreview' : 'retainedPreview');
    inspect.open = policy() === 'revised';
    fillPreview();
  };
  pendingCheck.onchange = refreshPreview;
  refreshPreview();

  const structs = tape.structural_changes ?? [];
  const validApprovedNotes = filterValidApprovedNotes(tape, approvedNotes);
  const structDetails = byId<HTMLDetailsElement>('struct-export-details');
  structDetails.hidden = structs.length === 0;
  if (structs.length > 0) {
    byId('struct-export-summary').textContent = formatStructuralAlertHead(structs, locale);
    byId('struct-export-list').replaceChildren(...renderStructuralRows(structs, validApprovedNotes, locale, onToggleNote));
  }

  byId<HTMLDetailsElement>('tier3-sweep-details').hidden = t3.length === 0;
  byId('tier3-sweep-summary').textContent = tr(locale, 'sweepSummary', t3.length);
  byId('sweep-adopt').textContent = tr(locale, 'wordingAdopt', t3.length);
  byId('tier3-sweep-list').replaceChildren(...t3.map((c) => {
    const concise = c.signals.deltas.length > 0
      ? c.signals.deltas.map(formatDeltaPill).join(locale === 'en' ? '; ' : '；')
      : `${view.orig(c.orig)} → ${view.rev(c.rev)}`;
    return h('div', 'sweep-item',
      h('span', 'sweep-item-text', concise),
      btn('btn btn-subtle', tr(locale, 'adoptShort'), () => onAdoptWording(c.id)));
  }));
  const base = meta.title.replace(/[^\w\u4e00-\u9fff-]+/g, '_') || 'manuscript';
  const orig = meta.origDocxBytes;
  const hasDocx = Boolean(orig);
  byId<HTMLButtonElement>('dl-clean-docx').hidden = !hasDocx;
  byId<HTMLButtonElement>('dl-clean-text').hidden = hasDocx;
  byId<HTMLButtonElement>('dl-tracked-docx').hidden = !hasDocx;
  byId<HTMLButtonElement>('dl-clean-md-secondary').hidden = !hasDocx;
  for (const id of ['dl-clean-docx', 'dl-clean-text', 'dl-clean-md-secondary', 'dl-tracked-docx']) {
    byId(id).onclick = () => {
      if (!canExport()) return;
      const version = finalize(tape, decisions, orig, policy(), validApprovedNotes, ctx.round, rb);
      if (id === 'dl-tracked-docx' && orig) {
        downloadBlob(exportDocx(orig, tape, version.decisions, true, version.policy, version.notes), `${base}-tracked.docx`, DOCX_MIME);
      } else if (id === 'dl-clean-md-secondary') {
        downloadBlob(version.text, `${base}-clean.md`, MD_MIME);
      } else downloadCleanFinal(version, meta);
      pendingCheck.checked = false;
      refreshPreview();
      onDelivery(version);
    };
  }
  byId('dl-feedback-md').onclick = () => { if (canExport()) downloadBlob(exportFeedbackMd(tape, decisions, notes, locale), `${base}-feedback.md`, MD_MIME); };
  byId('dl-skill-md').onclick = () => { if (canExport()) downloadBlob(exportSkillMdFromRulebook(rb, locale), 'SKILL.md', MD_MIME); };
  const expContract = byId<HTMLButtonElement>('export-contract-btn');
  const pinnedCount = (rb.pinned_boundaries ?? []).length;
  const expLabel = pinnedCount > 0 ? tr(locale, 'exportContractBtn', pinnedCount) : tr(locale, 'copyContractBtn');
  bindCopy(expContract, () => compileRevisionContract(rb, locale), expLabel, locale);
  const nextRoundBtn = byId<HTMLButtonElement>('next-round-btn');
  nextRoundBtn.hidden = Boolean(meta.isBuiltInSample);
  nextRoundBtn.onclick = onNextRound;
  byId('more-exports-summary').textContent = tr(locale, nextRoundBtn.hidden ? 'moreExportsOnlySummary' : 'moreExportsSummary');
}

export function renderRulebookDialog(
  rb: PersonalRulebook, locale: Locale, boundName: string | null,
  cb: { onChange: (next: PersonalRulebook) => void; onBind: () => void; onRecord: () => void; hasRound?: boolean },
): void {
  const section = (headKey: TextKey, rows: Array<[string, () => void, string?]>): HTMLElement | null =>
    rows.length === 0 ? null : h('div', 'rule-section', h('p', 'rule-head', tr(locale, headKey)),
      ...rows.map(([label, onDel, meta]) => h('div', 'rule-row', h('span', 'sweep-item-text', label),
        meta ? h('div', 'btn-group', h('span', 'rule-meta', meta), btn('btn btn-ghost', '×', onDel)) : btn('btn btn-ghost', '×', onDel))));
  const sections = [
    section('ruleBoundariesHead', (rb.pinned_boundaries ?? []).map((b) => [`[${b.id}] ${b.text}`, () => cb.onChange(removeBoundary(rb, b.id))])),
    section('ruleTermsHead', Object.entries(rb.terms).sort((a, b) => b[1].reject_count - a[1].reject_count).map(([term, st]) => [
      `${term}（${tr(locale, st.kind)}）`,
      () => { const terms = { ...rb.terms }; delete terms[term]; cb.onChange({ ...rb, terms }); },
      `${tr(locale, 'ruleStats', st.reject_count, st.accept_count)}${st.reject_count >= 2 && st.reject_count > st.accept_count ? `（${tr(locale, 'activeMark')}）` : ''}`,
    ])),
    section('ruleClaimsHead', rb.rejected_claims.map((cl, idx) => [
      `${cl.orig || '∅'} → ${cl.rev || '∅'}`,
      () => cb.onChange({ ...rb, rejected_claims: rb.rejected_claims.filter((_, i) => i !== idx) }),
      cl.count && cl.count > 1 ? `×${cl.count}` : undefined,
    ])),
    section('ruleNotesHead', rb.custom_notes.map((note, idx) => [
      note, () => cb.onChange({ ...rb, custom_notes: rb.custom_notes.filter((_, i) => i !== idx) }),
    ])),
  ].filter((s): s is HTMLElement => s !== null);
  byId('rulebook-body').replaceChildren(...(sections.length > 0 ? sections : [h('p', 'empty-state', tr(locale, 'emptyRules'))]));

  const bindBtn = byId<HTMLButtonElement>('bind-skill-btn');
  bindBtn.hidden = typeof window.showSaveFilePicker !== 'function';
  bindBtn.textContent = boundName ? tr(locale, 'boundSkill', boundName) : tr(locale, 'bindSkillBtn');
  bindBtn.onclick = cb.onBind;
  const fileIn = byId<HTMLInputElement>('import-skill-file');
  byId('import-skill-btn').onclick = () => fileIn.click();
  fileIn.onchange = async () => { const f = fileIn.files?.[0]; fileIn.value = ''; if (f) try { cb.onChange(parseSkillMd(await f.text())); } catch { return; } };
  const contractBtn = byId<HTMLButtonElement>('rb-contract-btn');
  bindCopy(contractBtn, () => compileRevisionContract(rb, locale), tr(locale, 'copyContractBtn'), locale);
  const recordBtn = byId<HTMLButtonElement>('rb-record-btn');
  recordBtn.hidden = !cb.hasRound;
  recordBtn.onclick = cb.onRecord;
  const fmtSel = byId<HTMLSelectElement>('rb-export-format');
  const dlBtn = byId<HTMLButtonElement>('rb-dl-skill-btn');
  const fileNameOf = (fmt: string): string => (fmt === 'claude' ? 'CLAUDE.md' : fmt === 'cursor' ? '.cursorrules' : 'SKILL.md');
  const syncDlLabel = (): void => { dlBtn.textContent = tr(locale, 'dlRuleFormat', fileNameOf(fmtSel.value)); };
  syncDlLabel();
  fmtSel.onchange = syncDlLabel;
  dlBtn.onclick = () => {
    const fmt = fmtSel.value;
    if (fmt === 'claude') {
      const body = `# CLAUDE.md: Editorial Guardrails\n\n${compileRevisionContract(rb, locale)}\n\n${exportSkillMdFromRulebook(rb, locale)}`;
      downloadBlob(body, 'CLAUDE.md', MD_MIME);
    } else if (fmt === 'cursor') {
      downloadBlob(compileRevisionContract(rb, locale), '.cursorrules', 'text/plain;charset=utf-8');
    } else {
      downloadBlob(exportSkillMdFromRulebook(rb, locale), 'SKILL.md', MD_MIME);
    }
  };
}

export function renderSniperDialog(
  tape: DocumentTape, rb: PersonalRulebook, locale: Locale,
  isCurrent: () => boolean, onRegisterCancel: (fn: () => void) => void,
  onApply: (res: SniperApplyResult, summary: string) => void,
): void {
  const batch = buildSniperBatch(tape, rb, locale);
  const copyBtn = byId<HTMLButtonElement>('sniper-copy-btn');
  const applyBtn = byId<HTMLButtonElement>('sniper-apply-btn');
  const sniffBtn = byId<HTMLButtonElement>('sniper-sniff-btn');
  const cancelBtn = byId<HTMLButtonElement>('sniper-cancel-btn');
  const footEl = byId('sniper-foot');
  const replyArea = byId<HTMLTextAreaElement>('sniper-reply-text');
  const statusEl = byId('sniper-status');
  const targetSummaryEl = byId('sniper-target-summary');
  const presetEl = byId<HTMLSelectElement>('sniper-preset');
  const urlEl = byId<HTMLInputElement>('sniper-endpoint');
  const modelEl = byId<HTMLInputElement>('sniper-model');
  const keyEl = byId<HTMLInputElement>('sniper-key');
  const runBtn = byId<HTMLButtonElement>('sniper-run-btn');
  const copyLabel = tr(locale, 'sniperCopyBatch');
  const copyPayload = batch.prompt;
  const scopeParts = [tr(locale, 'sniperScopeItems', batch.items.length)];
  if (batch.boundaries.length > 0) scopeParts.push(tr(locale, 'sniperScopeBoundaries', batch.boundaries.length));
  const rejectedClaims = rb.rejected_claims.slice(-10).reverse();
  if (rejectedClaims.length > 0) scopeParts.push(tr(locale, 'sniperScopeRejected', rejectedClaims.length));
  byId('sniper-scope-line').textContent = tr(locale, 'sniperScopeLine', scopeParts.join(locale === 'en' ? ', ' : '、'));
  const carryList = byId('sniper-carry-list');
  const carryItems: HTMLLIElement[] = [];
  const addCarryRow = (tag: string, text: string): void => {
    const li = document.createElement('li');
    const tagEl = document.createElement('span');
    tagEl.className = 'sniper-carry-tag';
    tagEl.textContent = tag;
    const txtEl = document.createElement('span');
    txtEl.className = 'sniper-carry-text';
    txtEl.textContent = text;
    li.append(tagEl, txtEl);
    carryItems.push(li);
  };
  for (const it of batch.items) addCarryRow(`#${it.change_id}`, `${it.orig} → ${it.rev}`);
  for (const b of batch.boundaries) addCarryRow(tr(locale, 'ruleBoundariesHead'), b.replace(/^\[[^\]]+\]\s*/, ''));
  for (const cl of rejectedClaims) addCarryRow(tr(locale, 'ruleClaimsHead'), `${cl.orig} → ${cl.rev}`);
  carryList.replaceChildren(...carryItems);
  byId('sniper-preview-summary').textContent = tr(locale, 'sniperPreview');
  byId('sniper-preview-body').textContent = copyPayload;
  byId<HTMLDetailsElement>('sniper-preview-details').open = false;
  byId<HTMLDetailsElement>('sniper-advanced-details').open = false;
  Object.assign(replyArea, { placeholder: tr(locale, 'sniperReplyPlaceholder'), value: '' });
  keyEl.placeholder = tr(locale, 'sniperKeyPlaceholder');
  const cfg = loadSniperConfig();
  const syncApplyStyle = (): void => {
    const hasReply = Boolean(replyArea.value.trim());
    copyBtn.className = hasReply ? 'btn btn-subtle sniper-copy-btn' : 'btn btn-primary sniper-copy-btn';
    applyBtn.className = hasReply ? 'btn btn-primary' : 'btn btn-subtle';
    applyBtn.disabled = !hasReply;
  };
  replyArea.oninput = syncApplyStyle;
  syncApplyStyle();
  const setStatus = (msg: string, showCancel = false): void => {
    statusEl.textContent = msg;
    cancelBtn.hidden = !showCancel;
    footEl.hidden = !msg && !showCancel;
  };
  setStatus('', false);
  sniffBtn.hidden = true;
  runBtn.disabled = false;

  presetEl.value = cfg.preset; urlEl.value = cfg.endpoint; modelEl.value = cfg.model; keyEl.value = cfg.apiKey;
  const syncTargetSummary = (): void => {
    const rawUrl = urlEl.value.trim();
    const model = modelEl.value.trim() || '—';
    try {
      const parsed = new URL(rawUrl);
      const host = parsed.host || parsed.hostname;
      const isLocal = parsed.hostname === '127.0.0.1' || parsed.hostname === 'localhost' || parsed.hostname === '::1';
      targetSummaryEl.textContent = tr(locale, isLocal ? 'sniperTargetLocal' : 'sniperTargetRemote', host, model);
      targetSummaryEl.dataset.local = String(isLocal);
      runBtn.textContent = isLocal ? tr(locale, 'sniperRunLocal') : tr(locale, 'sniperRunToHost', host);
    } catch {
      targetSummaryEl.textContent = tr(locale, 'sniperTargetUnset');
      delete targetSummaryEl.dataset.local;
      runBtn.textContent = tr(locale, 'sniperRunBtn');
    }
  };
  syncTargetSummary();
  presetEl.onchange = () => {
    const p = presetEl.value as SniperPreset;
    if (p !== 'custom') { urlEl.value = SNIPER_PRESETS[p].endpoint; modelEl.value = SNIPER_PRESETS[p].model; }
    syncTargetSummary();
  };
  urlEl.oninput = syncTargetSummary;
  modelEl.oninput = syncTargetSummary;
  let waitingCopy = false;
  let sniffedRaw = '';
  let activeAbort: AbortController | null = null;
  const cleanup = (): void => {
    waitingCopy = false;
    sniffedRaw = '';
    if (activeAbort) { activeAbort.abort(); activeAbort = null; }
    window.onfocus = null;
    cancelBtn.hidden = true;
    footEl.hidden = !statusEl.textContent;
    runBtn.disabled = false;
  };
  onRegisterCancel(cleanup);
  const applyRaw = (raw: string): void => {
    if (!isCurrent()) return;
    try {
      const res = applySniperResponse(tape, rb, raw);
      if (!isCurrent()) return;
      const oob = res.rejected_out_of_batch ?? 0;
      const base = tr(locale, 'sniperDone', res.folded_count, res.flagged_count, res.unverified_quotes);
      const summary = oob > 0 ? `${base} ${tr(locale, 'sniperOutOfBatch', oob)}` : base;
      if (res.folded_count === 0 && res.flagged_count === 0 && oob > 0) {
        setStatus(tr(locale, 'sniperOutOfBatch', oob));
        return;
      }
      cleanup();
      onApply(res, summary);
    } catch (e) {
      if (!isCurrent()) return;
      const msg = String(e);
      setStatus(msg.includes('SNIPER_BATCH_MISMATCH')
        ? tr(locale, 'sniperBatchMismatch')
        : msg.includes('SNIPER_BATCH_MISSING')
          ? tr(locale, 'sniperBatchMissing')
          : msg.includes('UNPARSABLE_SNIPER_REPLY') ? tr(locale, 'sniperParseError') : msg);
    }
  };
  const checkClipboard = async (): Promise<void> => {
    const dlg = byId<HTMLDialogElement>('sniper-dialog');
    if (!waitingCopy || !dlg.open || !isCurrent()) return;
    try {
      const text = (await navigator.clipboard.readText()).trim();
      if (!waitingCopy || !isCurrent() || !dlg.open) return;
      if (text && text !== copyPayload.trim() && (/#\d+\s*[|｜]/.test(text) || text.includes('"change_id"'))) {
        sniffedRaw = text; sniffBtn.hidden = false;
      }
    } catch {}
  };
  window.onfocus = () => { void checkClipboard(); };
  sniffBtn.onclick = () => { if (sniffedRaw) applyRaw(sniffedRaw); };
  bindCopy(copyBtn, () => {
    waitingCopy = false;
    sniffedRaw = '';
    sniffBtn.hidden = true;
    return copyPayload;
  }, copyLabel, locale, () => { waitingCopy = true; }, isCurrent);
  applyBtn.onclick = () => { if (replyArea.value.trim()) applyRaw(replyArea.value); };
  cancelBtn.onclick = () => { cleanup(); setStatus(tr(locale, 'sniperCanceled')); };
  runBtn.onclick = async () => {
    const nextCfg = { preset: presetEl.value as SniperPreset, endpoint: urlEl.value.trim(), model: modelEl.value.trim(), apiKey: keyEl.value };
    saveSniperConfig(nextCfg);
    activeAbort?.abort();
    const ctl = new AbortController();
    activeAbort = ctl;
    runBtn.disabled = true; setStatus(`${nextCfg.model}…`, true);
    try {
      const reply = await runDirectSniper(nextCfg, batch.prompt, ctl.signal);
      if (ctl.signal.aborted || !isCurrent()) return;
      applyRaw(reply);
    } catch (e) {
      if (ctl.signal.aborted || !isCurrent()) return;
      const msg = String(e);
      setStatus(/HTTP (401|403)\b/.test(msg)
        ? tr(locale, 'sniperErrAuth')
        : /\bHTTP 429\b/.test(msg) ? tr(locale, 'sniperErr429') : tr(locale, 'sniperErrNet'));
    } finally {
      if (activeAbort === ctl) { activeAbort = null; runBtn.disabled = false; cancelBtn.hidden = true; footEl.hidden = !statusEl.textContent; }
    }
  };
}
