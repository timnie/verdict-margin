import { projectDecision, resolveChangeText, typographyIds } from './types';
import initWasm, * as wasm from './wasm/ad_wasm';
import type {
  AtomicDelta, ByteSpan, Decision, DocumentTape, Locale, PendingPolicy, PersonalRulebook, RuleSignal,
  SavedRound, SkillFileHandle, SniperApplyResult, SniperBatch,
} from './types';

let wasmReady: Promise<unknown> | null = null;
let wasmLoaded = false;
const enc = new TextEncoder();
const dec = new TextDecoder();
const j = JSON.stringify;
const rbStr = (rb?: PersonalRulebook): string => (rb ? j(rb) : '');

export const isWasmReady = (): boolean => wasmLoaded;

export const ensureWasm = (): Promise<unknown> => (wasmReady ??= (() => {
  const b64 = (window as { __AD_WASM_B64?: string }).__AD_WASM_B64;
  if (!b64) return initWasm().then((res) => { wasmLoaded = true; return res; });
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
  wasmLoaded = true;
  return Promise.resolve(wasm.initSync({ module: bytes }));
})());

const nonemptyPair = (s: DocumentTape['segments'][number]) =>
  s.orig_span && s.rev_span && s.orig_span.start < s.orig_span.end && s.rev_span.start < s.rev_span.end;

export class Utf8TapeView {
  readonly variableGaps: boolean;
  // A plain verdict here only changes a nonempty span. Text, gaps and
  // exports are still resolved by the engine for every structural change.
  private readonly inlineOnly = new Map<number, number | null>();
  canPatchSpan(cid: number, decisions: Decision[]): boolean {
    const prev = this.inlineOnly.get(cid);
    return prev !== undefined && (prev === null || typeof decisions[prev] === 'string');
  }
  readonly origBytes: Uint8Array;
  readonly revBytes: Uint8Array;
  constructor(tape: DocumentTape) { this.origBytes = enc.encode(tape.orig); this.revBytes = enc.encode(tape.rev);
    this.variableGaps = this.orig(tape.tail_orig) !== this.rev(tape.tail_rev)
      || tape.segments.some((s) => !s.orig_span || !s.rev_span || this.orig(s.orig_gap) !== this.rev(s.rev_gap));
    if (!this.variableGaps) return;
    // A verdict selects subsequent unchanged gaps up to the next change.
    // The first verdict also selects the leading gaps. An empty predecessor
    // can carry a paragraph break, so never assume locality after a change.
    let stable = this.orig(tape.tail_orig) === this.rev(tape.tail_rev);
    for (let i=tape.segments.length-1; i>=0; i--) {
      const s = tape.segments[i];
      stable = stable && this.orig(s.orig_gap) === this.rev(s.rev_gap);
      if (s.change_id === null) continue;
      const prev = tape.segments[i-1];
      if (stable && nonemptyPair(s) && (prev?.change_id == null || nonemptyPair(prev))) {
        // An edited predecessor may be empty even with two nonempty spans.
        this.inlineOnly.set(s.change_id, prev?.change_id ?? null);
      }
      stable = true;
    }
    if (!stable) this.inlineOnly.delete(0);
  }
  private slice = (b: Uint8Array, s: ByteSpan | null): string => (!s || s.start >= s.end ? '' : dec.decode(b.subarray(s.start, s.end)));
  orig = (s: ByteSpan | null): string => this.slice(this.origBytes, s);
  rev = (s: ByteSpan | null): string => this.slice(this.revBytes, s);
}


let cachedSamples: Record<Locale, { orig: string; rev: string }> | null = null;
export const getSamplePairSync = (locale: Locale): { orig: string; rev: string } | null => cachedSamples?.[locale] ?? null;
export async function loadSamplePair(locale: Locale): Promise<{ orig: string; rev: string }> {
  if (!cachedSamples) {
    const { SAMPLES } = await import('./samples');
    cachedSamples = SAMPLES;
  }
  return cachedSamples[locale];
}

export const contentDigest = (data: string | Uint8Array): string =>
  wasm.content_digest(typeof data === 'string' ? enc.encode(data) : data);
