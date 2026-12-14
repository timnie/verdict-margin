import { alignmentKeys, restoreChoices } from '../../web/src/anchors.ts';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  initSync,
  reclassify_json,
  apply_partial_revert_json,
  audit_docx_with_rulebook_json,
  audit_text_with_rulebook_json,
  merge_json, resolved_layout_json,
  patch_docx_clean_bytes,
} from '../../web/src/wasm/ad_wasm.js';
import { confirmedWording, resolveChangeText, pendingWording, restrictRestoredProofs, typographyIds } from '../../web/src/types.ts';

const wasmBytes = readFileSync(new URL('../../web/src/wasm/ad_wasm_bg.wasm', import.meta.url));
initSync({ module: wasmBytes });

const enc = new TextEncoder();
const dec = new TextDecoder();
const sliceUtf8 = (bytes, span) => (!span || span.start >= span.end ? '' : dec.decode(bytes.subarray(span.start, span.end)));
const applyPartial = (o, r, d, ids) => apply_partial_revert_json(o, r, JSON.stringify(d), JSON.stringify(ids));

function verifyPreviewMatchesSafeMerge(label, tape, decisions) {
  const origBytes = enc.encode(tape.orig);
  const revBytes = enc.encode(tape.rev);
  const merged = merge_json(JSON.stringify(tape), JSON.stringify(decisions), 'safe');

  const [gaps, text] = JSON.parse(resolved_layout_json(JSON.stringify(tape), JSON.stringify(decisions)));
  assert.equal(text, merged, label);
  assert.equal(gaps.length, tape.segments.length + 1);
  let out = '';
  for (const [i, seg] of tape.segments.entries()) {
    out += gaps[i];
    const c = tape.changes[seg.change_id];
    out += c ? resolveChangeText(c, sliceUtf8(origBytes, c.orig), sliceUtf8(revBytes, c.rev), decisions[c.id], applyPartial)
      : sliceUtf8(origBytes, seg.orig_span);
  }
  out += gaps.at(-1);
  assert.equal(out, merged, `${label}: TS resolveChangeText output diverged from Rust SafeDefault merge`);
  return merged;
}

// 1. All risk tiers, sniper_folded, short <6-char standalone inserts, and all 5 Decision variants.
const synthOrig = [
  '本章考察居民阅读习惯。',
  '问卷共回收有效样本 412 份，结果可能与到馆频率相关。',
  '本研究发现两者正相关。',
  '该方案在试点阶段运行平稳。',
  '监测台账记录表明，该分流机制在冬季供暖时段有效平抑了峰谷差。',
].join('\n\n');

const synthRev = [
  '本章系统考察居民阅读习惯。',
  '问卷共回收有效样本 421 份，结果直接导致到馆频率提升。',
  '本研究发现两者正相关。并非如此。',
  '该方案已经得到实现。',
  '监测台账记录表明，该分流机制在全年各季运行周期有效平抑了峰谷差。',
  '值得注意的是，本研究具有重要的理论意义。',
].join('\n\n');

const synthTape = JSON.parse(audit_text_with_rulebook_json(synthOrig, synthRev, ''));
// Simulate an AI-folded item (sniper_folded = true, tier = SurfaceCopyedit) to ensure BOTH preview & merge keep original!
const rewriteIdx = synthTape.changes.findIndex((c) => c.signals.primary_kind === 'SubstantiveRewrite');
assert.ok(rewriteIdx >= 0, 'expected a SubstantiveRewrite candidate');
synthTape.changes[rewriteIdx].signals.tier = 'SurfaceCopyedit';
synthTape.changes[rewriteIdx].signals.sniper_folded = true;

// All Pending
const pendingAll = synthTape.changes.map(() => 'Pending');
const pendingMerged = verifyPreviewMatchesSafeMerge('synth-all-pending', synthTape, pendingAll);
assert.ok(pendingMerged.includes('本章考察'), 'unproven wording must stay original');
const proof = JSON.parse(audit_text_with_rulebook_json('The  result holds.', 'The result holds.', ''));
assert.equal(verifyPreviewMatchesSafeMerge('typography', proof, ['Pending']), proof.rev);
const restored = structuredClone(proof);
restrictRestoredProofs(restored, typographyIds(proof));
assert.equal(verifyPreviewMatchesSafeMerge('restored proof', restored, ['Pending']), proof.rev);
restrictRestoredProofs(restored);
assert.equal(verifyPreviewMatchesSafeMerge('old round', restored, ['Pending']), proof.orig);
assert.equal(verifyPreviewMatchesSafeMerge('old round accepted', restored, ['Accepted']), proof.rev);
const gapsOnly = JSON.parse(audit_text_with_rulebook_json('Title.\n\nThe  result holds.', 'Title.\n\n\nThe result holds.', ''));
assert.equal(verifyPreviewMatchesSafeMerge('changed paragraph gaps', gapsOnly, ['Pending']), gapsOnly.orig);
delete proof.changes[0].signals.adoption;
assert.equal(verifyPreviewMatchesSafeMerge('legacy', proof, ['Pending']), proof.orig);
assert.equal(verifyPreviewMatchesSafeMerge('legacy author', proof, ['Accepted']), proof.rev);
assert.equal(pendingWording(proof.changes[0], 'Pending'), false);
assert.equal(pendingWording(synthTape.changes[rewriteIdx], 'Pending'), false);
assert.ok(pendingMerged.includes('412') && !pendingMerged.includes('421'), 'Pending Tier-1 number must keep 412');
assert.ok(!pendingMerged.includes('并非如此'), 'Pending <6-char negation insert must NOT leak');
assert.ok(!pendingMerged.includes('已经得到实现'), 'Pending standalone insert must NOT leak');
assert.ok(!pendingMerged.includes('值得注意的是'), 'Pending Tier-2 slop must NOT leak');
assert.ok(pendingMerged.includes('冬季供暖时段') && !pendingMerged.includes('全年各季'), 'Pending sniper_folded item must keep original');

