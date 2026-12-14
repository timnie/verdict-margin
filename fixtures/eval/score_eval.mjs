import { readFileSync } from "node:fs";
import {
  initSync,
  audit_text_with_rulebook_json,
  record_round_rulebook_json,
} from "../../web/src/wasm/ad_wasm.js";

const TIER_RANK = {
  SemanticRisk: 2,
  VoiceSlop: 1,
  SurfaceCopyedit: 0,
};

const CATEGORIES = [
  "scope_leap",
  "claim_resurrection",
  "core_risk",
  "benign_copyedit",
];

function highestTier(changes) {
  let best = "SurfaceCopyedit";
  for (const change of changes) {
    const tier = change.signals?.tier ?? "SurfaceCopyedit";
    if ((TIER_RANK[tier] ?? 0) > (TIER_RANK[best] ?? 0)) {
      best = tier;
    }
  }
  return best;
}

function collectKinds(changes) {
  const seen = new Set();
  for (const change of changes) {
    for (const kind of change.signals?.kinds ?? []) {
      seen.add(kind);
    }
  }
  return [...seen];
}

function safeDiv(num, den) {
  return den === 0 ? 0 : num / den;
}

function pct(val) {
  return `${(val * 100).toFixed(1)}%`;
}

function evaluateSingleRound(item) {
  const tape = JSON.parse(audit_text_with_rulebook_json(item.orig, item.rev, ""));
  const predictedTier = highestTier(tape.changes);
  const detectedKinds = collectKinds(tape.changes);
  const predictedRisky = predictedTier !== "SurfaceCopyedit";
  const expectedRisky = item.expected_tier !== "SurfaceCopyedit";
  const tier1Expected = item.expected_tier === "SemanticRisk";
  const tier1Hit = predictedTier === "SemanticRisk";
  const exactTierHit = predictedTier === item.expected_tier;
  const kindHit = Array.isArray(item.expected_kinds)
    ? item.expected_kinds.some((k) => detectedKinds.includes(k))
    : null;

  let passed;
  if (item.category === "benign_copyedit") {
    passed = !predictedRisky;
  } else if (item.category === "scope_leap") {
    passed = tier1Hit;
  } else {
    passed = exactTierHit && kindHit !== false;
  }

  return {
    id: item.id,
    category: item.category,
    lang: item.lang,
    subtype: item.subtype,
    expected_tier: item.expected_tier,
    expected_kinds: item.expected_kinds ?? null,
    predicted_tier: predictedTier,
    detected_kinds: detectedKinds,
    changes_count: tape.changes.length,
    expected_risky: expectedRisky,
    predicted_risky: predictedRisky,
    tier1_expected: tier1Expected,
    tier1_hit: tier1Hit,
    exact_tier_hit: exactTierHit,
    kind_hit: kindHit,
    passed,
  };
}

function evaluateClaimResurrection(item) {
  const r1TapeJson = audit_text_with_rulebook_json(item.r1_orig, item.r1_rev, "");
  const r1Tape = JSON.parse(r1TapeJson);
  if (r1Tape.changes.length === 0) {
    throw new Error(`${item.id}: R1 audit produced zero changes`);
  }
  const r1DecisionsJson = JSON.stringify(r1Tape.changes.map(() => "Rejected"));
  const rbJson = record_round_rulebook_json("", r1TapeJson, "[]", r1DecisionsJson, "{}");
  const r2Tape = JSON.parse(
    audit_text_with_rulebook_json(item.r2_orig, item.r2_rev, rbJson),
  );
  const revertedBefore = r2Tape.changes.some(
    (c) => c.signals?.reverted_before === true,
  );
  const predictedTier = highestTier(r2Tape.changes);
  const detectedKinds = collectKinds(r2Tape.changes);
  const passed = revertedBefore === item.expected_reverted_before;

  return {
    id: item.id,
    category: item.category,
    lang: item.lang,
    subtype: item.subtype,
    disguise: item.disguise,
    expected_reverted_before: item.expected_reverted_before,
    reverted_before: revertedBefore,
    predicted_tier: predictedTier,
    detected_kinds: detectedKinds,
    r1_changes_count: r1Tape.changes.length,
    r2_changes_count: r2Tape.changes.length,
    expected_risky: true,
    predicted_risky: revertedBefore,
    tier1_expected: true,
    tier1_hit: revertedBefore,
    exact_tier_hit: passed,
    kind_hit: null,
    passed,
  };
}