export const docxPreview = (bytes: Uint8Array): string => wasm.docx_preview(bytes);
export const audit = (o: string | Uint8Array, r: string | Uint8Array, rb?: PersonalRulebook): DocumentTape =>
  JSON.parse(typeof o === 'string'
    ? typeof r === 'string'
      ? wasm.audit_text_with_rulebook_json(o, r, rbStr(rb))
      : wasm.audit_hybrid_text_docx_with_rulebook_json(o, r, rbStr(rb))
    : typeof r === 'string'
      ? wasm.audit_hybrid_docx_text_with_rulebook_json(o, r, rbStr(rb))
      : wasm.audit_docx_with_rulebook_json(o, r, rbStr(rb)));
export const reclassify = (t: DocumentTape, rb: PersonalRulebook): DocumentTape =>
  JSON.parse(wasm.reclassify_json(j(t), rbStr(rb)));
export const applyPartialRevert = (o: string, r: string, d: AtomicDelta[], ids: number[]): string => wasm.apply_partial_revert_json(o, r, j(d), j(ids));
export const rescanSentence = (o: string, e: string): RuleSignal => JSON.parse(wasm.rescan_sentence_json(o, e));
function decisionsJson(tape: DocumentTape, decisions: Decision[], policy: PendingPolicy | 'history'): string {
  let view: Utf8TapeView | undefined;
  return j(decisions.map((d,i) => {
    const projected = projectDecision(d, policy);
    if (typeof projected !== 'object' || !('PartialRevert' in projected) || !projected.edits) return projected;
    view ??= new Utf8TapeView(tape);
    const c = tape.changes[i];
    return { Edited: resolveChangeText(c, view.orig(c.orig), view.rev(c.rev), projected, applyPartialRevert) };
  }));
}
export const mergeDocument = (t: DocumentTape, d: Decision[], policy: PendingPolicy = 'safe'): string => wasm.merge_json(j(t), decisionsJson(t, d, policy), policy);

// One last preview per alignment. Rule changes create another tape, while
// restoration and folding can withdraw typography rights on the same tape.
const previews = new WeakMap<DocumentTape, { decisions: string; automatic: string; text: string }>();
export function resolvedGaps(t: DocumentTape, d: Decision[]): string[] {
  const decisions = decisionsJson(t, d, 'safe');
  const [gaps, text] = JSON.parse(wasm.resolved_layout_json(j(t), decisions));
  previews.set(t, { decisions, automatic: j(typographyIds(t)), text });
  return gaps;
}
export function textForStorageDigest(t: DocumentTape, d: Decision[]): string {
  const last = previews.get(t);
  const decisions = decisionsJson(t, d, 'safe');
  return last && last.decisions === decisions && last.automatic === j(typographyIds(t))
    ? last.text : wasm.merge_json(j(t), decisions, 'safe');
}
export function cleanDraft(tape: DocumentTape, decisions: Decision[], original: Uint8Array | null,
  policy: PendingPolicy, notes: Record<string,string>) {
  if (!original) return { text: mergeDocument(tape, decisions, policy), word: null };
  const draft = wasm.clean_draft(original, j(tape), decisionsJson(tape, decisions, policy), policy, j(notes));
  try {
    return { text: draft.take_text(), word: draft.take_word() };
  } finally {
    draft.free();
  }
}
export const exportDocx = (
  o: Uint8Array, t: DocumentTape, d: Decision[], tracked: boolean,
  policy: PendingPolicy = 'safe', approvedNotes: Record<string, string> = {},
): Uint8Array => (tracked
  ? wasm.patch_docx_tracked_bytes(o, j(t), decisionsJson(t, d, policy), policy, 'Verdict Margin', j(approvedNotes))
  : wasm.patch_docx_clean_bytes(o, j(t), decisionsJson(t, d, policy), policy, j(approvedNotes)));
export const exportFeedbackMd = (t: DocumentTape, d: Decision[], n: Record<number, string>, l: Locale): string => wasm.export_feedback_md_json(j(t), decisionsJson(t, d, 'history'), j(n), l);
export const recordRoundRulebook = (
  rb: PersonalRulebook, t: DocumentTape, prev: Decision[], d: Decision[], n: Record<number, string>,
): PersonalRulebook => JSON.parse(wasm.record_round_rulebook_json(j(rb), j(t), decisionsJson(t, prev, 'history'), decisionsJson(t, d, 'history'), j(n)));
export const exportSkillMdFromRulebook = (rb: PersonalRulebook, l: Locale): string => wasm.export_skill_md_from_rulebook_json(j(rb), l);
export const parseSkillMd = (md: string): PersonalRulebook => JSON.parse(wasm.parse_skill_md_json(md));
export const compileRevisionContract = (rb: PersonalRulebook, l: Locale): string => wasm.compile_revision_contract_json(j(rb), l);
export const pinBoundary = (rb: PersonalRulebook, text: string): PersonalRulebook => JSON.parse(wasm.pin_boundary_json(j(rb), text));
export const removeBoundary = (rb: PersonalRulebook, id: string): PersonalRulebook => JSON.parse(wasm.remove_boundary_json(j(rb), id));
export const recordFalsePositive = (rb: PersonalRulebook, t: DocumentTape, cid: number): PersonalRulebook =>
  JSON.parse(wasm.record_false_positive_json(j(rb), j(t), cid));