// Batch scope is fixed at confirmation, and one undo restores the previous outputs.
const wording = JSON.parse(audit_text_with_rulebook_json(
  '第一章考察居民阅读习惯。\n\n第二章考察居民饮食习惯。\n\n第三章考察居民出行习惯。\n\n剂量为5 mg。\n\nThe  result holds.',
  '第一章系统考察居民阅读习惯。\n\n第二章系统考察居民饮食习惯。\n\n第三章系统考察居民出行习惯。\n\n剂量为5 g。\n\nThe result holds.', ''));
const prior = ['Rejected', 'Pending', 'Pending', 'Pending', 'Pending'];
const previous = verifyPreviewMatchesSafeMerge('before batch', wording, prior);
assert.deepEqual(await confirmedWording(wording, prior, async () => false), []);
const stale = [...prior];
assert.deepEqual(await confirmedWording(wording, stale, async () => { stale[1] = 'Rejected'; return true; }), []);
const ids = await confirmedWording(wording, prior, async (count) => count === 2);
assert.deepEqual(ids, [1, 2]);
const accepted = prior.map((d, i) => ids.includes(i) ? 'Accepted' : d);
const approved = verifyPreviewMatchesSafeMerge('after batch', wording, accepted);
assert.equal(approved, previous.replace('第二章考察', '第二章系统考察').replace('第三章考察', '第三章系统考察'));
assert.equal(verifyPreviewMatchesSafeMerge('undo batch', wording, prior), previous);
assert.equal(merge_json(JSON.stringify(wording), JSON.stringify(prior), 'revised'), wording.rev.replace('第一章系统考察', '第一章考察'));
for (const d of ['Accepted', 'Rejected', { Edited: 'x' }, { PartialRevert: [0] }]) assert.equal(pendingWording(wording.changes[1], d), false);
wording.changes[1].signals.sniper_folded = true;
assert.deepEqual(await confirmedWording(wording, prior, async () => true), [2]);

// Mixed decisions: Accepted, Rejected, PartialRevert, Edited, Pending
const mixed = synthTape.changes.map(() => 'Pending');
mixed[1] = 'Accepted';
mixed[2] = 'Rejected';
if (synthTape.changes[1].signals.deltas.length > 0) {
  const partialDecs = [...mixed];
  partialDecs[1] = { PartialRevert: [0] };
  verifyPreviewMatchesSafeMerge('synth-partial-revert', synthTape, partialDecs);
}
mixed[0] = { Edited: '本章手动定稿考察居民阅读习惯。' };
verifyPreviewMatchesSafeMerge('synth-mixed', synthTape, mixed);

// 2. Real 50k .docx pair: Pending -> Accepted -> Undo (Pending) parity between TS preview and patched .docx!
const origDocx = new Uint8Array(readFileSync(new URL('../generated/doc_50k_orig.docx', import.meta.url)));
const revDocx = new Uint8Array(readFileSync(new URL('../generated/doc_50k_rev.docx', import.meta.url)));
const docxTape = JSON.parse(audit_docx_with_rulebook_json(origDocx, revDocx, ''));
const target = docxTape.changes.find((c) => c.signals.tier === 'SemanticRisk' && c.signals.primary_kind === 'NumberChanged');
assert.ok(target, 'expected a SemanticRisk NumberChanged item in doc_50k');
const origBytes50 = enc.encode(docxTape.orig);
const revBytes50 = enc.encode(docxTape.rev);
const targetOrig = sliceUtf8(origBytes50, target.orig);
const targetRev = sliceUtf8(revBytes50, target.rev);

const countOf = (hay, needle) => (needle ? hay.split(needle).length - 1 : 0);
const baseOrigCount = countOf(docxTape.orig, targetOrig);
const baseRevCount = countOf(docxTape.orig, targetRev);

