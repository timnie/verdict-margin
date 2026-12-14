import { readFileSync } from 'node:fs';
import * as wasm from '../src/wasm/ad_wasm.js';

wasm.initSync({module: readFileSync(new URL('../src/wasm/ad_wasm_bg.wasm',import.meta.url))});
for (const size of [50,100]) {
  const read = side => readFileSync(new URL(`../../fixtures/generated/doc_${size}k_${side}.docx`,import.meta.url));
  const orig = read('orig'), rev = read('rev');
  for (let run=1; run<=6; run++) {
    let t = performance.now();
    const elapsed = () => { const end = performance.now(), ms=end-t; t=end; return +ms.toFixed(2); };
    const json = wasm.audit_docx_with_rulebook_json(orig,rev,'');
    const audit = elapsed();
    const tape = JSON.parse(json);
    const parse = elapsed();
    const tapeJson = JSON.stringify(tape), decisions = JSON.stringify(tape.changes.map(()=>'Pending'));
    const stringify = elapsed();
    wasm.patch_docx_clean_bytes(orig,tapeJson,decisions,'safe','{}');
    const patch = elapsed();
    console.log({size,run,audit,parse,stringify,patch,bytes:Buffer.byteLength(tapeJson),...process.memoryUsage()});
  }
}

// Compare the previous text re-audit with risk refresh, including both JS boundaries.
// The original DOCX audit is outside both timings.
for (const size of [50,100]) {
  const read = side => readFileSync(new URL(`../../fixtures/generated/doc_${size}k_${side}.docx`,import.meta.url));
  const tape = JSON.parse(wasm.audit_docx_with_rulebook_json(read('orig'),read('rev'),''));
  const rb = JSON.stringify({rejected_claims:[{kind:'NumberChanged',orig:'412',rev:'421'}]});
  const measure = fn => {
    const start = performance.now();
    JSON.parse(fn());
    return +(performance.now()-start).toFixed(2);
  };
  for (let run=1; run<=6; run++) {
    const realign = measure(()=>wasm.audit_text_with_rulebook_json(tape.orig,tape.rev,rb));
    const refresh = measure(()=>wasm.reclassify_json(JSON.stringify(tape),rb));
    console.log({size,run,realign,refresh});
  }
}
