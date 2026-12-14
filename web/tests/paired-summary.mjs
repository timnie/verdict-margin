// Validate balance and report medians without dropping slow trials.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const [manifest,...rows]=readFileSync(process.argv[2],'utf8').trim().split('\n').map(s=>JSON.parse(s));
assert.ok(manifest.orig && manifest.rev && manifest.before!==manifest.after);
assert.equal(new Set(rows.map(r=>r.browser)).size,1);
const rounds=rows.length/12;
assert.ok(Number.isInteger(rounds)&&rounds>=2&&rounds%2===0);
const modes=['desktop','scaled125','touch'];
for(let i=1;i<=rounds;i++) for(const mode of modes) for(const theme of ['light','dark']) {
  const pair=rows.filter(r=>r.mode===mode&&r.round===i&&r.theme===theme);
  assert.deepEqual(pair.map(r=>r.build),i%2?['before','after']:['after','before']);
  for(const r of pair) {
    assert.deepEqual(r.errors,[]);
    assert.equal(r.taps,mode==='touch'?4:0);
    assert.equal(r.misses,0);
    assert.equal(r.focusChecks,7);
    for(const k of ['readyMs','domMs','nextFrameMs','correctWordMs','peakRss']) assert.ok(Number.isFinite(r[k])&&r[k]>0);
  }
}
const sum=xs=>xs.reduce((a,b)=>a+b,0);
const median=xs=>{
  const a=xs.toSorted((a,b)=>a-b);
  return (a[Math.floor((a.length-1)/2)]+a[Math.floor(a.length/2)])/2;
};
const summaries=[];
for(const mode of [...modes,'all']) for(const build of ['before','after']) {
  const group=rows.filter(r=>r.build===build&&(mode==='all'||r.mode===mode));
  const total=k=>sum(group.map(r=>r[k]));
  const ms=k=>+median(group.map(r=>r[k])).toFixed(2);
  const tasks=group.flatMap(r=>r.long);
  const shift=recent=>+median(group.map(r=>sum(r.shifts.filter(s=>recent || !s[2]).map(s=>s[1])))).toFixed(5);
  summaries.push({mode,build,n:group.length,readyMs:ms('readyMs'),domMs:ms('domMs'),nextFrameMs:ms('nextFrameMs'),
    correctWordMs:ms('correctWordMs'),longTasks:tasks.length,longMs:sum(tasks.map(t=>t[1])),
    longestMs:Math.max(0,...tasks.map(t=>t[1])),shiftAll:shift(true),shiftWithoutRecentInput:shift(false),
    taps:total('taps'),misses:total('misses'),focusChecks:total('focusChecks'),focusDrops:total('focusDrops'),
    windowBlurs:total('windowBlurs'),scrollEvents:total('scrollEvents'),reveals:total('reveal')+total('extraScrolls'),
    peakMiB:+(Math.max(...group.map(r=>r.peakRss))/1048576).toFixed(2)});
}
console.log(JSON.stringify(summaries,null,2));