for (const [stateName, decVal, expectPreview, expectOrigCount, expectRevCount] of [
  ['Pending', 'Pending', targetOrig, baseOrigCount, baseRevCount],
  ['Accepted', 'Accepted', targetRev, baseOrigCount - 1, baseRevCount + 1],
  ['Undo->Pending', 'Pending', targetOrig, baseOrigCount, baseRevCount],
]) {
  const decs = docxTape.changes.map(() => 'Pending');
  decs[target.id] = decVal;
  const merged = verifyPreviewMatchesSafeMerge(`docx50k-${stateName}`, docxTape, decs);
  const preview = resolveChangeText(target, targetOrig, targetRev, decVal, applyPartial, false);
  assert.equal(preview, expectPreview, `docx50k ${stateName} preview mismatch`);
  const cleanBytes = patch_docx_clean_bytes(origDocx, JSON.stringify(docxTape), JSON.stringify(decs), 'safe', '{}');
  const extracted = JSON.parse(audit_docx_with_rulebook_json(cleanBytes, cleanBytes, '')).orig;
  assert.equal(countOf(extracted, targetOrig), expectOrigCount, `docx50k ${stateName} orig count mismatch`);
  assert.equal(countOf(extracted, targetRev), expectRevCount, `docx50k ${stateName} rev count mismatch`);
  assert.equal(extracted, merged, `docx50k ${stateName} patched .docx text diverged from SafeDefault merge`);
}

console.log(`Preview vs SafeDefault Export Parity: PASS (synth + sniper_folded + <6-char inserts + 50k .docx Pending/Accepted/Undo, ${docxTape.changes.length} changes checked)`);

// Same document pair, different alignment order and cardinality. IDs are deliberately reassigned.
let seed = 8128;
const random = n => ((seed = (1664525 * seed + 1013904223) >>> 0) % n);
for (let trial = 0; trial < 80; trial++) {
  const lines = Array.from({length: 4 + random(6)}, () => '第' + random(3) + '组样本共412例。');
  const orig = lines.join('\n\n'), rev = orig.replaceAll('412','421');
  const raw = audit_text_with_rulebook_json(orig,rev,'');
  const before = JSON.parse(raw);
  const rb = JSON.stringify({rejected_claims:[{kind:'NumberChanged',orig:'412',rev:'421'}]});
  const classified = JSON.parse(reclassify_json(raw,rb));
  assert.deepEqual(classified,JSON.parse(audit_text_with_rulebook_json(orig,rev,rb)));
  assert.ok(classified.changes.some(c=>c.signals.reverted_before));
  const keys = alignmentKeys(before);
  const decisions = keys.map((_,i)=>i%2 ? {Edited:'author '+i} : {PartialRevert:[0],pending:[0]});
  const saved = {origText:orig,revText:rev,alignmentKeys:keys,decisions,
    recordedDecisions:keys.map((_,i)=>i%2?'Rejected':'Accepted'),
    notes:Object.fromEntries(keys.map((_,i)=>[i,'note '+i])),allowedOnce:[0]};
  const restore = (t, source=saved) => restoreChoices(t,alignmentKeys(t),source);
  assert.deepEqual(restore(classified).decisions,decisions);
  const order = keys.map((_,i)=>i).reverse();
  if (trial%2) order.splice(random(order.length),1);
  const shuffled = {...before,changes:order.map((i,id)=>({...before.changes[i],id}))};
  const result = restore(shuffled);
  order.forEach((i,id)=>{
    assert.deepEqual(result.decisions[id],decisions[i]);
    assert.equal(result.recordedDecisions[id],saved.recordedDecisions[i]);
    assert.equal(result.allowedOnce.has(id),i===0);
    assert.equal(result.notes[id],saved.notes[i]);
  });
  const pending = t => {
    const r = restore(t);
    assert.ok(r.decisions.every(d=>d==='Pending') && r.recordedDecisions.every(d=>d==='Pending'));
    assert.deepEqual(r.notes,{});
    assert.equal(r.allowedOnce.size,0);
  };
  const at = random(lines.length);
  const inserted = [...lines];
  inserted.splice(at,0,lines[at]);
  for (const changed of [inserted.join('\n\n'),lines.filter((_,i)=>i!==at).join('\n\n'),
    orig.replace('\n\n',''),orig.replace('组','班'), '上下文。'+orig]) {
    pending(JSON.parse(audit_text_with_rulebook_json(changed,changed.replaceAll('412','421'),'')));
  }
  pending({...before,rev:rev.replace('421','422')});
  const first = before.changes[0];
  pending({...before,changes:[first,first]});
  pending({...before,changes:[{...first,signals:{...first.signals,deltas:[]}}]});
  assert.equal(restore(before,{...saved,alignmentKeys:[keys[0],keys[0]]}).decisions[0],'Pending');
  assert.equal(restore(before,{...saved,alignmentKeys:undefined}).decisions[0],'Pending');
}
console.log('Exact alignment and rule-only parity: PASS (80 seeded trials)');