export const buildSniperBatch = (t: DocumentTape, rb: PersonalRulebook, l: Locale): SniperBatch =>
  JSON.parse(wasm.build_sniper_batch_json(j(t), j(rb), l));
export const applySniperResponse = (t: DocumentTape, rb: PersonalRulebook, raw: string): SniperApplyResult =>
  JSON.parse(wasm.apply_sniper_response_json(j(t), j(rb), raw));

export async function sha256Bytes(bytes: Uint8Array): Promise<string> {
  if (typeof crypto === 'undefined' || !crypto.subtle) {
    await ensureWasm();
    return contentDigest(bytes);
  }
  const buf = await crypto.subtle.digest('SHA-256', new Uint8Array(bytes));
  return Array.from(new Uint8Array(buf), (b) => b.toString(16).padStart(2, '0')).join('');
}

export const sha256Hex = (text: string): Promise<string> => sha256Bytes(enc.encode(text));

const TAB_ID = typeof crypto !== 'undefined' && 'randomUUID' in crypto
  ? crypto.randomUUID()
  : `tab-${Date.now()}-${Math.random().toString(36).slice(2)}`;

type PutRoundResult =
  | { ok: true; rev: number; record: SavedRound }
  | { ok: false; latestRev: number; latest: SavedRound };

interface TabSyncEvent {
  type: 'round-saved' | 'local-cleared';
  key?: string;
  rev?: number;
  tabId: string;
  ts: number;
}

const SYNC_CHANNEL_NAME = 'verdict-margin-sync';
const SYNC_STORAGE_KEY = 'vm-tab-sync';
const syncChannel = typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel(SYNC_CHANNEL_NAME) : null;

export function broadcastTabSync(ev: Omit<TabSyncEvent, 'tabId' | 'ts'>): void {
  const payload: TabSyncEvent = { ...ev, tabId: TAB_ID, ts: Date.now() };
  try { syncChannel?.postMessage(payload); } catch {}
  try { localStorage.setItem(SYNC_STORAGE_KEY, JSON.stringify(payload)); } catch {}
}

export function onTabSync(handler: (ev: TabSyncEvent) => void): () => void {
  const dispatch = (raw: unknown): void => {
    if (!raw || typeof raw !== 'object') return;
    const ev = raw as TabSyncEvent;
    if (ev.tabId && ev.tabId !== TAB_ID) handler(ev);
  };
  const onMsg = (e: MessageEvent): void => dispatch(e.data);
  const onStorage = (e: StorageEvent): void => {
    if (e.key !== SYNC_STORAGE_KEY || !e.newValue) return;
    try { dispatch(JSON.parse(e.newValue)); } catch {}
  };
  syncChannel?.addEventListener('message', onMsg);
  window.addEventListener('storage', onStorage);
  return () => {
    syncChannel?.removeEventListener('message', onMsg);
    window.removeEventListener('storage', onStorage);
  };
}

type StoreName = 'rounds' | 'meta' | 'blobs';
let cachedDbPromise: Promise<IDBDatabase | null> | null = null;
function openDb(): Promise<IDBDatabase | null> {
  if (cachedDbPromise) return cachedDbPromise;
  cachedDbPromise = new Promise((done) => {
    if (typeof indexedDB === 'undefined') { cachedDbPromise = null; return done(null); }
    try {
      const open = indexedDB.open('verdict-margin-db', 3);
      open.onupgradeneeded = () => { for (const n of ['rounds', 'meta', 'blobs']) if (!open.result.objectStoreNames.contains(n)) open.result.createObjectStore(n); };
      open.onerror = () => { cachedDbPromise = null; done(null); };
      open.onsuccess = () => {
        const idb = open.result;
        const reset = (): void => { cachedDbPromise = null; };
        idb.onclose = reset;
        idb.onversionchange = () => { idb.close(); reset(); };
        done(idb);
      };
    } catch { cachedDbPromise = null; done(null); }
  });
  return cachedDbPromise;
}

