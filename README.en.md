# Verdict Margin

[中文](README.md) | **English**

[![CI](https://github.com/timnie/verdict-margin/actions/workflows/ci.yml/badge.svg)](https://github.com/timnie/verdict-margin/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust + WebAssembly](https://img.shields.io/badge/Engine-Rust%20%2B%20WASM-orange.svg)](#architecture)
[![Local-First](https://img.shields.io/badge/Privacy-Local--First%20%7C%20%240%20Backend-2ea44f.svg)](SECURITY.md)

> **Audit AI edits sentence by sentence, catch meaning drift before it lands, and write only what you explicitly approve back into Word.**
>
> A **zero-backend, local-first (Rust + WebAssembly)** editorial audit workbench built for theses, research papers, policy briefs, and long-form `.docx` manuscripts.

<p>
  <a href="https://timnie.github.io/verdict-margin/"><strong>Live Demo</strong></a> ·
  <a href="https://timnie.github.io/verdict-margin/?demo=partial"><strong>Try Sub-Sentence Partial Adoption</strong></a> ·
  <a href="https://timnie.github.io/verdict-margin/verdict-margin-offline.html"><strong>Download Standalone Offline HTML</strong></a> (save once, double-click air-gapped)
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/workbench-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/workbench-light.png">
  <img alt="Verdict Margin single-surface editorial workbench showing inline tracked changes and floating verdict card" src="docs/workbench-light.png" width="100%">
</picture>

---

## Why Verdict Margin?

When an AI edits a long manuscript, the highest-stakes failure is rarely a mangled paragraph — it is **a silent stowaway inside an otherwise helpful sentence**: fixing `68.4%` to `74.2%` while quietly upgrading a cautious *"insufficient to infer"* into *"sufficient to prove"*.

| Capability | Word Compare / Track Changes | Google Docs Suggestions / ChatGPT Canvas | **Verdict Margin** |
| :--- | :--- | :--- | :--- |
| **Sub-sentence atomic partial adoption** | Paragraph-level or fragmented token chunks | Whole-block replacement only | **Adopt `74.2%` while keeping *"insufficient to infer"* in the same sentence** |
| **SafeDefault on unreviewed edits** | Missed reviews silently slip through | Unrejected edits stay in the draft | **Unreviewed changes default to original text**; only provably equivalent typography auto-adopts |
| **Semantic risk triage** | Flat document order, no semantic signals | No structured risk ranking | Local Rust engine flags **numbers, citations, causality, negation, scope, deletions, and AI clichés** |
| **Privacy & infrastructure cost** | Desktop local | Cloud upload / account required | **100% in-browser Rust/WASM — zero uploads, zero accounts, $0 backend** |
| **50,000-char `.docx` speed** | Multi-second and brittle on complex styles | Cloud latency / janky long docs | **13.6 ms full audit, 3.5 ms surgical OOXML write-back, < 9 ms per verdict** |
| **Multi-round relapse memory** | None | AI re-introduces rejected phrasing next round | Local rulebook + cross-round relapse detection with 1-click cliché rollback |

---

## Core Workflow

1. **Import two drafts**: Drop original and AI-revised `.docx` / `.md` / `.txt` files, or paste directly.
2. **Audit in place on a single manuscript sheet**:
   - The collapsible left triage rail groups items into **Content Risks**, **AI Clichés** (with 1-click reject-all), and optional **Wording Polish** while keeping prose centered.
   - A single lightweight verdict card appears beneath the active paragraph for **Keep Original**, **Adopt Edit**, **Select Fragments…** (sub-sentence partial adoption), or **Inline Edit**. Hold `Space` anywhere to X-ray the original text; press `T` to toggle focus mode.
3. **Export WYSIWYG Word files**:
   - What you read on screen matches the exported clean manuscript byte for byte (`SafeDefault` parity).
   - Export a **clean `.docx` / `.md`**, **native Word Track Changes `.docx`**, **next-round AI feedback**, or reusable **`SKILL.md` / `CLAUDE.md` / `.cursorrules`** editing rules.

<details>
<summary>View sub-sentence partial adoption screenshot (click to expand)</summary>
<br>
<img alt="Sub-sentence partial adoption drawer previewing 74.2% adopted while keeping 尚不足以推断" src="docs/demo-partial-adopt.png" width="100%">
</details>

---

## Measured Performance & Quality Gates

All metrics below are empirically reproduced by the repository's built-in benchmark and CI suites:

- **Engine Throughput & Footprint** (`node web/tests/measure.mjs`, synthetic long `.docx` corpus):
  - **50,000-char `.docx`**: **13.6 ms** steady median full audit (41.2 ms cold), **3.5 ms** surgical OOXML write-back, **7.1 ms** rule refresh.
  - **100,000-char `.docx`**: **26.9 ms** steady median full audit, **6.3 ms** surgical OOXML write-back.
  - **WASM & Offline Bundle**: `ad_wasm_bg.wasm` is **1,048.0 kB raw / 409.2 kB gzip** (**−21.0% raw / −20.0% gzip** vs initial release); the zero-dependency standalone `verdict-margin-offline.html` embeds the full Rust/WASM engine in **1,780.3 KiB** (`1.82 MB`).
- **Frontend Footprint & Long-Doc Responsiveness** (live Chrome with virtualized sidebar & incremental proofsheet patching):
  - Zero frontend frameworks (vanilla TypeScript + CSS): **93.0 kB gzip** initial app shell (`25.4 kB` HTML+CSS + `67.6 kB` JS).
  - **50,000-char `.docx`**: **2,904** total DOM nodes (sidebar virtualized to 22 rows / 115 nodes), **78.6 ms** mount, **1.8 ms JS / 8.1 ms TaskDuration** p50 per verdict click.
  - **100,000-char `.docx`**: **5,143** total DOM nodes (sidebar stays at 22 rows / 115 nodes), **69.6 ms** mount, **2.0 ms JS / 9.4 ms TaskDuration** p50 per verdict click (comfortably inside the 16 ms 60fps frame budget).
- **Semantic Recall, Complex OOXML Fidelity & Zero-Leakage Gates** (enforced on every CI run):
  - `holdout v1–v5` (**165** paired dangerous/benign contrasts, including 27 high-difficulty implicit paraphrases in v5): **100% recall (165/165), 0% false positives, 0 leaks**.
  - `fact_relations.mjs` (900 structured fact-relation mutations): **900/900 intercepted, 0 leaks**.
  - `score_eval.mjs` (80 bilingual zh-CN / en hard eval cases): **F1 = 100%, FPR = 0%**.
  - `real_world_check.mjs` (31,798-char real-world long-doc noise check): **0.00 FP / 10k chars**, 4/4 slot pairing PASS.
  - `preview_export_parity.mjs`: all 554 changes in the 50k `.docx` match byte for byte between UI preview and exported clean Word output.
  - Complex OOXML torture suite (`crates/ad-core/tests/invariants/ooxml_complex.rs`, incl. 128-case `proptest`): nested/merged tables, pre-existing `w:ins`/`w:del` tracked changes, headers/footers/footnotes/endnotes, OMML math (`m:oMath`), `mc:AlternateContent` textboxes, legacy non-UTF-8 ZIP media names, and trailing EOCD padding — zero XML corruption; `web/tests/e2e.mjs` passes **14/14 scenarios with 0 console errors** (including a11y, WASM gzip ceiling, PWA/SW offline cache, and virtualized 80-item sidebar gates).

---

## Data & Privacy Boundary

Default review, diffing, local rule storage, and Word export execute **100% locally inside your browser** with no account, backend, or API key.

- Content leaves your browser only if you explicitly open the optional **Verify Meaning** (`复核原意`) tool and manually copy/paste into an external AI, or explicitly configure and send through **Advanced: Direct Model**. Before copying or sending, every included category is disclosed and the exact full payload is inspectable. External AI responses **never** auto-authorize writes into your exported manuscript.
- See [SECURITY.md](SECURITY.md) for the full privacy and security model.

---

## Architecture

```text
crates/
├── ad-core/     # Pure Rust engine: paragraph/atomic alignment, fact-relation analysis, surgical OOXML/ZIP patching, SafeDefault merge
├── ad-wasm/     # Browser WebAssembly bindings ($0 backend local compute)
├── ad-cli/      # Command-line audit and export tool
└── ad-mcp/      # Proof-carrying MCP gatekeeper server
web/
├── src/         # Zero-framework TypeScript workbench (single-surface prose sheet, virtualized triage rail, IndexedDB multi-tab lock)
├── scripts/     # build_offline.mjs (zero-dependency single-file offline HTML bundler)
└── tests/       # e2e.mjs (Chrome CDP end-to-end regression suite) and performance harnesses
fixtures/eval/   # Bilingual eval, holdout v1–v5, noise stress test, and 50k .docx preview/export parity gates
```

---

## Local Build & Full Verification

Prerequisites: Rust stable, Node.js 22, pnpm 10, and Chrome / Chromium (override path with `CHROME_BIN`).

```sh
rustup target add wasm32-unknown-unknown
WB_VER=$(awk -F'"' '$2 == "wasm-bindgen" && /^name = / { getline; print $2; exit }' Cargo.lock)
test -n "$WB_VER"
cargo install --locked wasm-bindgen-cli --version "=$WB_VER"

pnpm --dir web install --frozen-lockfile
pnpm --dir web run build:wasm
pnpm --dir web run build
pnpm --dir web run build:offline
pnpm --dir web run preview -- --host 127.0.0.1 --port 4173
```

Both the web app and single-file `verdict-margin-offline.html` emit to `web/dist/`. Pushing to `main` deploys automatically to [GitHub Pages](https://timnie.github.io/verdict-margin/) only after all CI verification gates pass.

```sh
# Full local verification gates (mirrors .github/workflows/ci.yml)
python3 fixtures/gen_corpus.py
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -p ad-wasm -- -D warnings
node fixtures/eval/preview_export_parity.mjs
node fixtures/eval/fact_relations.mjs
node fixtures/eval/holdout.mjs
node fixtures/eval/holdout.mjs --v2
node fixtures/eval/holdout.mjs --v3
node fixtures/eval/holdout.mjs --v4
node fixtures/eval/holdout.mjs --v5
node web/tests/versions.mjs
node fixtures/eval/score_eval.mjs
node fixtures/eval/real_world_check.mjs
node web/tests/e2e.mjs
```

---

## License, Baseline & Contributing

- **This repository (`timnie/verdict-margin`)** is fully open source under the [MIT License](LICENSE).
- **[`timnie/acceptance-desk-public`](https://github.com/timnie/acceptance-desk-public)** is the read-only historical v1 baseline oracle kept solely for historical regression and benchmark comparisons.
- See [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md), [docs/SPEC.md](docs/SPEC.md), [CI Workflow](.github/workflows/ci.yml), and [SECURITY.md](SECURITY.md).
