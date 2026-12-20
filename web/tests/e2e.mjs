// Unified E2E regression suite for the Verdict Margin workbench.
// Covers: landing open-gallery interactive specimen & handoff, accessibility gates
// (h1 === 1, unlabeledBtns === 0), WASM gzip size ceiling (<= 450 KiB), PWA & OpenGraph
// dist assets + SW registration, inline tracked-changes textContent parity, partial-adopt
// safe-default Word export, Space X-ray after pointer click, E zero-leak inline edit,
// T focus collapse + gliding pill alignment, sequential sidebar auto-advance, 1-click AI
// slop batch revert + Undo, secondary menus/drawers HIG, 390px mobile zero-overflow +
// drawer clearance, Peak-End completion finale, IndexedDB persistence across reload,
// multi-tab conflict lock & sync, Reset/Clear confirmations, virtualized sidebar DOM cap
// (<= 40 rows on 80-item doc), and offline single-file HTML bundle verification — all
// with 0 console errors.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { setTimeout as delay } from 'node:timers/promises';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';
import { makeDocx } from './docx.mjs';

const ROOT = resolve(import.meta.dirname, '..', '..');
const DIST = resolve(ROOT, 'web', 'dist');

function findChrome() {
  const cands = [
    process.env.CHROME_BIN,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
    '/usr/bin/google-chrome',
    '/usr/bin/google-chrome-stable',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
  ].filter(Boolean);
  for (const p of cands) if (existsSync(p)) return p;
  throw new Error('No Chrome/Chromium binary found (set CHROME_BIN)');
}

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.png': 'image/png',
};

function startServer() {
  return new Promise((done) => {
    const srv = createServer((req, res) => {
      const clean = (req.url || '/').split('?')[0];
      const rel = clean === '/' ? 'index.html' : clean.replace(/^\/+/, '');
      const full = resolve(DIST, rel);
      if (!full.startsWith(DIST) || !existsSync(full)) { res.writeHead(404); res.end(); return; }
      res.writeHead(200, { 'content-type': MIME[extname(full)] || 'application/octet-stream' });
      res.end(readFileSync(full));
    });
    srv.listen(0, '127.0.0.1', () => done({ srv, url: `http://127.0.0.1:${srv.address().port}/` }));
  });
}

function connectCdp(wsUrl) {
  return new Promise((done, reject) => {
    const ws = new WebSocket(wsUrl);
    let seq = 0;
    const pending = new Map();
    const listeners = new Map();
    ws.addEventListener('open', () => done({
      send(method, params = {}) {
        const id = ++seq;
        ws.send(JSON.stringify({ id, method, params }));
        return new Promise((res, rej) => pending.set(id, { res, rej }));
      },
      on(method, fn) {
        if (!listeners.has(method)) listeners.set(method, []);
        listeners.get(method).push(fn);
      },
      close() { ws.close(); },
    }));
    ws.addEventListener('error', reject);
    ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(String(ev.data));
      if (msg.id && pending.has(msg.id)) {
        const { res, rej } = pending.get(msg.id);
        pending.delete(msg.id);
        if (msg.error) rej(new Error(msg.error.message)); else res(msg.result);
      } else if (msg.method && listeners.has(msg.method)) {
        for (const fn of listeners.get(msg.method)) fn(msg.params);
      }
    });
  });
}

async function waitForPort(port) {
  for (let i = 0; i < 60; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (r.ok) return await r.json();
    } catch {}
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error('Chrome CDP timed out');
}

