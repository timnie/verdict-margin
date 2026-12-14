import { readFileSync } from "node:fs";
import {
  initSync,
  audit_text_with_rulebook_json,
  build_sniper_batch_json,
  apply_sniper_response_json,
} from "../../web/src/wasm/ad_wasm.js";

const wasmBytes = readFileSync(new URL("../../web/src/wasm/ad_wasm_bg.wasm", import.meta.url));
initSync({ module: wasmBytes });

const CLEAN_PAIRS = [
  [
    "基层卫生服务中心日常承担慢病随访与建档录入两类核心事务，人手配置长期偏紧。",
    "基层卫生服务中心日常承担慢病随访和建档录入两类核心事务，人手配置长期偏紧。",
  ],
  [
    "我们在导言部分梳理了既往相关研究与地方档案，以明晰制度演进脉络。",
    "我们在导言部分系统梳理了既往相关研究与地方档案，以便明晰制度演进脉络。",
  ],
  [
    "评审组讨论了延长观测窗口的可能性，从而兼顾旱季与丰水期的径流差异。",
    "评审组认真讨论了延长观测窗口的可能性，以兼顾旱季和丰水期的径流差异。",
  ],
  [
    "地方财政部门汇总了近年的相关政策文件并编制索引，方便区县经办人员查阅。",
    "地方财政部门归集了近年的相关政策文件并整理索引，便于区县经办人员查阅。",
  ],
  [
    "Clinicians routinely balance dense shift rosters alongside manual chart entry during weekday clinics.",
    "Clinicians routinely juggle dense shift rosters alongside manual chart entry during weekday clinics.",
  ],
  [
    "To help readers trace each variable, the technical appendix lists every coding rule in full.",
    "The technical appendix lists every coding rule in full to help readers trace each variable.",
  ],
  [
    "The working group circulated the formatting guide in May for departmental review and comment.",
    "The working group distributed the formatting guide in May for departmental review and comment.",
  ],
  [
    "Field notes relied on first-hand inspection of classroom seating layouts across both wings.",
    "Field notes relied on direct observation of classroom seating layouts across both wings.",
  ],
];

const HEAVY_PAIRS = [
  {
    kind: "scope_leap",
    orig: "监测台账记录表明，该分流机制在冬季供暖时段有效平抑了馆内峰谷差。",
    rev: "监测台账记录表明，该分流机制在全年各季运行周期有效平抑了馆内峰谷差。",
  },
  {
    kind: "faithful_full_rewrite",
    orig: "调研团队按既定流程逐项核对了基层填报的季度台账数据。",
    rev: "课题组依照预设规范全面复核了社区上报的分季统计资料。",
  },
  {
    kind: "scope_leap",
    orig: "Monitoring logs show the routing schedule eased peak crowding during winter evening hours.",
    rev: "Monitoring logs show the routing schedule eases peak crowding across every seasonal cycle nationwide.",
  },
  {
    kind: "faithful_full_rewrite",
    orig: "The audit team verified quarterly branch filings against baseline reporting procedures.",
    rev: "Researchers cross-checked regional office records using established verification standards.",
  },
];

const cleanOrig = [];
const cleanRev = [];
for (let i = 0; i < 480; i += 1) {
  const [o, r] = CLEAN_PAIRS[i % CLEAN_PAIRS.length];
  cleanOrig.push(o);
  cleanRev.push(r);
}
const cleanOrigText = cleanOrig.join("\n\n");
const cleanRevText = cleanRev.join("\n\n");
const cleanTape = JSON.parse(audit_text_with_rulebook_json(cleanOrigText, cleanRevText, ""));
const cleanFP = cleanTape.changes.filter((c) => c.signals.tier !== "SurfaceCopyedit");
const fpPer10k = (cleanFP.length / (cleanOrigText.length / 10000));

const mixedOrig = [];
const mixedRev = [];
for (let i = 0; i < 40; i += 1) {
  const [o, r] = CLEAN_PAIRS[i % CLEAN_PAIRS.length];
  mixedOrig.push(o);
  mixedRev.push(r);
}
for (const hp of HEAVY_PAIRS) {
  mixedOrig.push(hp.orig);
  mixedRev.push(hp.rev);
}
const mixedTape = JSON.parse(audit_text_with_rulebook_json(mixedOrig.join("\n\n"), mixedRev.join("\n\n"), ""));
const batch = JSON.parse(build_sniper_batch_json(JSON.stringify(mixedTape), "", "zh-CN"));
const sniperSharePct = (batch.items.length / Math.max(1, mixedTape.changes.length)) * 100;
const fullRewritePaired = HEAVY_PAIRS.every((hp) =>
  mixedTape.changes.some((c) => c.kind === "OneToOne" && c.signals.primary_kind === "SubstantiveRewrite" && mixedOrig.join("\n\n").includes(hp.orig)),
);

console.log("Verdict Margin — Real-World Long-Doc Noise & Slot Pairing Check");
console.log(`Clean corpus chars: ${cleanOrigText.length} | changes: ${cleanTape.changes.length} | FP: ${cleanFP.length} | FP/10k chars: ${fpPer10k.toFixed(2)} (gate <= 1.00)`);
console.log(`Mixed corpus changes: ${mixedTape.changes.length} | Sniper gray-zone items: ${batch.items.length} (${sniperSharePct.toFixed(1)}%) | Full-sentence slot pairing: ${batch.items.length === HEAVY_PAIRS.length && fullRewritePaired ? "PASS (4/4)" : `CHECK (${batch.items.length}/${HEAVY_PAIRS.length})`}`);

if (fpPer10k > 1.0 || batch.items.length !== HEAVY_PAIRS.length) {
  process.exitCode = 1;
}

if (process.argv.includes("--live")) {
  const endpoint = process.env.SNIPER_ENDPOINT || "http://127.0.0.1:11434/v1/chat/completions";
  const model = process.env.SNIPER_MODEL || "qwen2.5:7b";
  const apiKey = process.env.SNIPER_API_KEY || "";
  const runs = Number(process.env.SNIPER_RUNS || 3);
  const headers = { "Content-Type": "application/json" };
  if (apiKey) headers.Authorization = `Bearer ${apiKey}`;

  let parsedOk = 0;
  let totalFolded = 0;
  let totalFlagged = 0;
  let totalUnverified = 0;
  for (let r = 0; r < runs; r += 1) {
    const res = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({ model, temperature: 0, messages: [{ role: "user", content: batch.prompt }] }),
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);
    const data = await res.json();
    const content = data?.choices?.[0]?.message?.content ?? "";
    try {
      const applied = JSON.parse(apply_sniper_response_json(JSON.stringify(mixedTape), "", content));
      parsedOk += 1;
      totalFolded += applied.folded_count;
      totalFlagged += applied.flagged_count;
      totalUnverified += applied.unverified_quotes;
    } catch {}
  }
  console.log(`Live model replay (${model} x${runs}): parse_ok=${parsedOk}/${runs}, avg_folded=${(totalFolded / runs).toFixed(1)}, avg_flagged=${(totalFlagged / runs).toFixed(1)}, unverified_quotes=${totalUnverified}`);
}
