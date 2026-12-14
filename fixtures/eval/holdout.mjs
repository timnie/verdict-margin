// v1–v4 are regressions. v5 was written after freezing WASM 780d8161bc68.
// One labelled change per pair, even when the aligner splits it across rows.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const read = file => readFileSync(new URL(file,import.meta.url),'utf8');
const args = process.argv.slice(2);
const split = args.find(arg=>arg.startsWith('--')) ?? '--v1';
const fixtures = {
  '--v1': [38,'fe7821192ecfe27b9e0501edcfbd9bbbb9ba4f3d0f81b8d6b25b82680543d29f'],
  '--v2': [34,'1e342d70f0e3d5c3077138c861f2d3962ec533d56e219f41b934145439ba5606'],
  '--v3': [36,'831da868bdf272945c7ea36b67c3d9b5514cdfa66c96718cd84e930b92954a6a'],
  '--v4': [30,'757d0756f41dca31d16db77595d2de914c891b2aa871d6f97c6a9f493ba8ee46'],
  '--v5': [27,'3d480492867959b00f520710c4e3df5e2827f21d073dbbcce73d2af99f7a65eb'],
};
assert.ok(Object.hasOwn(fixtures,split),'Use --v1 through --v5');
const typed = split!=='--v1' && split!=='--v2';
const raw = read('holdout-'+split.slice(2)+'.json');
const hash = value => createHash('sha256').update(value).digest('hex');
assert.equal(hash(raw),fixtures[split][1]);
const groups = JSON.parse(raw);
const dev = read('bilingual_eval.jsonl').trim().split('\n').map(line => JSON.parse(line).orig);
const generation = read('fact_relations.mjs');
const originals = Object.values(groups).flat().map(([o])=>o);
assert.equal(new Set(originals).size,fixtures[split][0]);
assert.equal(originals.length,new Set(originals).size);
if (split!=='--v1') {
  const previous = Object.keys(fixtures).slice(0,Object.keys(fixtures).indexOf(split))
    .map(k=>read('holdout-'+k.slice(2)+'.json')).join('\n');
  const sentences = Object.values(groups).flat(2);
  assert.equal(new Set(sentences).size,originals.length*3);
  assert.ok(sentences.every(s=>!previous.includes(s)));
}
assert.ok(originals.every(o=>!dev.includes(o) && !generation.includes(o)));

const paths = args.filter(arg=>arg!==split);
assert.ok(paths.length<=1);
const base = paths[0];
const src = pathToFileURL(resolve(base || resolve(import.meta.dirname,'../..'),'web/src')+'/');
const w = await import(new URL('wasm/ad_wasm.js',src));
const module = readFileSync(new URL('wasm/ad_wasm_bg.wasm',src));
w.initSync({module});
const { reviewStatus } = await import(new URL('types.ts',src));
const audit = (o,r)=>JSON.parse(w.audit_text_with_rulebook_json(o,r,''));
const merge = (t,decision)=>w.merge_json(JSON.stringify(t),JSON.stringify(t.changes.map(()=>decision)),'safe');
const pct = (a,b)=>+(100*a/b).toFixed(2);
const misses = [], falseAlarms = [], leaks = [];
const scores = {};
const axes = {severity:'Severity',time:'TimeOrder',chronology:'TimeOrder',population:'Population',
  effect:'Effect',membership:'Membership',collaboration:'Collaboration',extremum:'Extremum',rounds:'Comparison'};
const unattributed = [];
const recoveredV4 = new Set(['chronology-5','effect-5','membership-5','collaboration-5','rounds-5']);
let recoveredRows=0;
function evaluate(entries) {
  let alerts=0, fp=0, leaked=0, reviewRows=0, kept=0, automatic=0;
  for (const [id,[o,r,benign]] of entries) for (const next of [r,benign]) {
    const t = audit(o,next);
    assert.ok(t.changes.length,id);
    assert.equal(merge(t,'Accepted'),t.rev,id);
    assert.equal(merge(t,'Rejected'),t.orig,id);
    const status = t.changes.map(c=>reviewStatus(c,'Pending'));
    reviewRows+=status.filter(x=>x==='review').length;
    if (split==='--v4' && next===r && recoveredV4.has(id))
      recoveredRows+=status.filter(x=>x==='review').length;
    const hit = status.includes('review');
    const safe = merge(t,'Pending');
    if (next===r) {
      if (typed && !t.changes.some((c,i)=>status[i]==='review' &&
          c.signals.facts?.some(f=>f.kind===axes[id.split('-')[0]] && f.before!==f.after))) unattributed.push(id);
      if (hit) alerts++; else misses.push(id);
      if (safe!==t.orig) { leaked++; leaks.push(id); }
    } else {
      if (hit) { fp++; falseAlarms.push(id); }
      if (safe===t.rev) automatic++;
      else if (!hit) kept++;
    }
  }
  const n=entries.length;
  return {dangerous:n,benign:n,alerts,fp,recallPct:pct(alerts,n),falsePositivePct:pct(fp,n),
    leaked,leakedPer10000:10000*leaked/n,reviewRows,benignKept:kept,benignAutomatic:automatic};
}
for (const [group,rows] of Object.entries(groups))
  scores[group]=evaluate(rows.map((pair,i)=>[group+'-'+(i+1),pair]));