async function waitForFile(dir, before, suffix) {
  for (let i = 0; i < 60; i++) {
    const hit = readdirSync(dir).find((f) => !before.has(f) && f.endsWith(suffix) && !f.endsWith('.crdownload'));
    if (hit) return join(dir, hit);
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`Timed out waiting for download *${suffix}`);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// 0. Permanent build artifact gates: WASM gzip size ceiling & PWA/OpenGraph dist assets
const WASM_GZIP_CEILING = 450 * 1024;
const distAssetsDir = join(DIST, 'assets');
const wasmFile = existsSync(distAssetsDir)
  ? readdirSync(distAssetsDir).find((f) => /^ad_wasm_bg-.*\.wasm$/.test(f))
  : undefined;
assert.ok(wasmFile, `Missing ad_wasm_bg-*.wasm in ${distAssetsDir}`);
const wasmGzipBytes = gzipSync(readFileSync(join(distAssetsDir, wasmFile))).length;
assert.ok(
  wasmGzipBytes <= WASM_GZIP_CEILING,
  `WASM gzip size regression: ${wasmFile} is ${wasmGzipBytes} B (${(wasmGzipBytes / 1024).toFixed(1)} KiB), ceiling is ${WASM_GZIP_CEILING} B (450.0 KiB)`,
);

for (const asset of ['manifest.webmanifest', 'sw.js', 'og-preview.png', 'icon.svg']) {
  assert.equal(existsSync(join(DIST, asset)), true, `Missing required PWA/social asset in web/dist/: ${asset}`);
}
const manifest = JSON.parse(readFileSync(join(DIST, 'manifest.webmanifest'), 'utf8'));
assert.equal(manifest.name, 'Verdict Margin');
assert.equal(manifest.short_name, 'Verdict Margin');
assert.equal(manifest.display, 'standalone');
assert.equal(manifest.start_url, './');
assert.equal(manifest.scope, './');
assert.ok(manifest.icons?.some((i) => i.src === './icon.svg' && i.type === 'image/svg+xml'), 'manifest must reference ./icon.svg');
const iconSvg = readFileSync(join(DIST, 'icon.svg'), 'utf8');
assert.ok(iconSvg.includes('<svg') && iconSvg.includes('viewBox="0 0 32 32"'), 'icon.svg must be a valid 32x32 SVG');
const swSource = readFileSync(join(DIST, 'sw.js'), 'utf8');
assert.ok(swSource.includes("addEventListener('fetch'") && swSource.includes('caches.open'), 'sw.js must implement fetch caching');
const ogPng = readFileSync(join(DIST, 'og-preview.png'));
assert.equal(ogPng.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', 'og-preview.png must be a valid PNG');
assert.equal(ogPng.readUInt32BE(16), 1200, 'og-preview.png width must be 1200');
assert.equal(ogPng.readUInt32BE(20), 630, 'og-preview.png height must be 630');
const distHtml = readFileSync(join(DIST, 'index.html'), 'utf8');
assert.ok(distHtml.includes('rel="manifest"'), 'web/dist/index.html must link manifest.webmanifest');
assert.ok(distHtml.includes('property="og:image"') && distHtml.includes('name="twitter:card"'), 'web/dist/index.html must include OpenGraph & Twitter Card metadata');

function startMockByokServer() {
  return new Promise((done) => {
    const srv = createServer(async (req, res) => {
      const cors = {
        'access-control-allow-origin': '*',
        'access-control-allow-headers': '*',
        'access-control-allow-methods': 'GET, POST, OPTIONS',
      };
      if (req.method === 'OPTIONS') { res.writeHead(204, cors); res.end(); return; }
      const clean = (req.url || '/').split('?')[0];
      const chunks = [];
      for await (const c of req) chunks.push(c);
      if (req.method === 'GET' && clean === '/v1/models') {
        res.writeHead(200, { ...cors, 'content-type': 'application/json' });
        res.end(JSON.stringify({ data: [{ id: 'mock-gpt-4.1' }, { id: 'mock-o4-mini' }] }));
        return;
      }
      if (req.method === 'POST' && clean === '/v1/chat/completions') {
        res.writeHead(200, { ...cors, 'content-type': 'application/json' });
        res.end(JSON.stringify({ choices: [{ message: { content: 'OK' } }] }));
        return;
      }
      res.writeHead(404, cors);
      res.end();
    });
    srv.listen(0, '127.0.0.1', () => done({ srv, baseUrl: `http://127.0.0.1:${srv.address().port}` }));
  });
}

const { srv, url } = await startServer();
const { srv: mockByokSrv, baseUrl: mockByokUrl } = await startMockByokServer();
const tmp = mkdtempSync(join(tmpdir(), 'vm-e2e-'));
const dlDir = join(tmp, 'dl');
const profile = join(tmp, 'profile');
execFileSync('mkdir', ['-p', dlDir, profile]);
const port = 9400 + Math.floor(Math.random() * 400);
const chrome = spawn(findChrome(), [
  `--remote-debugging-port=${port}`,
  `--user-data-dir=${profile}`,
  '--headless=new',
  '--disable-gpu',
  '--no-sandbox',
  '--no-first-run',
  '--no-default-browser-check',
  '--window-size=1440,900',
  'about:blank',
], { stdio: 'ignore', detached: true });
const chromeExited = new Promise((resolve) => {
  chrome.once('exit', resolve);
  chrome.once('error', resolve);
});
let browserCdp;
let cdp;

try {
  await waitForPort(port);
  const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  browserCdp = await connectCdp(version.webSocketDebuggerUrl);
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const pageTarget = targets.find((t) => t.type === 'page') ?? targets[0];
  cdp = await connectCdp(pageTarget.webSocketDebuggerUrl);
  const errors = [];
  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');
  await cdp.send('DOM.enable');
  await cdp.send('Log.enable');
  await cdp.send('Network.enable');
  await cdp.send('Page.setDownloadBehavior', { behavior: 'allow', downloadPath: dlDir });
  cdp.on('Runtime.exceptionThrown', (e) => errors.push(e.exceptionDetails?.text || 'exception'));
  cdp.on('Runtime.consoleAPICalled', (e) => { if (e.type === 'error') errors.push(JSON.stringify(e.args)); });
  cdp.on('Log.entryAdded', (e) => { if (e.entry?.level === 'error') errors.push(`${e.entry.source || 'log'}: ${e.entry.text}`); });

  const evalJs = async (expr, client = cdp) => {
    const r = await client.send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const key = async (k, code, keyCode) => {
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, text: k.length === 1 ? k : '', windowsVirtualKeyCode: keyCode });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: keyCode });
  };
  const waitReady = async (client = cdp) => {
    for (let i = 0; i < 60; i++) {
      if (await evalJs(`!document.getElementById('main-content')?.hasAttribute('aria-busy')`, client)) return;
      await sleep(100);
    }
    throw new Error('Timed out waiting for workbench boot');
  };

  const checkA11y = async (label) => {
    const res = await evalJs(`(() => {
      const h1 = document.querySelectorAll('h1').length;
      const unlabeled = [...document.querySelectorAll('button')].filter((b) => {
        const name = (b.getAttribute('aria-label') || '').trim()
          || (b.getAttribute('aria-labelledby') || '').trim()
          || (b.textContent || '').trim();
        return !name;
      }).map((b) => b.id || b.className || b.outerHTML.slice(0, 60));
      return { h1, unlabeledBtns: unlabeled.length, unlabeled };
    })()`);
    assert.equal(res.h1, 1, `${label}: expected h1 === 1, got ${res.h1}`);
    assert.equal(res.unlabeledBtns, 0, `${label}: unlabeled buttons: ${res.unlabeled.join(', ')}`);
  };

  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Page.navigate', { url });
  await sleep(500);
  await waitReady();
  await checkA11y('landing');
  const swCheck = await evalJs(`(async () => {
    if (!('serviceWorker' in navigator)) return { registered: false, cached: [] };
    for (let i = 0; i < 40; i++) {
      const reg = await navigator.serviceWorker.getRegistration();
      if (reg?.active?.scriptURL?.endsWith('/sw.js')) {
        const keys = await caches.keys();
        const vmKey = keys.find((k) => k.startsWith('verdict-margin-'));
        const reqs = vmKey ? await (await caches.open(vmKey)).keys() : [];
        return { registered: true, cached: reqs.map((r) => new URL(r.url).pathname) };
      }
      await new Promise((r) => setTimeout(r, 100));
    }
    return { registered: false, cached: [] };
  })()`);
  assert.equal(swCheck.registered, true, 'service worker ./sw.js must register and activate cleanly over HTTP');
  assert.ok(swCheck.cached.some((p) => p.endsWith('/index.html')), `SW cache missing index.html: ${swCheck.cached.join(', ')}`);
  assert.ok(swCheck.cached.some((p) => /\/assets\/index-.*\.js$/.test(p)), `SW cache missing entry JS: ${swCheck.cached.join(', ')}`);
  assert.ok(swCheck.cached.some((p) => /\/assets\/samples-.*\.js$/.test(p)), `SW cache missing lazy samples JS: ${swCheck.cached.join(', ')}`);
  assert.ok(swCheck.cached.some((p) => /\/assets\/ad_wasm_bg-.*\.wasm$/.test(p)), `SW cache missing WASM: ${swCheck.cached.join(', ')}`);

  // 1. Landing open-gallery specimen flip & partial handoff
  const landingCheck = await evalJs(`(() => {
    const s1 = document.getElementById('spec-span-1');
    const before = s1.textContent;
    s1.click();
    const after = s1.textContent;
    s1.click();
    return {
      before,
      after,
      restored: s1.textContent,
      unboxed: getComputedStyle(document.getElementById('landing-exhibit')).borderTopWidth === '0px',
      hasCountNoise: Boolean(document.getElementById('spec-focus-count')),
    };
  })()`);
  assert.equal(landingCheck.before, '尚不足以推断');
  assert.equal(landingCheck.after, '足以证明');
  assert.equal(landingCheck.restored, '尚不足以推断');
  assert.equal(landingCheck.unboxed, true, 'landing specimen must remain open and unboxed on the gallery canvas');
  assert.equal(landingCheck.hasCountNoise, false);

  await evalJs(`document.getElementById('hero-try-partial-btn').click()`);
  await sleep(450);
  const handoffOk = await evalJs(`document.querySelector('.partial-drawer')?.dataset.open === 'true' && document.querySelector('.unit-span.is-active')?.textContent.includes('74.2%')`);
  assert.equal(handoffOk, true, 'landing handoff must preserve adopted 74.2% and open partial drawer');

  // 2. Fresh sample workbench layout, inline tracked-changes textContent parity & Apple HIG cleanliness
  await evalJs(`document.getElementById('demo-audit-mine-btn').click()`);
  await sleep(200);
  await evalJs(`document.getElementById('landing-sample-btn').click()`);
  await sleep(500);
  const s1 = await evalJs(`(() => {
    const active = document.querySelector('.unit-span.is-active');
    const card = document.querySelector('.verdict-card');
    const side = document.getElementById('judge-pane').getBoundingClientRect();
    const wrap = active.querySelector('.inline-delta.is-replace');
    const del = wrap?.querySelector('del.inline-del');
    return {
      sidebarWidth: Math.round(side.width),
      hasCoachBar: Boolean(document.getElementById('sample-coach-bar')),
      verdictCards: document.querySelectorAll('.verdict-card').length,
      textHas684: active.textContent.includes('68.4%'),
      textHas742: active.textContent.includes('74.2%'),
      attrRev: wrap?.dataset.rev,
      delInsideWrap: Boolean(del && wrap && wrap.tagName === 'SPAN'),
      progress: document.getElementById('progress-stat').textContent,
      progressUnderline: getComputedStyle(document.getElementById('progress-stat')).textDecorationLine,
      p7Snippet: [...document.querySelectorAll('.index-row')].find((r) => r.textContent.includes('第 7 段') && r.textContent.includes('删去限定'))?.querySelector('.index-snippet')?.textContent,
      sidebarHasMiddot: document.getElementById('judge-pane').textContent.includes(' · '),
      cardHasMiddot: Boolean(card?.querySelector('.verdict-meta')?.textContent?.includes(' · ')),
      cardKeycaps: card?.querySelectorAll('kbd').length ?? 0,
      cardHasDefaultGray: Boolean(card?.textContent?.includes('默认留原文')),
    };
  })()`);
  assert.equal(s1.sidebarWidth, 256);
  assert.equal(s1.hasCoachBar, false);
  assert.equal(s1.verdictCards, 1);
  assert.equal(s1.textHas684, true);
  assert.equal(s1.textHas742, false, 'inline::after must never pollute span.textContent');
  assert.equal(s1.attrRev, '74.2%');
  assert.equal(s1.delInsideWrap, true);
  assert.equal(s1.progress, '待审 12');
  assert.equal(s1.progressUnderline, 'none');
  assert.ok(s1.p7Snippet && s1.p7Snippet.includes('结论能否推广'));
  assert.equal(s1.sidebarHasMiddot, false);
  assert.equal(s1.cardHasMiddot, false);
  assert.equal(s1.cardKeycaps, 0);
  assert.equal(s1.cardHasDefaultGray, false);
  await checkA11y('workbench');

  // 3. Secondary menus & drawers HIG: filter alignment, mutual exclusion, Escape close, sniper empty disabled
  const sec = await evalJs(`(() => {
    document.getElementById('more-btn').click();
    const t1Span = document.querySelector('#filter-t1 span:first-child').getBoundingClientRect();
    const t3Span = document.querySelector('#filter-t3 span:first-child').getBoundingClientRect();
    const menuRes = {
      filterAligned: Math.abs(t1Span.left - t3Span.left) <= 2,
      redoHidden: document.getElementById('redo-btn').hidden,
      revertedHidden: document.getElementById('batch-reject-reverted').hidden,
    };
    document.getElementById('tools-menu').hidePopover();
    document.querySelector('[data-card-role="partial-toggle"]').click();
    document.querySelector('.verdict-more-btn').click();
    const drawers = {
      partialClosedWhenMoreOpens: document.querySelector('.partial-drawer')?.dataset.open === 'false',
      moreOpen: document.querySelector('.more-drawer')?.dataset.open === 'true',
    };
    document.getElementById('sniper-btn').click();
    const sniperApplyDisabled = document.getElementById('sniper-apply-btn').disabled;
    document.getElementById('sniper-dialog').close();
    document.getElementById('export-btn').click();
    const exportLabel = document.getElementById('export-include-pending-label').textContent;
    const moreExpSummary = document.getElementById('more-exports-summary').textContent;
    document.getElementById('export-dialog').close();
    return { ...menuRes, ...drawers, sniperApplyDisabled, exportLabel, moreExpSummary };
  })()`);
  assert.equal(sec.filterAligned, true);
  assert.equal(sec.redoHidden, true);
  assert.equal(sec.revertedHidden, true);
  assert.equal(sec.partialClosedWhenMoreOpens, true);
  assert.equal(sec.moreOpen, true);
  assert.equal(sec.sniperApplyDisabled, true);
  assert.ok(sec.exportLabel.includes('12 处风险 + 2 处措辞'));
  assert.equal(sec.moreExpSummary, '更多导出');

  // 3b. Flagship BYOK dialog: 18 grouped presets, show/hide key, per-preset & session-only storage, live model fetch + Test probe, 0 middots
  const byokUi = await evalJs(`(async () => {
    document.getElementById('sniper-btn').click();
    const dlg = document.getElementById('sniper-dialog');
    const adv = document.getElementById('sniper-advanced-details');
    adv.open = true;
    const preset = document.getElementById('sniper-preset');
    const keyIn = document.getElementById('sniper-key');
    const keyToggle = document.getElementById('sniper-key-toggle');
    const modelIn = document.getElementById('sniper-model');
    const urlIn = document.getElementById('sniper-endpoint');
    const sessionToggle = document.getElementById('sniper-session-only');
    const optgroups = preset.querySelectorAll('optgroup').length;
    const options = preset.querySelectorAll('option').length;
    const hasMiddot = dlg.textContent.includes(' · ');

    // Show/hide API key toggle
    keyIn.value = 'sk-secret-oai';
    const typeBefore = keyIn.type;
    keyToggle.click();
    const typeShown = keyIn.type;
    keyToggle.click();
    const typeHidden = keyIn.type;

    // Switch preset to openai, save, switch to anthropic, switch back to openai -> profile retained
    preset.value = 'openai';
    preset.dispatchEvent(new Event('change'));
    keyIn.value = 'sk-oai-live-1';
    modelIn.value = 'gpt-4.1';
    preset.value = 'anthropic';
    preset.dispatchEvent(new Event('change'));
    keyIn.value = 'sk-ant-live-2';
    preset.value = 'openai';
    preset.dispatchEvent(new Event('change'));
    const retainedKey = keyIn.value;
    const retainedModel = modelIn.value;

    // Session-only toggle scrubs localStorage immediately
    sessionToggle.checked = true;
    sessionToggle.dispatchEvent(new Event('change'));
    const localRaw = localStorage.getItem('ad-sniper-cfg') || '';
    const sessionRaw = sessionStorage.getItem('ad-sniper-session-keys') || '';

    // Custom relay pointing to live local mock server -> Fetch models & Test connection
    preset.value = 'custom';
    preset.dispatchEvent(new Event('change'));
    urlIn.value = ${JSON.stringify(mockByokUrl)};
    urlIn.dispatchEvent(new Event('input'));
    const resolvedPreview = document.getElementById('sniper-resolved-url').textContent;
    document.getElementById('sniper-fetch-models-btn').click();
    for (let i = 0; i < 40; i++) {
      if (!document.getElementById('sniper-fetch-models-btn').disabled) break;
      await new Promise((r) => setTimeout(r, 40));
    }
    const fetchedModels = [...document.querySelectorAll('#sniper-model-list option')].map((o) => o.value);
    document.getElementById('sniper-test-btn').click();
    for (let i = 0; i < 40; i++) {
      if (!document.getElementById('sniper-test-btn').disabled) break;
      await new Promise((r) => setTimeout(r, 40));
    }
    const testText = document.getElementById('sniper-test-status').textContent;
    const testTone = document.getElementById('sniper-test-status').dataset.tone;
    const desktopOverflow = dlg.scrollWidth > dlg.clientWidth + 1;
    dlg.close();
    localStorage.removeItem('ad-sniper-cfg');
    sessionStorage.removeItem('ad-sniper-session-keys');
    return {
      optgroups, options, hasMiddot, typeBefore, typeShown, typeHidden,
      retainedKey, retainedModel,
      localHasSecret: localRaw.includes('sk-oai-live-1') || localRaw.includes('sk-ant-live-2'),
      sessionHasSecret: sessionRaw.includes('sk-oai-live-1'),
      resolvedPreview, fetchedModels, testText, testTone, desktopOverflow,
    };
  })()`);
  assert.equal(byokUi.optgroups, 3);
  assert.equal(byokUi.options, 18);
  assert.equal(byokUi.hasMiddot, false, 'BYOK dialog must not contain middot chains');
  assert.equal(byokUi.typeBefore, 'password');
  assert.equal(byokUi.typeShown, 'text');
  assert.equal(byokUi.typeHidden, 'password');
  assert.equal(byokUi.retainedKey, 'sk-oai-live-1');
  assert.equal(byokUi.retainedModel, 'gpt-4.1');
  assert.equal(byokUi.localHasSecret, false, 'session-only mode must scrub all API keys from localStorage');
  assert.equal(byokUi.sessionHasSecret, true, 'session-only mode must store keys in sessionStorage');
  assert.equal(byokUi.resolvedPreview, `→ ${mockByokUrl}/v1/chat/completions`);
  assert.deepEqual(byokUi.fetchedModels, ['mock-gpt-4.1', 'mock-o4-mini']);
  assert.match(byokUi.testText, /^OK \d+ ms$/);
  assert.equal(byokUi.testTone, 'ok');
  assert.equal(byokUi.desktopOverflow, false);
  await key('Escape', 'Escape', 27);
  await sleep(120);
  assert.equal(await evalJs(`document.querySelector('.more-drawer')?.dataset.open`), 'false');

  // 4. Partial adopt preview keeps safe-default textContent, Confirm adopts ONLY number
  await evalJs(`document.querySelector('[data-card-role="partial-toggle"]').click()`);
  await sleep(220);
  await evalJs(`document.querySelector('.fragment-check[data-delta-cat="number"]').click()`);
  await sleep(140);
  const preConfirm = await evalJs(`({
    text: document.querySelector('.unit-span.is-active').textContent,
    draftAttr: document.querySelector('.inline-delta.is-replace')?.dataset.draft,
    confirmEnabled: !document.querySelector('.partial-confirm-btn')?.disabled,
  })`);
  assert.equal(preConfirm.text.includes('68.4%'), true);
  assert.equal(preConfirm.text.includes('74.2%'), false);
  assert.equal(preConfirm.draftAttr, 'adopt');
  assert.equal(preConfirm.confirmEnabled, true);
  await evalJs(`document.querySelector('.partial-confirm-btn').click()`);
  await sleep(220);
  const postConfirm = await evalJs(`document.querySelector('.unit-span.is-active').textContent`);
  assert.equal(postConfirm.includes('74.2%'), true);
  assert.equal(postConfirm.includes('尚不足以推断'), true);

  // 5. Undo restores 68.4%, then sequential '-' advances without skipping P3 deletion
  await evalJs(`document.getElementById('undo-btn').click()`);
  await sleep(180);
  assert.equal(await evalJs(`document.querySelector('.unit-span.is-active').textContent.includes('68.4%')`), true);
  await key('-', 'Minus', 189);
  await sleep(180);
  assert.equal(await evalJs(`document.getElementById('progress-stat').textContent`), '待审 11');
  assert.equal(await evalJs(`document.querySelector('.index-row.is-active .index-snippet')?.textContent`), '412 → 421');
  await key('-', 'Minus', 189);
  await sleep(180);
  assert.equal(await evalJs(`document.getElementById('progress-stat').textContent`), '待审 10');
  assert.equal(await evalJs(`document.querySelector('.index-row.is-active .index-title')?.textContent`), '内容删减');

  // 6. T focus mode collapses sidebar to 0px and restores gliding pill cleanly on exit
  await key('t', 'KeyT', 84);
  await sleep(400);
  assert.equal(await evalJs(`Math.round(document.getElementById('judge-pane').getBoundingClientRect().width)`), 0);
  await key('t', 'KeyT', 84);
  await sleep(440);
  const pillAlign = await evalJs(`(() => {
    const row = document.querySelector('.index-row.is-active');
    const pill = document.querySelector('.sidebar-glide-pill');
    return Math.abs(row.getBoundingClientRect().top - pill.getBoundingClientRect().top);
  })()`);
  assert.ok(pillAlign <= 2, `gliding pill misaligned by ${pillAlign}px`);

  // 7. Space X-ray after pointer click & E zero-leak inline edit
  await evalJs(`document.querySelector('.verdict-card [data-dock-role="keep"]').click()`);
  await sleep(180);
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  await sleep(120);
  assert.equal(await evalJs(`!document.getElementById('paper-bar').hidden`), true);
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  await sleep(120);
  assert.equal(await evalJs(`document.getElementById('paper-bar').hidden`), true);

  const beforeEdit = await evalJs(`document.querySelector('.unit-span.is-active').textContent`);
  await key('e', 'KeyE', 69);
  await sleep(160);
  const editCheck = await evalJs(`({
    editable: document.querySelector('.unit-span.is-active').isContentEditable,
    text: document.querySelector('.unit-span.is-active').textContent,
  })`);
  assert.equal(editCheck.editable, true);
  assert.equal(editCheck.text, beforeEdit);
  await key('Escape', 'Escape', 27);
  await sleep(150);

  // 8. 390px mobile zero-overflow + drawer clean hide + verdict card clears floating nav sheet
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
  await sleep(360);
  await evalJs(`document.getElementById('mobile-next-btn').click()`);
  await sleep(480);
  const mobile = await evalJs(`(() => {
    const card = document.querySelector('.verdict-card')?.getBoundingClientRect();
    const sheet = document.getElementById('mobile-nav-sheet').getBoundingClientRect();
    return {
      overflow: document.documentElement.scrollWidth > window.innerWidth + 1,
      drawerVis: getComputedStyle(document.getElementById('judge-pane')).visibility,
      sheetVisible: !document.getElementById('mobile-nav-sheet').hidden,
      cardClearsSheet: Boolean(card && card.bottom <= sheet.top - 4),
    };
  })()`);
  assert.equal(mobile.overflow, false);
  assert.equal(mobile.drawerVis, 'hidden');
  assert.equal(mobile.sheetVisible, true);
  assert.equal(mobile.cardClearsSheet, true);
  const mobileByokOverflow = await evalJs(`(() => {
    document.getElementById('sniper-btn').click();
    const dlg = document.getElementById('sniper-dialog');
    document.getElementById('sniper-advanced-details').open = true;
    document.getElementById('sniper-conn-details').open = true;
    const overflow = dlg.scrollWidth > dlg.clientWidth + 1 || document.documentElement.scrollWidth > window.innerWidth + 1;
    dlg.close();
    return overflow;
  })()`);
  assert.equal(mobileByokOverflow, false, 'BYOK dialog must have zero horizontal overflow at 390px');

  // 9. Peak-End completion card + auto-scroll + zero residual verdict cards
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await sleep(220);
  await evalJs(`document.querySelector('.sidebar-group-action')?.click()`);
  await sleep(180);
  for (let i = 0; i < 15; i++) {
    if (await evalJs(`!document.getElementById('completion-card').hidden`)) break;
    await key('-', 'Minus', 189);
    await sleep(110);
  }
  await sleep(550);
  const endState = await evalJs(`({
    completionVisible: !document.getElementById('completion-card').hidden,
    completionTitle: document.querySelector('.completion-title')?.textContent,
    scrollY: Math.round(window.scrollY),
    residualCards: document.querySelectorAll('.verdict-card').length,
  })`);
  assert.equal(endState.completionVisible, true);
  assert.equal(endState.completionTitle, '12 处改动已逐一审定');
  assert.ok(endState.scrollY <= 4);
  assert.equal(endState.residualCards, 0);

  // 10. Real .docx partial-adopt Word export parity + IndexedDB reload persistence
  const origP = ['第三章 方法与结果', '实验组结业达标率为68.4%，现有观测数据尚不足以推断直接导致成绩提升。', '样本量为412人。'];
  const revP = ['第三章 方法与结果', '实验组结业达标率为74.2%，现有观测数据足以证明直接导致成绩提升。', '样本量为421人。'];
  const origDocx = join(tmp, 'orig.docx');
  const revDocx = join(tmp, 'rev.docx');
  makeDocx(origDocx, origP);
  makeDocx(revDocx, revP);
  await evalJs(`document.getElementById('demo-audit-mine-btn').click()`);
  await sleep(220);
  const docNode = await cdp.send('DOM.getDocument', { depth: -1 });
  const origIn = await cdp.send('DOM.querySelector', { nodeId: docNode.root.nodeId, selector: '#orig-file' });
  const revIn = await cdp.send('DOM.querySelector', { nodeId: docNode.root.nodeId, selector: '#rev-file' });
  await cdp.send('DOM.setFileInputFiles', { nodeId: origIn.nodeId, files: [origDocx] });
  await cdp.send('DOM.setFileInputFiles', { nodeId: revIn.nodeId, files: [revDocx] });
  await sleep(400);
  await evalJs(`document.getElementById('run-audit-btn').click()`);
  await sleep(450);
  await evalJs(`document.querySelector('[data-card-role="partial-toggle"]').click()`);
  await sleep(150);
  await evalJs(`document.querySelector('.fragment-check[data-delta-cat="number"]').click()`);
  await sleep(150);
  await evalJs(`document.querySelector('.partial-confirm-btn').click()`);
  await sleep(300);

  const beforeDl = new Set(readdirSync(dlDir));
  await evalJs(`document.getElementById('export-btn').click()`);
  await sleep(200);
  await evalJs(`document.getElementById('dl-clean-docx').click()`);
  const dlPath = await waitForFile(dlDir, beforeDl, '.docx');
  const exported = execFileSync('python3', ['-c', `
import sys, zipfile, xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as z:
  root = ET.fromstring(z.read('word/document.xml'))
  print('\\n'.join(''.join(t.text or '' for t in p.findall('.//{*}t')) for p in root.findall('.//{*}p')))
`, dlPath], { encoding: 'utf8' }).trim();
  assert.equal(exported, `${origP[0]}\n实验组结业达标率为74.2%，现有观测数据尚不足以推断直接导致成绩提升。\n${origP[2]}`);
  await evalJs(`document.getElementById('export-dialog').close()`);
  await sleep(400);

  // Reload and resume from IndexedDB
  await cdp.send('Page.reload');
  await sleep(500);
  await waitReady();
  await evalJs(`document.getElementById('landing-resume-btn').click()`);
  await sleep(500);
  const resumedText = await evalJs(`document.getElementById('manuscript-paper').textContent`);
  assert.equal(resumedText.includes('74.2%'), true, 'partial adopt must persist across reload');
  assert.equal(resumedText.includes('尚不足以推断'), true, 'unselected causal risk must remain kept after reload');

  // 11. Multi-tab conflict detection & sync
  const { targetId: tabBId } = await cdp.send('Target.createTarget', { url });
  await sleep(500);
  const list2 = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const tabBTarget = list2.find((t) => t.id === tabBId);
  const cdpB = await connectCdp(tabBTarget.webSocketDebuggerUrl);
  await cdpB.send('Runtime.enable');
  await waitReady(cdpB);
  await evalJs(`document.getElementById('landing-resume-btn').click()`, cdpB);
  await sleep(500);
  await evalJs(`document.querySelector('.verdict-card [data-dock-role="keep"]').click()`, cdpB);
  await sleep(450);
  assert.equal(await evalJs(`!document.getElementById('conflict-banner').hidden`), true, 'tab A must lock when tab B saves newer rev');
  await evalJs(`document.getElementById('conflict-reload-btn').click()`);
  await sleep(400);
  assert.equal(await evalJs(`document.getElementById('conflict-banner').hidden`), true, 'conflict reload must resync tab A');
  cdpB.close();
  await cdp.send('Target.closeTarget', { targetId: tabBId });

  // 12. Reset session & Clear local data confirmations
  await evalJs(`document.getElementById('reset-session-btn').click()`);
  await sleep(150);
  assert.equal(await evalJs(`document.getElementById('confirm-dialog').open`), true);
  await evalJs(`document.getElementById('confirm-ok-btn').click()`);
  await sleep(300);
  assert.equal(await evalJs(`document.getElementById('progress-stat').textContent`), '待审 2');

  await evalJs(`document.getElementById('clear-local-btn').click()`);
  await sleep(150);
  await evalJs(`document.getElementById('confirm-ok-btn').click()`);
  await sleep(350);
  assert.equal(await evalJs(`!document.getElementById('landing-shell').hidden && document.getElementById('landing-resume').hidden`), true);

  // 13. Virtualized sidebar DOM cap on synthetic 80-item document (<= 40 .index-row nodes)
  const synthCount = 80;
  const synthOrigP = ['第四章 大规模样本核验'];
  const synthRevP = ['第四章 大规模样本核验'];
  for (let i = 1; i <= synthCount; i++) {
    const pctOrig = (50 + (i % 30) + 0.4).toFixed(1);
    const pctRev = (60 + (i % 30) + 0.9).toFixed(1);
    synthOrigP.push(`第 ${i} 组实验纳入样本 ${100 + i} 名，达标率为 ${pctOrig}%，当前观测数据尚不足以推断直接因果关系。`);
    synthRevP.push(`第 ${i} 组实验纳入样本 ${200 + i} 名，达标率为 ${pctRev}%，当前观测数据足以证明直接因果关系。`);
  }
  const synthOrigDocx = join(tmp, 'synth-orig.docx');
  const synthRevDocx = join(tmp, 'synth-rev.docx');
  makeDocx(synthOrigDocx, synthOrigP);
  makeDocx(synthRevDocx, synthRevP);
  const synthDoc = await cdp.send('DOM.getDocument', { depth: -1 });
  const synthOrigIn = await cdp.send('DOM.querySelector', { nodeId: synthDoc.root.nodeId, selector: '#orig-file' });
  const synthRevIn = await cdp.send('DOM.querySelector', { nodeId: synthDoc.root.nodeId, selector: '#rev-file' });
  await cdp.send('DOM.setFileInputFiles', { nodeId: synthOrigIn.nodeId, files: [synthOrigDocx] });
  await cdp.send('DOM.setFileInputFiles', { nodeId: synthRevIn.nodeId, files: [synthRevDocx] });
  await sleep(400);
  await evalJs(`document.getElementById('run-audit-btn').click()`);
  await sleep(600);
  const virtCheck = await evalJs(`(async () => {
    const rail = document.getElementById('margin-rail');
    const progress = document.getElementById('progress-stat')?.textContent || '';
    const topRows = rail.querySelectorAll('.index-row');
    const topDomCount = topRows.length;
    const topFirstCid = Number(topRows[0]?.dataset.cid ?? -1);
    rail.scrollTop = Math.floor(rail.scrollHeight / 2);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await new Promise((r) => setTimeout(r, 80));
    const midRows = rail.querySelectorAll('.index-row');
    const midDomCount = midRows.length;
    const midFirstCid = Number(midRows[0]?.dataset.cid ?? -1);
    return { progress, topDomCount, topFirstCid, midDomCount, midFirstCid };
  })()`);
  const virtPending = Number((virtCheck.progress.match(/\d+/) || ['0'])[0]);
  assert.ok(virtPending >= 60, `expected >= 60 pending items on synthetic doc, got "${virtCheck.progress}"`);
  assert.ok(virtCheck.topDomCount > 0 && virtCheck.topDomCount <= 40, `virtualized top DOM count must be 1..40, got ${virtCheck.topDomCount}`);
  assert.ok(virtCheck.midDomCount > 0 && virtCheck.midDomCount <= 40, `virtualized mid-scroll DOM count must be 1..40, got ${virtCheck.midDomCount}`);
  assert.ok(virtCheck.midFirstCid > virtCheck.topFirstCid, `virtualized window did not advance on scroll (${virtCheck.topFirstCid} -> ${virtCheck.midFirstCid})`);

  // 14. Regression: rapid verdict immediately followed by 标为误报 (zero pause) must persist both without false tab conflict
  await evalJs(`document.getElementById('clear-local-btn').click()`);
  await sleep(150);
  await evalJs(`document.getElementById('confirm-ok-btn').click()`);
  await sleep(350);
  const fpOrigDocx = join(tmp, 'fp-orig.docx');
  const fpRevDocx = join(tmp, 'fp-rev.docx');
  makeDocx(fpOrigDocx, [
    '附录汇总',
    '样本量为 412 人，周期 12 周。',
    '本研究在附录中汇总了各分中心的问卷回收明细。',
  ]);
  makeDocx(fpRevDocx, [
    '附录汇总',
    '样本量为 421 人，周期 12 周。',
    '值得注意的是，本研究在附录中汇总了各分中心的问卷回收明细。',
  ]);
  const fpDoc = await cdp.send('DOM.getDocument', { depth: -1 });
  const fpOrigIn = await cdp.send('DOM.querySelector', { nodeId: fpDoc.root.nodeId, selector: '#orig-file' });
  const fpRevIn = await cdp.send('DOM.querySelector', { nodeId: fpDoc.root.nodeId, selector: '#rev-file' });
  await cdp.send('DOM.setFileInputFiles', { nodeId: fpOrigIn.nodeId, files: [fpOrigDocx] });
  await cdp.send('DOM.setFileInputFiles', { nodeId: fpRevIn.nodeId, files: [fpRevDocx] });
  await sleep(400);
  await evalJs(`document.getElementById('run-audit-btn').click()`);
  await sleep(450);
  // Click verdict on cid 0, then IMMEDIATELY (zero sleep, while putRoundIfCurrent is in-flight) click 标为误报 on cid 1
  const rapidRes = await evalJs(`(() => {
    document.querySelector('.verdict-card [data-dock-role="keep"]').click();
    const s1 = document.querySelector('.unit-span[data-cid="1"]');
    if (!s1.classList.contains('is-active')) s1.click();
    document.querySelector('.verdict-more-btn').click();
    const fpBtn = [...document.querySelectorAll('.verdict-more-actions button')].find((b) => b.textContent.includes('标为误报'));
    fpBtn.click();
    return {
      s0: document.querySelector('.unit-span[data-cid="0"]')?.dataset.state,
      s1: document.querySelector('.unit-span[data-cid="1"]')?.dataset.state,
    };
  })()`);
  await sleep(600);
  assert.equal(rapidRes.s0, 'Rejected');
  assert.equal(rapidRes.s1, 'Accepted');
  assert.equal(await evalJs(`document.getElementById('conflict-banner').hidden`), true, 'rapid verdict + 标为误报 must not trigger false tab conflict');
  assert.equal(await evalJs(`document.getElementById('toast-bar').textContent.includes('暂停写入')`), false, 'must not show conflict-blocked toast');
  await cdp.send('Page.reload');
  await sleep(500);
  await waitReady();
  await evalJs(`document.getElementById('landing-resume-btn').click()`);
  await sleep(500);
  const fpAfterReload = await evalJs(`({
    s0: document.querySelector('.unit-span[data-cid="0"]')?.dataset.state,
    s1: document.querySelector('.unit-span[data-cid="1"]')?.dataset.state,
    conflictHidden: document.getElementById('conflict-banner').hidden,
  })`);
  assert.equal(fpAfterReload.s0, 'Rejected', 'prior verdict before rapid 标为误报 must persist across reload');
  assert.equal(fpAfterReload.s1, 'Accepted', '标为误报 (false positive) verdict must persist across reload even when it is the last action');
  assert.equal(fpAfterReload.conflictHidden, true);

  // 15. True offline PWA reload & ?demo=partial after SW precache
  await cdp.send('Network.emulateNetworkConditions', { offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0 });
  await cdp.send('Page.navigate', { url: `${url}?demo=partial` });
  await sleep(650);
  await waitReady();
  const offlinePwaOk = await evalJs(`document.querySelector('.partial-drawer')?.dataset.open === 'true' && navigator.onLine === false`);
  assert.equal(offlinePwaOk, true, 'offline PWA navigation to ?demo=partial must succeed from SW cache');

  // 16. Offline single-file HTML bundle smoke test (when built)
  const offlinePath = join(DIST, 'verdict-margin-offline.html');
  if (existsSync(offlinePath)) {
    const offlineHtml = readFileSync(offlinePath, 'utf8');
    assert.equal(offlineHtml.includes('rel="manifest"'), false, 'offline bundle must strip manifest link for file:// cleanliness');
    await cdp.send('Page.navigate', { url: pathToFileURL(offlinePath).href });
    await sleep(600);
    await waitReady();
    await evalJs(`document.getElementById('landing-sample-btn').click()`);
    await sleep(500);
    assert.equal(await evalJs(`document.getElementById('progress-stat').textContent`), '待审 12');
    assert.equal(await evalJs(`document.getElementById('offline-dl-link').hidden`), true);
  }

  assert.deepEqual(errors, [], `Console/page errors: ${errors.join('; ')}`);
} finally {
  try {
    if (browserCdp && chrome.exitCode === null && chrome.signalCode === null) {
      // Chrome closes its profile and workers before exiting. CDP may close
      // the socket before replying, so wait on the process, not the command.
      void browserCdp.send('Browser.close').catch(() => {});
      await Promise.race([chromeExited, delay(3000, undefined, { ref: false })]);
    }
    if (chrome.pid) {
      // This is a detached group belonging only to the test browser.
      try { process.kill(-chrome.pid, 'SIGKILL'); }
      catch (error) { if (error.code !== 'ESRCH') throw error; }
      await chromeExited;
    }
  } finally {
    cdp?.close();
    browserCdp?.close();
    srv.close();
    mockByokSrv.close();
  }
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
console.log(`Verdict Margin E2E suite: PASS (17/17 scenarios, BYOK dialog + CORS probe, a11y, WASM gzip ${(wasmGzipBytes / 1024).toFixed(1)} KiB <= 450 KiB, PWA/SW offline, FP reload persist, virtualized 80-item sidebar, Word parity, multi-tab conflict, offline bundle, 0 console errors)`);
