import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { makeDocx } from './docx.mjs';
import { initSync } from '../src/wasm/ad_wasm.js';
import { alignmentKeys, restoreChoices } from '../src/anchors.ts';
const restoreDecisions = (saved,tape) => restoreChoices(tape,alignmentKeys(tape),saved).decisions;
import { editFragment, toggleKeep, pendingParts, partialChoice, resolveChangeText } from '../src/types.ts';

initSync({ module: readFileSync(new URL('../src/wasm/ad_wasm_bg.wasm', import.meta.url)) });
globalThis.BroadcastChannel = undefined;
registerHooks({ resolve(id, ctx, next) {
  if (id === './wasm/ad_wasm') return next(id + '.js',ctx);
  if (id === './engine' || id === './types') return next(id + '.ts',ctx);
  return next(id,ctx);
}});
const { finalize, matchPrevious, baselineChoices, newCombinationRisks } = await import('../src/versions.ts');
const { audit, Utf8TapeView, mergeDocument, resolvedGaps, textForStorageDigest, docxPreview, applyPartialRevert, exportDocx, exportFeedbackMd, recordRoundRulebook } = await import('../src/engine.ts');
const temp = mkdtempSync(join(tmpdir(), 'versions-'));
const doc = (name, body, note) => {
  const path = join(temp,name+'.docx');
  makeDocx(path, body, note);
  return new Uint8Array(readFileSync(path));
};
const xml = (bytes, part) => {
  const path = join(temp,'out.docx');
  writeFileSync(path,bytes);
  return execFileSync('unzip',['-p',path,'word/'+part+'.xml'],{ encoding:'utf8' });
};
try {
  // Validate the render shortcut against the WASM layout oracle with mixed
  // predecessors, insertions, deletions, paragraph gaps and an edited neighbor.
  let seed=7312, checked=0;
  const rand=n=>((seed=Math.imul(seed,1664525)+1013904223>>>0)%n);
  for (let trial=0;trial<100;trial++) {
    const source=Array.from({length:10},(_,i)=>'区域'+i+'。样本为'+(i+30)+'例。');
    const target=source.map(s=>s.replace(/(\d+)例/,(_,v)=>Number(v)+3+'例'));
    target.splice(rand(9),1);
    target.splice(rand(9),0,'补充随访登记情况。');
    const t=audit(source.join('\n\n'),target.join(trial%2?'\n\n':''));
    const view=new Utf8TapeView(t);
    const d=t.changes.map(()=>'Pending');
    const originalGaps=[...t.segments.map(s=>view.orig(s.orig_gap)),view.orig(t.tail_orig)];
    assert.deepEqual(resolvedGaps(t,d),originalGaps);
    for (const c of t.changes) {
      if (view.canPatchSpan(c.id,d) && rand(3)) continue;
      d[c.id]=['Rejected','Accepted',{Edited:''},'Pending'][rand(4)];
    }
    const gaps=resolvedGaps(t,d);
    for (const {id:i} of t.changes) {
      if (!view.canPatchSpan(i,d) || typeof d[i]==='object') continue;
      d[i]='Accepted';
      checked++;
      assert.deepEqual(resolvedGaps(t,d),gaps);
    }
    assert.equal(textForStorageDigest(t,d),mergeDocument(t,d));
  }
  assert.ok(checked>100);
  console.log('WASM gap comparisons:',checked);
  const original = '结果为68.4%，尚不足以推断因果关系。';
  const revised = '结果为74.2%，足以证明因果关系。';
  const combined = '结果为74.2%，尚不足以推断因果关系。';
  const o = doc('o',original,'旧注'), r = doc('r',revised,'新注');
  const tape = audit(o,r);
  const spaced = audit('The  result holds.', 'The result holds.');
  const choices = ['Pending'];
  resolvedGaps(spaced, choices);
  assert.equal(textForStorageDigest(spaced, choices), spaced.rev);
  choices[0] = 'Rejected';
  assert.equal(textForStorageDigest(spaced, choices), spaced.orig);
  choices[0] = 'Pending';
  spaced.changes[0].signals.sniper_folded = true;
  assert.equal(textForStorageDigest(spaced, choices), spaced.orig);
  spaced.changes[0].signals.sniper_folded = false;
  delete spaced.changes[0].signals.adoption;
  assert.equal(textForStorageDigest(spaced, choices), spaced.orig);
  const c = tape.changes[0];
  const note = tape.structural_changes[0];
  const mixed = partialChoice('Pending',[1],2);
  const kept = { ...mixed, pending: [] };
  const keepOnly = toggleKeep('Pending',1,2);
  assert.equal(finalize(tape,[keepOnly],o,'safe',{}).text,original);
  assert.equal(finalize(tape,[keepOnly],o,'revised',{}).text,combined);
  assert.equal(toggleKeep(keepOnly,1,2),'Pending');
  assert.equal(toggleKeep(keepOnly,0,2),'Rejected');
  assert.deepEqual(partialChoice(keepOnly,[1],2),kept);
  assert.deepEqual(toggleKeep(kept,1,2),mixed);
  const saved = { origText: tape.orig, revText: tape.rev, decisions: [{ PartialRevert:[1] }] };
  const legacy = restoreChoices(tape,alignmentKeys(tape),saved);
  assert.deepEqual(legacy.decisions,['Pending']);
  assert.deepEqual(legacy.history[0].decisions,saved.decisions);
  saved.alignmentKeys = alignmentKeys(tape);
  assert.deepEqual(restoreDecisions(saved,tape),[mixed]);
  assert.deepEqual(restoreDecisions({...saved,decisions:[{PartialRevert:[1],pending:[0]}]},tape),['Pending']);
  assert.deepEqual(restoreDecisions({...saved,alignmentKeys:['wrong']},tape),['Pending']);
  assert.deepEqual(restoreDecisions({...saved,alignmentKeys:alignmentKeys(tape),decisions:[kept]},tape),[kept]);
  assert.equal(pendingParts(mixed,c),1);
  assert.equal(pendingParts(kept,c),0);
  const rb = { terms:{}, rejected_claims:[], custom_notes:[] };
  assert.deepEqual(recordRoundRulebook(rb,tape,['Pending'],[mixed],{}).rejected_claims,[]);
  assert.equal(recordRoundRulebook(rb,tape,['Pending'],[kept],{}).rejected_claims.length,1);
  const feedback = exportFeedbackMd(tape,[kept],{},'zh-CN');
  assert.ok(feedback.includes('足以证明') && !feedback.includes('74.2%'));
  const swap = audit('甲组为10%，乙组为20%。','甲组为20%，乙组为10%。');
  const duplicate = finalize(swap,[mixed],null,'safe',{});
  assert.equal(duplicate.text,'甲组为20%，乙组为20%。');
  assert.ok(newCombinationRisks(swap.changes[0],swap.orig,duplicate.text).includes('NumberChanged'));
  assert.deepEqual(duplicate.decisions,[mixed]);
  const both = audit('甲组为10%，乙组为20%。','甲组为30%，乙组为40%。');
  assert.deepEqual(newCombinationRisks(both.changes[0],both.orig,'甲组为30%，乙组为20%。'),[]);
  assert.ok(newCombinationRisks(both.changes[0],both.orig,'甲组为40%，乙组为30%。').includes('RelationChanged'));
  assert.ok(newCombinationRisks(both.changes[0],both.orig,'甲组为50%，乙组为20%。').includes('NumberChanged'));
  const many = audit('甲组可能达到68.4%，尚不足以推断因果关系。','乙组必然达到74.2%，足以证明因果关系。');
  const decision4 = { PartialRevert:[1,3], pending:[1] };
  const v4 = finalize(many,[decision4],null,'safe',{});
  assert.equal(v4.text,'乙组可能达到74.2%，尚不足以推断因果关系。');
  assert.deepEqual(v4.claims[0].rejected,['足以证明']);
  assert.equal(finalize(many,[decision4],null,'revised',{}).text,'乙组必然达到74.2%，尚不足以推断因果关系。');
  const stillOpen = audit(v4.text, many.rev);
  matchPrevious(stillOpen,v4.claims);
  assert.equal(stillOpen.changes[0].prior.exact,false);
  assert.deepEqual(restoreDecisions({...saved,origText:many.orig,revText:many.rev},many),['Pending']);
  for (const [decision,safe,opt] of [['Pending',original,revised],['Rejected',original,original],
    ['Accepted',revised,revised],[mixed,combined,revised],[kept,combined,combined],[{Edited:'作者改写。'},'作者改写。','作者改写。']]) {
    assert.equal(resolveChangeText(c,original,revised,decision,applyPartialRevert),safe);
    for (const policy of ['safe','revised']) for (const approve of [false,true]) {
      const notes = approve ? { [note.id]:note.rev_text } : {};
      const version = structuredClone(finalize(tape,[decision],o,policy,notes));
      const expected = policy === 'safe' ? safe : opt;
      assert.equal(version.text,expected);
      const digest = value => createHash('sha256').update(value).digest('hex');
      assert.equal(version.textDigest,digest(expected));
      assert.equal(version.wordDigest,digest(version.word));
      assert.deepEqual(version.decisions,[decision]);
      const tracked = exportDocx(o,tape,version.decisions,true,version.policy,version.notes);
      if (expected !== original) {
        const body = xml(tracked,'document');
        assert.match(body,/<w:ins /);
        assert.match(body,/<w:del /);
        const before = body.replace(/<w:ins [^>]*>[\s\S]*?<\/w:ins>/g,'');
        assert.equal([...before.matchAll(/<w:(?:t|delText)(?: [^>]*)?>(.*?)<\/w:/g)].map(m => m[1]).join(''),original);
      }
      for (const bytes of [version.word,tracked]) {
        assert.equal(docxPreview(bytes),expected);
        assert.equal(audit(bytes,bytes).orig,expected);
        assert.equal([...xml(bytes,'footnotes').matchAll(/<w:t(?: [^>]*)?>(.*?)<\/w:t>/g)].map(m => m[1]).join(''),approve ? '新注':'旧注');
      }
      const working = { tape, decisions:[decision], approvedNotes:notes, delivery:version };
      const [base, other] = baselineChoices(working, () => assert.fail('recomputed delivered Word'));
      assert.equal(other,undefined);
      assert.equal(base,version);
      const second = audit(base.word,doc('second',expected,approve ? '新注':'旧注'));
      assert.equal(second.changes.length,0);
      assert.equal(second.structural_changes?.length ?? 0,0);
      assert.equal(version.claims.length,Number(decision === kept || decision === 'Rejected'));
    }
  }
  const authored = editFragment('Pending',0,'70.5%',2);
  const savedEdited = {...saved,decisions:[authored]};
  assert.deepEqual(restoreDecisions(savedEdited,tape),[authored]);
  assert.equal(pendingParts(authored,c),1);
  for (const policy of ['safe','revised']) {
    const version = finalize(tape,[authored],o,policy,{}, {roundNum:2,parentKey:'parent'},rb);
    assert.equal(version.origin.roundNum,2);
    assert.equal(version.origin.parentKey,'parent');
    assert.equal(version.origin.rules,createHash('sha256').update(JSON.stringify(rb)).digest('hex'));
    const expected = (policy==='safe'?original:revised).replace(/68.4%|74.2%/,'70.5%');
    assert.equal(version.text,expected);
    for (const bytes of [version.word,exportDocx(o,tape,[authored],true,policy,{})]) assert.equal(docxPreview(bytes),expected);
    assert.deepEqual(version.claims,[]);
  }
  const locked=toggleKeep(authored,1,2);
  const lockedResult=finalize(tape,[locked],o,'revised',{});
  assert.equal(lockedResult.text,original.replace('68.4%','70.5%'));
  assert.equal(lockedResult.claims[0].refusedText,revised.replace('74.2%','70.5%'));
  assert.deepEqual(lockedResult.claims[0].rejected,['足以证明']);
  assert.equal(finalize(tape,[partialChoice(locked,[],2)],o,'safe',{}).text,revised.replace('74.2%','70.5%'));
  const proof = audit('The  result holds.', 'The result holds.');
  const last = finalize(proof,['Pending'],null,'safe',{});
  assert.equal(last.text,proof.rev);
  proof.changes[0].signals.adoption = null;
  const withdrawn = baselineChoices({ tape:proof, decisions:['Pending'], approvedNotes:{}, delivery:last },
    () => finalize(proof,['Pending'],null,'safe',{}));
  assert.deepEqual(withdrawn.map(v => v.text), [proof.rev,proof.orig]);
  const sent = finalize(tape,[mixed],o,'revised',{});
  const changed = { tape, decisions:[kept], approvedNotes:{}, delivery:sent };
  const fork = baselineChoices(changed, () => finalize(tape,[kept],o,'safe',{}));
  assert.deepEqual(fork.map(v => audit(v.word,v.word).orig),[revised,combined]);
  const updatedNotes = { [note.id]:note.rev_text };
  const two = baselineChoices({...changed,approvedNotes:updatedNotes}, () => finalize(tape,['Accepted'],o,'safe',updatedNotes));
  assert.equal(two.length,2);
  assert.deepEqual(two.map(v => v.notes),[{},updatedNotes]);
  const a = '相关性尚不足以推断因果关系。', b = '证明了因果关系。', paraphrase = '证实两者存在因果联系。';
  const first = audit(a,b);
  const delivered = finalize(first,['Rejected'],null,'safe',{});
  for (const [orig,rev,exact] of [[a,b,true],[a,paraphrase,false],[a+'\n\n背景。',b+'\n\n背景。',false],
    [a+'\n\n'+a,b+'\n\n'+a,false]]) {
    const next = audit(orig,rev);
    matchPrevious(next, delivered.claims);
    assert.equal(next.changes[0].prior?.exact,exact);
    assert.equal(next.changes[0].prior.claim.received,b);
    assert.equal(finalize(next,['Accepted'],null,'safe',{}).text,rev);
    assert.equal(finalize(next,['Pending'],null,'safe',{}).claims.length,0);
  }
  const shared = '随访资料已核对。'.repeat(15);
  const withContext = (who,claim) => who + shared + '\n\n' + claim;
  const oldContext = audit(withContext('成年患者。',a),withContext('成年患者。',b));
  const deliveredOld = finalize(oldContext,['Rejected'],null,'safe',{});
  const differsBeyond60 = audit(deliveredOld.text,withContext('所有患者。',b));
  matchPrevious(differsBeyond60,deliveredOld.claims);
  const conflict = differsBeyond60.changes.find(c=>c.prior);
  assert.equal(conflict.prior.contextChanged,true);
  assert.equal(conflict.prior.exact,false);
  const refusedSwap = finalize(swap,['Rejected'],null,'safe',{});
  const repeatBinding = audit(swap.orig,swap.rev.replace('，','；'));
  matchPrevious(repeatBinding,refusedSwap.claims);
  assert.equal(repeatBinding.changes[0].prior.exact,false);
  assert.equal(repeatBinding.changes[0].prior.claim.facts[0].kind,'Binding');
  const r1 = doc('claim',a), returned = doc('returned',b);
  const history = finalize(audit(r1,returned),['Rejected'],r1,'safe',{});
  const r2 = audit(history.word,doc('paraphrase',paraphrase));
  matchPrevious(r2,history.claims);
  assert.equal(r2.changes[0].prior.exact,false);
  assert.equal(r2.changes[0].prior.claim.settled,a);
  const accepted = finalize(r2,['Accepted'],history.word,'safe',{});
  assert.equal(audit(accepted.word,accepted.word).orig,paraphrase);
  assert.equal(audit(accepted.word,accepted.word).changes.length,0);
  assert.equal(accepted.claims.length,0);
  const unchangedText = Array.from({length:20},(_,i)=>'此前已核对第'+i+'项。').join('\n\n');
  const changedText = unchangedText.replaceAll('已核对','已确认');
  const initial=audit(unchangedText,changedText);
  const deliveredBatch=finalize(initial,initial.changes.map(()=>'Accepted'),null,'safe',{});
  const nextBatch=audit(deliveredBatch.text,changedText+'\n\n新增结果为26例。');
  assert.equal(initial.changes.length,20);
  assert.equal(nextBatch.changes.length,1);
  console.log('R2 synthetic: 20 settled, 0 reopened, 1 new');
  console.log('PASS: 24 clean + 24 tracked Word outputs, notes, R2 reimport, migration, four history contexts');
} finally { rmSync(temp,{recursive:true,force:true}); }
