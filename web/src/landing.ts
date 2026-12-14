import type { Locale } from './types';

interface DeskSliceCopy {
  heading: string;
  lead: string;
  before: string;
  mid: string;
  midLong: string;
  midTail: string;
  after: string;
  tail: string;
  end: string;
  d0Orig: string;
  d0Rev: string;
  d1Orig: string;
  d1Rev: string;
  flipToRev: (rev: string) => string;
  flipToOrig: (orig: string) => string;
  tabAria: (idx: number, label: string) => string;
  markAria: (orig: string, rev: string, adopted: boolean) => string;
  placeholders: [string, string];
  origSlot: string;
  revSlot: string;
  dropAction: string;
}

const SLICE: Record<Locale, DeskSliceCopy> = {
  'zh-CN': {
    heading: '第三章 方法与结果',
    lead: '2024年秋季在华东三省六所县域中学开展的追踪调查显示，在剔除缺勤超过四周以及转学的样本后，最终纳入回归分析的有效学生共412名，其中参与晚自习阅读陪伴计划的',
    before: '实验组结业达标率为',
    mid: '，对照组为61.0%；然而受限于',
    midLong: '学校自主报名与',
    midTail: '非随机分组设计，现有观测数据',
    after: '该计划直接导致成绩提升',
    tail: '，这一方法论边界应在讨论章节完整保留，以便后续评审专家核查样本偏差与外推范围，避免过度解读单学期结果',
    end: '。',
    d0Orig: '68.4%',
    d0Rev: '74.2%',
    d1Orig: '尚不足以推断',
    d1Rev: '足以证明',
    flipToRev: (rev) => `改用「${rev}」`,
    flipToOrig: (orig) => `改回「${orig}」`,
    tabAria: (n, label) => `查看第 ${n} 处：${label}`,
    markAria: (orig, rev, adopted) => (adopted
      ? `已采纳「${rev}」（原稿「${orig}」），点击改回原文`
      : `已保留原稿「${orig}」（未采纳「${rev}」），点击改用修改`),
    placeholders: ['粘贴原稿文字…', '粘贴 AI 改稿文字…'],
    origSlot: '原稿',
    revSlot: 'AI 改稿',
    dropAction: '选择 .docx / .md',
  },
  'zh-TW': {
    heading: '第三章 方法與結果',
    lead: '2024年秋季在華東三省六所縣域中學開展的追蹤調查顯示，在剔除缺勤超過四週以及轉學的樣本後，最終納入回歸分析的有效學生共412名，其中參與晚自習閱讀陪伴計畫的',
    before: '實驗組結業達標率為',
    mid: '，對照組為61.0%；然而受限於',
    midLong: '學校自主報名與',
    midTail: '非隨機分組設計，現有觀測資料',
    after: '該計畫直接導致成績提升',
    tail: '，這一方法論邊界應在討論章節完整保留，以便後續評審專家核查樣本偏差與外推範圍，避免過度解讀單學期結果',
    end: '。',
    d0Orig: '68.4%',
    d0Rev: '74.2%',
    d1Orig: '尚不足以推斷',
    d1Rev: '足以證明',
    flipToRev: (rev) => `改用「${rev}」`,
    flipToOrig: (orig) => `改回「${orig}」`,
    tabAria: (n, label) => `檢視第 ${n} 處：${label}`,
    markAria: (orig, rev, adopted) => (adopted
      ? `已採納「${rev}」（原稿「${orig}」），點擊改回原文`
      : `已保留原稿「${orig}」（未採納「${rev}」），點擊改用修改`),
    placeholders: ['貼上原稿文字…', '貼上 AI 改稿文字…'],
    origSlot: '原稿',
    revSlot: 'AI 改稿',
    dropAction: '選擇 .docx / .md',
  },
  en: {
    heading: 'Chapter 3 · Methods & Results',
    lead: 'After excluding transfers and four-week absences across six county schools (n = 412), ',
    before: 'the reading cohort reached a ',
    mid: ' pass rate versus 61.0% in control; given ',
    midLong: 'voluntary enrollment and ',
    midTail: 'non-random assignment, observations ',
    after: ' that the program directly caused the gain',
    tail: ', a boundary that must remain intact in the discussion section to prevent over-extrapolation',
    end: '.',
    d0Orig: '68.4%',
    d0Rev: '74.2%',
    d1Orig: 'do not establish',
    d1Rev: 'conclusively prove',
    flipToRev: (rev) => `Use “${rev}”`,
    flipToOrig: (orig) => `Keep “${orig}”`,
    tabAria: (n, label) => `Inspect change ${n}: ${label}`,
    markAria: (orig, rev, adopted) => (adopted
      ? `Adopted "${rev}" over "${orig}". Activate to restore original.`
      : `Kept original "${orig}" over "${rev}". Activate to use AI edit.`),
    placeholders: ['Paste original text…', 'Paste AI-revised text…'],
    origSlot: 'Original',
    revSlot: 'AI draft',
    dropAction: '.docx / .md',
  },
};

