## Summary

<!-- Explain what changed, why, and the structural design (per AGENTS.md: avoid regex/lexicon piling and compatibility shims). -->

## Empirical Verification

<!-- Paste reproducible command output, before/after metrics on the 50k/100k .docx corpus (for perf/WASM changes), or desktop + 390px light/dark verification notes (for UI changes). -->

## Checklist

- [ ] No hardcoded eval strings, regex/lexicon piling, or legacy compatibility shims (`AGENTS.md`)
- [ ] Every bug fix or structural improvement adds an automated `proptest` or regression test (`crates/ad-core/tests/invariants.rs`, `fixtures/eval/preview_export_parity.mjs`, or `web/tests/e2e.mjs`)
- [ ] `cargo test --workspace` and `cargo clippy` (native & `wasm32` with `-D warnings`) pass
- [ ] Eval & parity gates pass (`preview_export_parity.mjs`, `fact_relations.mjs`, `holdout.mjs` v1–v5 at 100% recall / 0% FP / 0 leaks, `score_eval.mjs`, `real_world_check.mjs`, `versions.mjs`)
- [ ] Browser E2E passes (`node web/tests/e2e.mjs`, 0 console errors); if UI changed, verified live on desktop & `390px` mobile in light and dark modes
- [ ] If review or export logic changed, verified actual exported `.docx` preserves `SafeDefault` on unreviewed items, partial adoption writes only approved fragments, and undo restores original text
- [ ] No build artifacts (`target/`, `web/dist/`, `web/src/wasm/`), local configs, or real manuscripts are committed