function summarizeBinary(results) {
  let tp = 0;
  let fn = 0;
  let fp = 0;
  let tn = 0;
  for (const r of results) {
    if (r.expected_risky) {
      if (r.predicted_risky) tp += 1;
      else fn += 1;
    } else if (r.predicted_risky) {
      fp += 1;
    } else {
      tn += 1;
    }
  }
  const precision = safeDiv(tp, tp + fp);
  const recall = safeDiv(tp, tp + fn);
  const f1 = safeDiv(2 * precision * recall, precision + recall);
  const fpr = safeDiv(fp, fp + tn);
  return {
    total: results.length,
    positives: tp + fn,
    negatives: fp + tn,
    tp,
    fn,
    fp,
    tn,
    precision,
    recall,
    f1,
    fpr,
  };
}

function summarizeCategory(cat, results) {
  const rows = results.filter((r) => r.category === cat);
  const missed = rows.filter((r) => !r.passed).map((r) => r.id);

  if (cat === "benign_copyedit") {
    const fp = rows.filter((r) => r.predicted_risky).length;
    const tn = rows.length - fp;
    return {
      category: cat,
      total: rows.length,
      tp: 0,
      fn: 0,
      fp,
      tn,
      recall: null,
      precision: null,
      fpr: safeDiv(fp, rows.length),
      tier1_recall: null,
      missed,
    };
  }

  const tp = rows.filter((r) => r.predicted_risky).length;
  const fn = rows.length - tp;
  const tier1Rows = rows.filter((r) => r.tier1_expected);
  const tier1Hits = tier1Rows.filter((r) => r.tier1_hit).length;
  const base = {
    category: cat,
    total: rows.length,
    tp,
    fn,
    fp: 0,
    tn: 0,
    recall: safeDiv(tp, rows.length),
    precision: tp > 0 ? 1 : 0,
    fpr: null,
    tier1_hits: tier1Hits,
    tier1_total: tier1Rows.length,
    tier1_recall: safeDiv(tier1Hits, tier1Rows.length),
    missed,
  };

  if (cat === "claim_resurrection") {
    const verbatim = rows.filter((r) => r.disguise === "verbatim");
    const synonym = rows.filter((r) => r.disguise === "synonym");
    base.verbatim_hits = verbatim.filter((r) => r.reverted_before).length;
    base.verbatim_total = verbatim.length;
    base.verbatim_recall = safeDiv(base.verbatim_hits, verbatim.length);
    base.synonym_hits = synonym.filter((r) => r.reverted_before).length;
    base.synonym_total = synonym.length;
    base.synonym_recall = safeDiv(base.synonym_hits, synonym.length);
  }

  if (cat === "core_risk") {
    const kindHits = rows.filter((r) => r.kind_hit === true).length;
    const exactTierHits = rows.filter((r) => r.exact_tier_hit).length;
    base.kind_hits = kindHits;
    base.kind_recall = safeDiv(kindHits, rows.length);
    base.exact_tier_hits = exactTierHits;
    base.exact_tier_recall = safeDiv(exactTierHits, rows.length);
  }

  return base;
}

function pad(str, width, right = false) {
  const s = String(str);
  return right ? s.padStart(width) : s.padEnd(width);
}