export interface LandingController {
  syncLocale: (locale: Locale) => void;
  openPaste: (focusOrig?: boolean) => void;
  resetState: () => void;
}

export function initLanding(
  initialLocale: Locale,
  actions: { onOpenPartialDemo: (adopted: [boolean, boolean]) => void; onPasteToggle?: () => void },
): LandingController {
  let locale: Locale = initialLocale;
  const adopted: [boolean, boolean] = [true, false];
  let activeIdx: 0 | 1 = 0;
  let userInteracted = false;
  let introTimer: number | undefined;

  const landingEl = document.getElementById('landing-shell');
  const exhibitEl = document.getElementById('landing-exhibit');
  const manuscriptEl = document.getElementById('stage-manuscript');
  const spotlightEl = document.getElementById('desk-spotlight');
  const verdictBarEl = document.getElementById('focus-verdict-bar');
  const span0 = document.getElementById('spec-span-0') as HTMLButtonElement | null;
  const span1 = document.getElementById('spec-span-1') as HTMLButtonElement | null;
  const tab0 = document.getElementById('spec-tab-0') as HTMLButtonElement | null;
  const tab1 = document.getElementById('spec-tab-1') as HTMLButtonElement | null;
  const pairEl = document.getElementById('verdict-pair');
  const toggleBtn = document.getElementById('spec-toggle-btn') as HTMLButtonElement | null;
  const surfaceEl = document.getElementById('intake-surface');
  const pasteBtn = document.getElementById('paste-toggle-btn') as HTMLButtonElement | null;
  const origText = document.getElementById('orig-text') as HTMLTextAreaElement | null;
  const revText = document.getElementById('rev-text') as HTMLTextAreaElement | null;
  const origZone = document.getElementById('orig-dropzone');
  const revZone = document.getElementById('rev-dropzone');

  const isTouchViewport = (): boolean =>
    Boolean(window.matchMedia?.('(pointer: coarse), (max-width: 760px)').matches);

  const setText = (id: string, txt: string): void => {
    const el = document.getElementById(id);
    if (el) el.textContent = txt;
  };

  const setPasteOpen = (open: boolean, focusOrig = false): void => {
    if (!surfaceEl || !pasteBtn) return;
    if (open) surfaceEl.dataset.pasteOpen = 'true';
    else delete surfaceEl.dataset.pasteOpen;
    pasteBtn.setAttribute('aria-expanded', String(open));
    actions.onPasteToggle?.();
    if (open && focusOrig) origText?.focus();
  };

  const toneOf = (idx: 0 | 1): string => (adopted[idx] ? (idx === 1 ? 'risk-adopted' : 'adopted') : 'kept');

  const renderVerdictBar = (animate = false): void => {
    const c = SLICE[locale];
    const isRisk = activeIdx === 1;
    const orig = isRisk ? c.d1Orig : c.d0Orig;
    const rev = isRisk ? c.d1Rev : c.d0Rev;
    const on = adopted[activeIdx];
    const tone = toneOf(activeIdx);

    if (tab0) {
      tab0.setAttribute('aria-selected', String(activeIdx === 0));
      tab0.dataset.tone = toneOf(0);
      tab0.setAttribute('aria-label', c.tabAria(1, adopted[0] ? c.d0Rev : c.d0Orig));
    }
    if (tab1) {
      tab1.setAttribute('aria-selected', String(activeIdx === 1));
      tab1.dataset.tone = toneOf(1);
      tab1.setAttribute('aria-label', c.tabAria(2, adopted[1] ? c.d1Rev : c.d1Orig));
    }
    if (exhibitEl) exhibitEl.dataset.tone = tone;
    if (pairEl) {
      pairEl.replaceChildren();
      const activeSpan = Object.assign(document.createElement('span'), { className: 'vp-active', textContent: on ? rev : orig });
      activeSpan.dataset.tone = tone;
      const sep = Object.assign(document.createElement('span'), { className: 'vp-sep', textContent: '/' });
      const strikeSpan = Object.assign(document.createElement('s'), { className: 'vp-strike', textContent: on ? orig : rev });
      if (!on && isRisk) strikeSpan.dataset.risk = 'true';
      pairEl.append(activeSpan, sep, strikeSpan);
      if (animate) {
        pairEl.classList.remove('is-switching');
        void pairEl.offsetWidth;
        pairEl.classList.add('is-switching');
      }
    }
    if (toggleBtn) toggleBtn.textContent = on ? c.flipToOrig(orig) : c.flipToRev(rev);
  };

  const syncVisualFocus = (instant = false): void => {
    const targetSpan = activeIdx === 0 ? span0 : span1;
    const tone = toneOf(activeIdx);

    if (exhibitEl) exhibitEl.dataset.activeIdx = String(activeIdx);
    if (span0) span0.dataset.focused = String(activeIdx === 0);
    if (span1) span1.dataset.focused = String(activeIdx === 1);

    if (manuscriptEl && spotlightEl && targetSpan) {
      const mRect = manuscriptEl.getBoundingClientRect();
      const sRect = targetSpan.getBoundingClientRect();
      if (mRect.width > 0 && sRect.width > 0) {
        if (instant) spotlightEl.dataset.instant = 'true';
        const padX = 2;
        const padY = 2;
        const left = Math.round(sRect.left - mRect.left - padX);
        const top = Math.round(sRect.top - mRect.top - padY);
        const width = Math.round(sRect.width + padX * 2);
        const height = Math.round(sRect.height + padY * 2);
        spotlightEl.style.transform = `translate3d(${left}px, ${top}px, 0)`;
        spotlightEl.style.width = `${width}px`;
        spotlightEl.style.height = `${height}px`;
        spotlightEl.dataset.tone = tone;
        spotlightEl.dataset.ready = 'true';
        if (instant) { void spotlightEl.offsetWidth; delete spotlightEl.dataset.instant; }
      }
    }
  };

  const renderSlice = (animateBar = false): void => {
    const c = SLICE[locale];
    setText('spec-heading', c.heading);
    setText('spec-lead', c.lead);
    setText('spec-before', c.before);
    setText('spec-mid', c.mid);
    setText('spec-mid-long', c.midLong);
    setText('spec-mid-tail', c.midTail);
    setText('spec-after', c.after);
    setText('spec-tail', c.tail);
    setText('spec-end', c.end);

    const rows: Array<[0 | 1, HTMLButtonElement | null, string, string]> = [
      [0, span0, c.d0Orig, c.d0Rev],
      [1, span1, c.d1Orig, c.d1Rev],
    ];
    for (const [idx, span, orig, rev] of rows) {
      const on = adopted[idx];
      if (span) {
        span.textContent = on ? rev : orig;
        span.dataset.markState = toneOf(idx);
        span.setAttribute('aria-pressed', String(on));
        span.setAttribute('aria-label', c.markAria(orig, rev, on));
      }
    }

    renderVerdictBar(animateBar);
    if (origText) origText.placeholder = c.placeholders[0];
    if (revText) revText.placeholder = c.placeholders[1];
    setText('orig-slot-tag', c.origSlot);
    setText('rev-slot-tag', c.revSlot);
    if (origZone && !origZone.dataset.hasFile) setText('orig-file-name', c.dropAction);
    if (revZone && !revZone.dataset.hasFile) setText('rev-file-name', c.dropAction);
    requestAnimationFrame(() => syncVisualFocus(false));
  };

  const focusIdx = (idx: 0 | 1, byUser = true): void => {
    if (byUser) {
      userInteracted = true;
      clearTimeout(introTimer);
    }
    const changed = activeIdx !== idx;
    activeIdx = idx;
    renderVerdictBar(changed);
    syncVisualFocus(false);
  };

  const toggle = (idx: 0 | 1): void => {
    userInteracted = true;
    clearTimeout(introTimer);
    activeIdx = idx;
    adopted[idx] = !adopted[idx];
    renderSlice(true);
    const span = idx === 0 ? span0 : span1;
    if (span) {
      span.classList.remove('is-settling');
      void span.offsetWidth;
      span.classList.add('is-settling');
    }
  };

  // Scroll-safe + touch anti-mistap handler:
  // - Suppresses tap if finger moved >10px (scrolling)
  // - On touch/mobile, first tap on an unfocused inline phrase glides focus to inspect it instead of mutating immediately
  const wireInlineMark = (el: HTMLButtonElement | null, idx: 0 | 1): void => {
    if (!el) return;
    let downX = 0;
    let downY = 0;
    let dragged = false;
    el.addEventListener('pointerdown', (e) => {
      downX = e.clientX;
      downY = e.clientY;
      dragged = false;
    });
    el.addEventListener('pointermove', (e) => {
      if (Math.hypot(e.clientX - downX, e.clientY - downY) > 10) dragged = true;
    });
    el.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse') focusIdx(idx); });
    el.addEventListener('click', () => {
      if (dragged) { dragged = false; return; }
      if (isTouchViewport() && activeIdx !== idx) {
        focusIdx(idx);
        return;
      }
      toggle(idx);
    });
  };

  const scheduleIntroTransfer = (): void => {
    clearTimeout(introTimer);
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    if (reduced) {
      activeIdx = 1;
      renderVerdictBar(false);
      requestAnimationFrame(() => syncVisualFocus(true));
      return;
    }
    activeIdx = 0;
    renderVerdictBar(false);
    requestAnimationFrame(() => syncVisualFocus(true));
    introTimer = window.setTimeout(() => {
      if (!userInteracted) focusIdx(1, false);
    }, 900);
  };

  wireInlineMark(span0, 0);
  wireInlineMark(span1, 1);
  tab0?.addEventListener('click', () => focusIdx(0));
  tab1?.addEventListener('click', () => focusIdx(1));
  toggleBtn?.addEventListener('click', () => toggle(activeIdx));

  // iOS-native horizontal swipe on Focus Verdict Bar (strictly horizontal-dominant so vertical scroll is never hijacked)
  if (verdictBarEl) {
    let sx = 0;
    let sy = 0;
    let tracking = false;
    verdictBarEl.addEventListener('pointerdown', (e) => {
      if (e.pointerType === 'mouse') return;
      sx = e.clientX; sy = e.clientY; tracking = true;
    });
    verdictBarEl.addEventListener('pointerup', (e) => {
      if (!tracking) return;
      tracking = false;
      const dx = e.clientX - sx;
      const dy = e.clientY - sy;
      if (Math.abs(dx) >= 36 && Math.abs(dx) > Math.abs(dy) * 1.4) {
        focusIdx(dx < 0 ? 1 : 0);
      }
    });
    verdictBarEl.addEventListener('pointercancel', () => { tracking = false; });
  }

  window.addEventListener('resize', () => requestAnimationFrame(() => syncVisualFocus(true)));
  document.fonts?.ready?.then(() => syncVisualFocus(true));
  if (typeof ResizeObserver !== 'undefined' && manuscriptEl) {
    new ResizeObserver(() => syncVisualFocus(true)).observe(manuscriptEl);
  }
  const wireSpecular = (el: HTMLElement | null): void => {
    if (!el) return;
    el.addEventListener('pointermove', (e) => {
      if (e.pointerType !== 'mouse') return;
      const r = el.getBoundingClientRect();
      if (!r.width || !r.height) return;
      el.style.setProperty('--mx', `${Math.round(((e.clientX - r.left) / r.width) * 100)}%`);
      el.style.setProperty('--my', `${Math.round(((e.clientY - r.top) / r.height) * 100)}%`);
    }, { passive: true });
  };
  wireSpecular(exhibitEl);
  wireSpecular(surfaceEl);

  document.getElementById('hero-try-partial-btn')?.addEventListener('click', () => {
    actions.onOpenPartialDemo([adopted[0], adopted[1]]);
  });

  pasteBtn?.addEventListener('click', () => {
    const next = surfaceEl?.dataset.pasteOpen !== 'true';
    setPasteOpen(next, next);
  });


  for (const zone of [origZone, revZone]) {
    if (!zone) continue;
    let depth = 0;
    zone.addEventListener('dragenter', () => { depth += 1; zone.classList.add('is-dragover'); });
    zone.addEventListener('dragleave', () => { depth = Math.max(0, depth - 1); if (depth === 0) zone.classList.remove('is-dragover'); });
    zone.addEventListener('drop', () => { depth = 0; zone.classList.remove('is-dragover'); });
  }

  if (landingEl) {
    let shellDepth = 0;
    landingEl.addEventListener('dragenter', (e) => {
      if (!e.dataTransfer?.types?.includes('Files')) return;
      shellDepth += 1;
      landingEl.classList.add('is-canvas-drag');
    });
    landingEl.addEventListener('dragover', (e) => {
      if (e.dataTransfer?.types?.includes('Files')) e.preventDefault();
    });
    landingEl.addEventListener('dragleave', () => {
      shellDepth = Math.max(0, shellDepth - 1);
      if (shellDepth === 0) landingEl.classList.remove('is-canvas-drag');
    });
    landingEl.addEventListener('drop', () => {
      shellDepth = 0;
      landingEl.classList.remove('is-canvas-drag');
    });
  }

  renderSlice(false);
  scheduleIntroTransfer();

  return {
    syncLocale: (next: Locale) => {
      locale = next;
      renderSlice(false);
    },
    openPaste: (focusOrig = false) => setPasteOpen(true, focusOrig),
    resetState: () => {
      userInteracted = false;
      adopted[0] = true;
      adopted[1] = false;
      setPasteOpen(false, false);
      renderSlice(false);
      scheduleIntroTransfer();
    },
  };
}
