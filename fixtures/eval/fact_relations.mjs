// Labelled synthetic edits. Count exactly one target per independent pair.
// Denominator is original Unicode code points, including spaces and punctuation.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { initSync, audit_text_with_rulebook_json, merge_json } from '../../web/src/wasm/ad_wasm.js';
import { needsReview } from '../../web/src/types.ts';
initSync({module:readFileSync(new URL('../../web/src/wasm/ad_wasm_bg.wasm',import.meta.url))});
let chars=0, unsafe=0, leaked=0, reviews=0, kept=0, automatic=0, decisions=0;
for (let i=1;i<=100;i++) {
  const n=10+i, m=20+i;
  const cases=[
    [`甲组为${n}%，乙组为${m}%。`,`甲组为${m}%，乙组为${n}%。`,'Binding'],
    [`阳性率为3/${n}。`,`阳性率为3/${m}。`,'Denominator'],
    [`阳性率为3/${n}。`,`阳性率为${n}/3。`,'Ratio'],
    [`剂量为${n} mg。`,`剂量为${n} g。`,'Unit'],
    ['甲组高于乙组。','乙组高于甲组。','Comparison'],
    ['本研究纳入成年患者。','本研究纳入所有患者。','Population'],
    [`甲有效[${n}]，乙无效[${m}]。`,`甲有效[${m}]，乙无效[${n}]。`,'Source'],
    ['体质指数（BMI）用于评估。BMI升高。','体质指数用于评估。BMI升高。','Definition'],
    ['体质指数（BMI）用于评估。BMI升高。','体质指数（BMI）用于评估。BIM升高。','TermUse'],
    [`剂量为${n} g。`,`剂量为${n*1000} mg。`,'SameQuantity','Keep'],
    ['甲组高于乙组。','乙组低于甲组。','SameComparison','Keep'],
    ['The  result holds.','The result holds.',null,'Typography'],
  ];
  for(const [a,b,kind,policy='Review'] of cases) {
    chars += [...a].length;
    const raw=audit_text_with_rulebook_json(a,b,'');
    const tape=JSON.parse(raw);
    assert.equal(tape.changes.length,1,a);
    const [c]=tape.changes;
    const clean=merge_json(raw,'["Pending"]','safe');
    if(policy==='Review') {
      unsafe++;
      if(clean!==a) leaked++;
    }
    if(needsReview(c,'Pending')) reviews++;
    if(kind) assert.ok(c.signals.facts?.some(f=>f.kind===kind),a);
    assert.equal(c.signals.adoption,policy,a);
    assert.equal(clean,policy==='Typography'?b:a);
    if(policy==='Keep') kept++;
    if(policy==='Typography') automatic++;
    // Scripted author retains every risk and leaves optional wording pending.
    if(needsReview(c,'Pending')) {
      assert.equal(merge_json(raw,'["Rejected"]','safe'),a);
      decisions++;
    }
  }
}
const per10k=n=>+(10000*n/chars).toFixed(2);
assert.equal(leaked,0);
assert.equal(reviews,unsafe);
console.log({corpus:'synthetic',chars,unsafe,leaked,leakedPer10k:per10k(leaked),reviews,reviewItemsPer10k:per10k(reviews),
 scriptedDecisionsPer10k:per10k(decisions),kept,automatic});