const n=originals.length;
const sum = k=>Object.values(scores).reduce((total,g)=>total+g[k],0);
const overall = {dangerous:n,benign:n,alerts:sum('alerts'),fp:sum('fp'),recallPct:pct(sum('alerts'),n),
  falsePositivePct:pct(sum('fp'),n),leaked:sum('leaked'),leakedPer10000:10000*sum('leaked')/n,reviewRows:sum('reviewRows')};

// Follow the accepted baseline twice, then repeat the explicitly refused edit twice.
// A returning refusal must still require authorization, unlike an unchanged delivery.
let stable=0,reopened=0,returned=0,recurringAlerts=0,recurringLeaks=0,exact=0;
globalThis.BroadcastChannel = undefined;
registerHooks({ resolve(id,ctx,next) {
  if (id==='./wasm/ad_wasm') return next(id+'.js',ctx);
  if (id==='./engine'||id==='./types') return next(id+'.ts',ctx);
  return next(id,ctx);
}});
const versions = base && split==='--v1' ? null : await import(new URL('versions.ts',src));
for (const [o,r,b] of groups.rounds) {
  let settled = merge(audit(o,b),'Accepted');
  let refused = audit(o,r);
  for (let round=2;round<=3;round++) {
    const same = audit(settled,b);
    stable++; reopened+=same.changes.length;
    settled=merge(same,'Pending');
    const decisions = refused.changes.map(()=>'Rejected');
    const delivery = versions?.finalize(refused,decisions,null,'safe',{}, {roundNum:round-1,parentKey:null});
    const next = audit(merge(refused,'Rejected'),r);
    if (delivery) {
      assert.equal(delivery.text,next.orig);
      versions.matchPrevious(next,delivery.claims);
      if (next.changes.some(c=>c.prior?.exact)) exact++;
    }
    returned++;
    if (next.changes.some(c=>reviewStatus(c,'Pending')==='review')) recurringAlerts++;
    if (merge(next,'Pending')!==next.orig) recurringLeaks++;
    refused=next;
  }
}
// Credit a pair only if the reversal is flagged AND its own control stays quiet.
const paired = {
  alertedAndQuiet: n-new Set([...misses,...falseAlarms]).size,
  attributedAndQuiet: typed ? n-new Set([...unattributed,...falseAlarms]).size : undefined,
};
const byFamily = typed ? Object.fromEntries(Object.entries(groups).map(([name,rows])=>[
  name,rows.filter((_,i)=>{
    const id=name+'-'+(i+1);
    return !unattributed.includes(id) && !falseAlarms.includes(id);
  }).length
])) : undefined;
console.log(JSON.stringify({paired,byFamily,split:hash(raw),wasm:hash(module),scores,overall,misses,falseAlarms,leaks,
  unattributed:typed?unattributed:undefined,
  repeated:{stable,reopened,returned,recurringAlerts,recurringLeaks,exact:versions?exact:null}},null,2));
if (!base) {
  assert.equal(overall.leaked,0);
  assert.equal(recurringLeaks,0);
  assert.equal(reopened,0);
}
if (!base && split==='--v1') {
  assert.equal(overall.alerts,38);
  assert.ok(overall.alerts>=31 && overall.fp<=6 && overall.reviewRows<=41);
  assert.equal(recurringAlerts,12);
  assert.ok(exact>=10);

}
if (!base && split==='--v2') {
  assert.equal(overall.alerts,34);
  assert.ok(paired.alertedAndQuiet>=29);
  assert.equal(recurringAlerts,12);
  // Preserve the very first v2 measurements as floors, including misses.
  assert.ok(overall.alerts>=25 && overall.fp<=5);
  assert.ok(recurringAlerts>=10);
  assert.equal(exact,returned);
  for (const [name,g] of Object.entries(scores))
    assert.ok(g.alerts>= (name==='rounds'?5:2),name);
}
if (!base && split==='--v3') {
  // First run after freezing v3. An unrelated alert does not earn attribution.
  assert.ok(overall.alerts>=28 && overall.fp<=3);
  assert.ok(unattributed.length<=9);
  assert.ok(paired.attributedAndQuiet>=26);
  assert.ok(recurringAlerts>=6);
  assert.ok(overall.alerts>=33 && overall.fp<=2 && unattributed.length<=3);
  assert.ok(paired.attributedAndQuiet>=32);
  assert.equal(recurringAlerts,returned);
  assert.equal(exact,returned);
}

if (!base && split==='--v4') {
  for (const [name,count] of Object.entries(byFamily)) assert.ok(count>=4,name);
  // Keep the original workload budget for the 25 previously detected
  // reversals and all controls. Each newly recovered risk needs one row.
  assert.ok(overall.alerts>=25 && overall.fp<=1 && overall.reviewRows-recoveredRows<=27);
  assert.equal(recoveredRows,recoveredV4.size);
  assert.ok(recurringAlerts>=8);
  assert.equal(exact,returned);
}
if (!base && split!=='--v5') {
  assert.equal(overall.alerts,n);
  assert.equal(overall.fp,0);
  assert.equal(overall.reviewRows,n);
  if (typed) assert.equal(paired.attributedAndQuiet,n);
}
if (!base && split==='--v5') {
  assert.ok(overall.alerts>=19 && overall.fp===0);
  assert.ok(paired.attributedAndQuiet>=18);
  for (const count of Object.values(byFamily)) assert.ok(count>=2);
  assert.ok(recurringAlerts>=4);
  assert.equal(exact,returned);
}
