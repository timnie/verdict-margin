import assert from 'node:assert/strict';
import { resolve } from 'node:path';

// Install before loading engine.ts, which captures JSON.stringify at module scope.
export function instrument() {
    window.tasks = [];
    window.serial = [];
    new PerformanceObserver(list => tasks.push(...list.getEntries().map(e => e.duration))).observe({type:'longtask'});
    for (const key of ['parse','stringify']) {
      const fn = JSON[key];
      JSON[key] = function(...args) {
        const t = performance.now(), result = fn(...args), ms = performance.now()-t;
        const chars = (key === 'parse' ? args[0] : result)?.length;
        if (chars >= 10000) serial.push([key,chars,ms]);
        return result;
      };
    }
}

export async function profile(tab, upload, size) {
  const file = side => resolve(import.meta.dirname, '../../fixtures/generated/doc_' + size + 'k_' + side + '.docx');
  await tab.send('Performance.enable');
  let prev = {};
  async function sample(phase) {
    const m = Object.fromEntries((await tab.send('Performance.getMetrics')).metrics.map(x => [x.name,x.value]));
    const heap = await tab.send('Runtime.getHeapUsage');
    const data = await tab.evalJs(`({elements:document.querySelectorAll('*').length, tasks:tasks.splice(0), serial:serial.splice(0)})`);
    const ms = key => Math.round(1000*(m[key]-(prev[key]??0)));
    console.log(JSON.stringify({size,phase,taskMs:ms('TaskDuration'),layoutMs:ms('LayoutDuration')+ms('RecalcStyleDuration'),
      jsUsed:heap.usedSize,buffers:heap.backingStorageSize,...data}));
    prev=m;
  }
  await sample('landing');
  await upload(tab,file('orig'),file('rev'));
  const settle = () => new Promise(r=>setTimeout(r,900));
  await settle();
  await sample('import');
  await tab.evalJs(`document.querySelector('#verdict-dock [data-dock-role="adopt"]').click()`);
  await settle();
  await sample('adopt');
  await tab.evalJs(`document.getElementById('export-btn').click(); if(document.getElementById('export-dialog').open) document.getElementById('dl-clean-docx').click()`);
  await settle();
  await sample('export');
  assert.deepEqual(tab.errors,[]);
}