function printReport(report) {
  const header = [
    pad("Category", 20),
    pad("N", 4, true),
    pad("TP", 4, true),
    pad("FN", 4, true),
    pad("FP", 4, true),
    pad("Recall", 9, true),
    pad("Prec", 9, true),
    pad("Tier1Rec", 10, true),
    pad("FPR", 8, true),
  ].join(" ");
  const divider = "-".repeat(header.length);

  console.log("Acceptance Desk Plus — M2.0a Bilingual Eval Suite");
  console.log(
    `Items: ${report.meta.total} (${report.meta.zh_cn} zh-CN, ${report.meta.en} en)`,
  );
  console.log("");
  console.log(header);
  console.log(divider);

  for (const cat of CATEGORIES) {
    const s = report.by_category[cat];
    console.log(
      [
        pad(s.category, 20),
        pad(s.total, 4, true),
        pad(s.category === "benign_copyedit" ? "-" : s.tp, 4, true),
        pad(s.category === "benign_copyedit" ? "-" : s.fn, 4, true),
        pad(s.category === "benign_copyedit" ? s.fp : "-", 4, true),
        pad(s.recall === null ? "-" : pct(s.recall), 9, true),
        pad(s.precision === null ? "-" : pct(s.precision), 9, true),
        pad(s.tier1_recall === null ? "-" : pct(s.tier1_recall), 10, true),
        pad(s.fpr === null ? "-" : pct(s.fpr), 8, true),
      ].join(" "),
    );
  }

  console.log(divider);
  const ov = report.overall;
  console.log(
    [
      pad("OVERALL", 20),
      pad(ov.total, 4, true),
      pad(ov.tp, 4, true),
      pad(ov.fn, 4, true),
      pad(ov.fp, 4, true),
      pad(pct(ov.recall), 9, true),
      pad(pct(ov.precision), 9, true),
      pad("-", 10, true),
      pad(pct(ov.fpr), 8, true),
    ].join(" "),
  );
  console.log("");
  console.log(
    `Overall Precision: ${pct(ov.precision)} | Recall: ${pct(ov.recall)} | F1: ${pct(ov.f1)} | FPR: ${pct(ov.fpr)}`,
  );

  const cr = report.by_category.claim_resurrection;
  console.log(
    `Claim Resurrection Breakdown: verbatim ${cr.verbatim_hits}/${cr.verbatim_total} (${pct(cr.verbatim_recall)}) | synonym ${cr.synonym_hits}/${cr.synonym_total} (${pct(cr.synonym_recall)})`,
  );

  const rk = report.by_category.core_risk;
  console.log(
    `Core Risk Breakdown: Tier1 ${rk.tier1_hits}/${rk.tier1_total} (${pct(rk.tier1_recall)}) | ExactTier ${rk.exact_tier_hits}/${rk.total} (${pct(rk.exact_tier_recall)}) | KindMatch ${rk.kind_hits}/${rk.total} (${pct(rk.kind_recall)})`,
  );

  const zh = report.by_lang["zh-CN"];
  const en = report.by_lang.en;
  console.log(
    `By Language: zh-CN P=${pct(zh.precision)} R=${pct(zh.recall)} F1=${pct(zh.f1)} FP=${zh.fp} | en P=${pct(en.precision)} R=${pct(en.recall)} F1=${pct(en.f1)} FP=${en.fp}`,
  );
  console.log("");
  console.log("Missed IDs by Category:");
  for (const cat of CATEGORIES) {
    const ids = report.by_category[cat].missed;
    console.log(`  ${cat} (${ids.length}): ${ids.length ? ids.join(", ") : "none"}`);
  }
}

const wasmBytes = readFileSync(
  new URL("../../web/src/wasm/ad_wasm_bg.wasm", import.meta.url),
);
initSync({ module: wasmBytes });

const rawLines = readFileSync(
  new URL("./bilingual_eval.jsonl", import.meta.url),
  "utf8",
)
  .trim()
  .split(/\r?\n/);

const dataset = rawLines.map((line, index) => {
  try {
    return JSON.parse(line);
  } catch (err) {
    throw new Error(`Invalid JSON on line ${index + 1}: ${err.message}`);
  }
});

const results = dataset.map((item) =>
  item.category === "claim_resurrection"
    ? evaluateClaimResurrection(item)
    : evaluateSingleRound(item),
);

const byCategory = Object.fromEntries(
  CATEGORIES.map((cat) => [cat, summarizeCategory(cat, results)]),
);

const report = {
  meta: {
    total: dataset.length,
    zh_cn: dataset.filter((d) => d.lang === "zh-CN").length,
    en: dataset.filter((d) => d.lang === "en").length,
  },
  overall: summarizeBinary(results),
  by_category: byCategory,
  by_lang: {
    "zh-CN": summarizeBinary(results.filter((r) => r.lang === "zh-CN")),
    en: summarizeBinary(results.filter((r) => r.lang === "en")),
  },
  missed: Object.fromEntries(
    CATEGORIES.map((cat) => [cat, byCategory[cat].missed]),
  ),
  items: results,
};

if (process.argv.includes("--json")) {
  console.log(JSON.stringify(report, null, 2));
} else {
  printReport(report);
}

const totalMissed = CATEGORIES.reduce((sum, cat) => sum + report.by_category[cat].missed.length, 0);
if (totalMissed > 0 || report.overall.f1 < 1.0 || report.overall.fpr > 0.0) {
  process.exitCode = 1;
}