function withStore<T>(store: StoreName, mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T>): Promise<T | null> {
  return openDb().then((idb) => new Promise((done) => {
    if (!idb) return done(null);
    try {
      const req = run(idb.transaction(store, mode).objectStore(store));
      req.onsuccess = () => done(req.result ?? null);
      req.onerror = () => done(null);
    } catch { done(null); }
  }));
}

async function putRoundIfCurrent(
  key: string, expectedRev: number, build: (nextRev: number) => SavedRound,
): Promise<PutRoundResult | null> {
  const idb = await openDb();
  if (!idb) return null;
  return new Promise((done) => {
    try {
      const tx = idb.transaction('rounds', 'readwrite');
      const store = tx.objectStore('rounds');
      const getReq = store.get(key);
      let result: PutRoundResult | null = null;
      getReq.onerror = () => done(null);
      getReq.onsuccess = () => {
        const existing = getReq.result as SavedRound | undefined;
        const existingRev = existing?.rev ?? 0;
        if (existing && existingRev > expectedRev) {
          result = { ok: false, latestRev: existingRev, latest: existing };
          return;
        }
        const nextRev = existingRev + 1;
        const record: SavedRound = { ...build(nextRev), rev: nextRev, savedBy: TAB_ID };
        const putReq = store.put(record, key);
        putReq.onsuccess = () => { result = { ok: true, rev: nextRev, record }; };
        putReq.onerror = () => { result = null; };
      };
      tx.oncomplete = () => done(result);
      tx.onerror = () => done(null);
      tx.onabort = () => done(null);
    } catch { done(null); }
  });
}

async function patchRoundMergedHash(key: string, expectedRev: number, mergedHash: string): Promise<void> {
  const idb = await openDb();
  if (!idb) return;
  return new Promise((done) => {
    try {
      const tx = idb.transaction('rounds', 'readwrite');
      const store = tx.objectStore('rounds');
      const getReq = store.get(key);
      getReq.onsuccess = () => {
        const existing = getReq.result as SavedRound | undefined;
        if (existing && (existing.rev ?? 0) === expectedRev && existing.mergedHash !== mergedHash) {
          store.put({ ...existing, mergedHash }, key);
        }
      };
      tx.oncomplete = () => done();
      tx.onerror = () => done();
      tx.onabort = () => done();
    } catch { done(); }
  });
}

export const db = {
  get: <T>(s: StoreName, k: string): Promise<T | null> => withStore<T>(s, 'readonly', (o) => o.get(k)),
  all: <T>(s: StoreName): Promise<T[] | null> => withStore<T[]>(s, 'readonly', (o) => o.getAll()),
  put: (s: StoreName, k: string, v: unknown): Promise<unknown> => withStore(s, 'readwrite', (o) => o.put(v, k)),
  putRoundIfCurrent,
  patchRoundMergedHash,
  del: (s: StoreName, k: string): Promise<unknown> => withStore(s, 'readwrite', (o) => o.delete(k)),
  clear: (s: StoreName): Promise<unknown> => withStore(s, 'readwrite', (o) => o.clear()),
};

async function writeSkill(handle: SkillFileHandle, rb: PersonalRulebook, locale: Locale): Promise<boolean> {
  try {
    if (handle.queryPermission && (await handle.queryPermission({ mode: 'readwrite' })) !== 'granted') return false;
    const w = await handle.createWritable();
    await w.write(exportSkillMdFromRulebook(rb, locale));
    await w.close();
    return true;
  } catch { return false; }
}

export async function bindSkillFile(rb: PersonalRulebook, locale: Locale): Promise<string | null> {
  if (!window.showSaveFilePicker) return null;
  try {
    const handle = await window.showSaveFilePicker({ suggestedName: 'SKILL.md', types: [{ description: 'Markdown', accept: { 'text/markdown': ['.md'] } }] });
    await db.put('meta', 'skillHandle', handle);
    await writeSkill(handle, rb, locale);
    return handle.name;
  } catch { return null; }
}

export const syncSkillFile = async (rb: PersonalRulebook, locale: Locale): Promise<boolean> => {
  const handle = await db.get<SkillFileHandle>('meta', 'skillHandle');
  return handle ? writeSkill(handle, rb, locale) : false;
};
