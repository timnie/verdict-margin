<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/hero-header-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/hero-header-light.svg">
    <img alt="Verdict Margin" src="docs/hero-header-light.svg" width="100%">
  </picture>

  <p>
    <a href="README.md">中文</a> / <strong>English</strong>
  </p>

  <p>
    <a href="https://github.com/timnie/verdict-margin/actions/workflows/ci.yml"><img src="https://github.com/timnie/verdict-margin/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT"></a>
    <a href="#architecture"><img src="https://img.shields.io/badge/Engine-Rust%20%2B%20WASM-d97706.svg" alt="Rust + WebAssembly"></a>
    <a href="SECURITY.md"><img src="https://img.shields.io/badge/Privacy-Local--First%20%7C%20%240%20Backend-059669.svg" alt="Local-First"></a>
  </p>

  <p>
    <strong>Judgment must be able to accompany all your thoughts.</strong><br>
    AI can rewrite 50,000 words in a second. It won't defend a single falsified claim for you.
  </p>

  <p>
    <a href="https://timnie.github.io/verdict-margin/"><strong>Open Live App</strong></a> |
    <a href="https://timnie.github.io/verdict-margin/?demo=partial"><strong>30-Second Sub-Sentence Demo</strong></a> |
    <a href="https://timnie.github.io/verdict-margin/verdict-margin-offline.html"><strong>Offline Single HTML</strong></a> |
    <a href="docs/PRODUCT_THINKING.md"><strong>Design Essay (zh-CN)</strong></a>
  </p>
</div>

Verdict Margin is a local-first manuscript audit and Word revision workbench that runs directly in the browser. Drop in your original draft and the AI revision, and a Rust/WASM engine surfaces altered numbers, citations, causal upgrades, and scope leaps in under 14 milliseconds. You adjudicate inline inside the prose, including splitting edits within the same sentence, and anything you do not explicitly approve reverts to your original wording on export.

<p align="center">
  <img alt="Verdict Margin walkthrough showing sub-sentence partial adoption, Space original X-ray, and T focus mode" src="docs/demo-flow.webp" width="100%">
</p>

<details>
<summary>View light and dark 2× Retina screenshots</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/workbench-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/workbench-light.png">
  <img alt="Verdict Margin single-surface editorial workbench with collapsible risk rail, inline tracked changes, and floating verdict card" src="docs/workbench-light.png" width="100%">
</picture>
<br><br>
<img alt="Sub-sentence partial adoption drawer adopting 74.2% while keeping the cautious original qualifier" src="docs/demo-partial-adopt.png" width="100%">
</details>

---

## SafeDefault and Sub-Sentence Partial Adoption

When an LLM polishes a thesis chapter, research memo, or policy brief, the highest-risk errors appear inside otherwise useful sentences: updating `68.4%` to `74.2%` while quietly turning *"do not establish"* into *"conclusively prove"*.

Word Track Changes, Google Docs Suggestions, and ChatGPT Canvas share an optimistic default: any edit you forget to reject ships in the draft. Across 50,000 words, one lapse in attention puts an unverified claim under your name.

Verdict Margin reverses that polarity (**SafeDefault**). Unreviewed edits revert to your original text on export; only provably meaning-preserving typography (punctuation and whitespace normalization under plain-prose checks) auto-adopts. On-screen prose matches the exported `.docx` byte for byte: adopt `74.2%`, reject *"conclusively prove"*, and the surgical OOXML writer patches only that single span while leaving surrounding styles, tables, equations, and footnotes intact.

| Dimension | Word Compare / Track Changes | Google Docs Suggestions / ChatGPT Canvas | **Verdict Margin** |
| :--- | :--- | :--- | :--- |
| Sub-sentence splitting | Paragraph-level or fragmented token chunks | Whole-block replacement only | Adopt `74.2%` while keeping *"do not establish"* inside the same sentence |
| Default when you miss an item | Missed edits slip into the final document | Unrejected edits remain in the draft | **SafeDefault**: unreviewed edits keep original text; only provably equivalent typography auto-adopts |
| Semantic risk triage | Flat document order | No structured risk ranking | Local Rust engine prioritizes numbers, citations, causality, negation, scope leaps, deletions, and AI clichés |
| Privacy & server footprint | Local desktop install | Cloud upload and account required | 100% in-browser Rust/WASM: zero uploads, zero accounts, `$0` backend |
| 50,000-char `.docx` speed | Multi-second, brittle on complex XML | Cloud latency, sluggish long docs | **13.6 ms** full audit, **3.5 ms** OOXML write-back, **8.1 ms** per verdict click |
| Cross-round relapse memory | None | Models re-introduce rejected phrasing next round | Local rulebook syncs to bound `SKILL.md` on rule updates and catches next-round relapses |

---

## Human-in-the-Loop and Skill Creator 2.0

Anthropic's Skill Creator 2.0 established a clear pattern for model supervision: distill recurring human corrections into an inspectable, eval-tested `SKILL.md` that governs the next generation.

Verdict Margin implements this workflow for long-form writing across `crates/ad-core/src/workspace.rs`, `web/src/dialogs.ts`, and `web/src/engine.ts`:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/hitl-loop-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/hitl-loop-en-light.svg">
  <img alt="Verdict Margin Human-in-the-Loop and Anthropic Skill Creator 2.0 Architecture Diagram" src="docs/hitl-loop-en-light.svg" width="100%">
</picture>

- A recurring cliché or phrasing graduates into `blocked_terms` only after you reject it at least twice and more often than you accept it. Marking an alert **False positive** decays its weight (`+2` accepts) and dismisses its anchor. Changing your mind in Round 2 subtracts only Round 2's vote (`record_round_diff`), preserving Round 1's history.
- Rejecting high-risk edits (dropped hedges, causal upgrades, scope leaps, substantial deletions) automatically pins the original claim to `pinned_boundaries` when the round is saved to rules, and you can select any passage to **Save as rule** immediately.
- Open `⋯ -> Editing rules…` and click **Bind local SKILL.md** (via the browser File System Access API). Whenever rules update (clicking **Save round to rules**, advancing to the next round, marking **False positive** or **Save as rule**, or editing/importing in the rules dialog), the updated rulebook writes straight back to your bound `SKILL.md` on disk, ready for Claude Code, Cursor, or `ad-mcp`. You can also export `SKILL.md`, `CLAUDE.md`, or `.cursorrules` on demand.
- If the next round paraphrases a rejected claim back into the same passage, the engine matches both verbatim spans and sentence anchors, placing the relapse at the top of **Risks**.

---

## Optional External AI Deep Audit (BYOK) and Privacy Boundary

Default auditing, diffing, rulebook persistence (local IndexedDB), and Word export run **100% on your device** without accounts, telemetry, or API keys.

When an edit rewrites a full sentence (`SubstantiveRewrite`) without altering numbers, negation, causality, or known fact-relation frames, you can optionally open **Verify meaning** in the sidebar footer:

- Default mode requires no API key: copy the selected excerpts into any AI chat and paste the response back, or configure your own model endpoint in **Advanced: Direct API** (BYOK).
- Includes 18 curated presets across global clouds (OpenAI, Anthropic Claude, Google Gemini, OpenRouter, xAI Grok, Groq, Mistral, Together AI), Chinese clouds (DeepSeek, Alibaba DashScope / Qwen, Volcengine Ark / Doubao, Moonshot / Kimi, Zhipu GLM, SiliconFlow), and local or enterprise endpoints (Azure OpenAI, Ollama `127.0.0.1:11434`, LM Studio `127.0.0.1:1234/v1`, and custom One-API / New-API / vLLM / llama.cpp relays).
- Supports 5 wire protocol modes (`Auto`, `OpenAI Chat`, `OpenAI Responses`, `Anthropic`, `Gemini Native`), smart base URL normalization (append `#` to keep a URL verbatim), automatic reasoning-model compatibility with `thinking` / `<think>` block stripping, bounded `429`/`502`/`503`/`529` backoff, live model discovery, and latency connection probing.
- Profiles save per preset, with an optional **Session-Only Key** mode (`sessionStorage`) that immediately scrubs API keys from `localStorage`. The exact payload is inspectable before copying or sending; returned verdicts must pass a SHA-256 batch token (`VM-BATCH`) and verbatim source quote checks, and an external model's `faithful` label **never** auto-authorizes writing a revision into your exported draft.
- Full security model and private disclosure channel: [SECURITY.md](SECURITY.md).

---

## Three Ways to Start

### 1. Try it in 30 seconds (no files needed)

Open the [sub-sentence partial adoption demo](https://timnie.github.io/verdict-margin/?demo=partial) and switch language to `EN` from the top-right `⋯` menu if your browser defaults to Chinese:

1. The **Choose parts…** drawer opens automatically on the first sentence (if your browser starts in Chinese and you switch to `EN` in `⋯`, the English sample reloads collapsed, so click **Choose parts…** once). Check only `68.4% → 74.2%`, leave *"do not establish → conclusively prove"* unchecked, and confirm.
2. Hold `Space` anywhere in the prose to X-ray the untouched original; release to return to your settled wording.
3. Press `T` to collapse the triage rail into single-sheet focus mode.
4. Click **Download final** to open the export confirmation dialog (remaining sample items stay original under SafeDefault) and export the finalized `.md` to verify the sentence matches what you see on screen.

### 2. Run a 3-minute real Word review

Open the [live app](https://timnie.github.io/verdict-margin/) and drop your original and AI-revised `.docx` files (or `.md` / `.txt`, or pasted prose). Once inside the manuscript, every action is available from the keyboard:

| Key | Action | Key | Action |
| :--- | :--- | :--- | :--- |
| `R` / `−` | Keep original | `E` | Edit sentence inline |
| `A` / `+` | Adopt edit | `Space` (hold) | X-ray original manuscript |
| `J` / `K` or `↑` / `↓` | Step through pending / all changes | `T` | Toggle sidebar (focus mode) |
| `Enter` | Open **Choose parts…** or focus verdict card | `Z` / `⌘Z` | Undo (`⇧⌘Z` redo) |
| `⌘↵` / `Ctrl+↵` | Focus **Download final** | `?` / `Esc` | Shortcuts sheet / close drawer |

When no unreviewed edits remain (neither risks/clichés nor pending kept wording) and no structural parts (footnotes, headers, media) changed, **Download final** writes a clean `.docx` in one click; otherwise it opens the export confirmation dialog first. Expand **More exports & next round** for native Word Track Changes (`*-tracked.docx`), next-round feedback Markdown, or **Start next round from this version** to lock your settled `.docx` as the Round 2 baseline.

### 3. CLI, MCP Gatekeeper, and Offline PWA

#### Command-line audit (`ad-cli`)

`ad-cli` handles any mix of `.docx`, `.md`, and `.txt` for terminal triage, CI pipelines, and scripted Word export:

```sh
# Audit a manuscript pair and print risk breakdown
cargo run --release -p ad-cli -- fixtures/examples/en/long_original.txt fixtures/examples/en/long_revised.txt --locale en

# Emit machine-readable JSON (tier1/tier2/tier3 counts and per-kind breakdown)
cargo run --release -p ad-cli -- orig.docx revised.docx --locale en --json

# Export SafeDefault clean Word or native Track Changes Word (requires .docx original)
cargo run --release -p ad-cli -- orig.docx revised.docx \
  --export-clean settled-clean.docx \
  --export-tracked review-tracked.docx \
  --author "Verdict Margin"
```

Full usage: `ad-cli <orig> <rev> [--repeat N] [--locale zh-CN|zh-TW|en] [--json] [--export-clean <path>] [--export-tracked <path>] [--author <name>]`.

#### Proof-carrying MCP gatekeeper (`ad-mcp`)

`ad-mcp` runs a JSON-RPC 2.0 MCP server over stdio (`protocolVersion: 2024-11-05`) so coding and writing agents must clear your `SKILL.md` and Rust invariants before handing you a revision:

```sh
# Initialize ~/.verdict-margin/SKILL.md, run self-check, and print MCP config (--write updates ~/.cursor/mcp.json and ~/.claude.json)
cargo run --release -p ad-mcp -- init --write
```

| Tool | Arguments | Behavior |
| :--- | :--- | :--- |
| `get_guardrails` | `skill_md_path?`, `locale?` | Loads `SKILL.md` (defaulting to `~/.verdict-margin/SKILL.md`) and returns the compiled anti-drift revision `contract`, `blocked_terms`, `pinned_boundaries`, and `rejected_claims_count`. |
| `audit_revision` | `orig`/`orig_path`, `rev`/`rev_path`, `skill_md_path?`, `attempt?`, `locale?`, `authorized_changes?` | Hard-blocks AI clichés, defensive hedges, and previously rejected claims; blocks unverified Tier-1 semantic mutations unless backed by a verbatim `orig_quote` (>= 6 chars) verified in Rust against the original text (`invalid_proofs` rejects fabricated quotes). Returns `REJECT_AND_REWRITE` while `attempt < 2`, then trips a circuit breaker (`circuit_breaker_triggered: true`, `PASS_TO_HUMAN_REVIEW`) at `attempt >= 2`. |

#### Air-gapped and offline installs

Open the [hosted app](https://timnie.github.io/verdict-margin/) in Chrome, Edge, or Safari to install it as an offline PWA; its same-origin Service Worker caches the shell and WASM engine locally. For air-gapped machines, download [`verdict-margin-offline.html`](https://timnie.github.io/verdict-margin/verdict-margin-offline.html) (1.82 MB with the full Rust/WASM engine embedded), copy it over, and double-click to audit and export `.docx` directly over `file://`.

---

## Measured Performance and Quality Gates

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmarks-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/benchmarks-en-light.svg">
  <img alt="Verdict Margin 50k-char docx empirical performance and quality gates chart" src="docs/benchmarks-en-light.svg" width="100%">
</picture>

Every number below comes from reproducible benchmark and CI suites in v0.3.0:

| Gate / Benchmark | Measured Result | Command |
| :--- | :--- | :--- |
| 50,000-char `.docx` engine latency | **13.6 ms** warm median audit (41.2 ms cold), **3.5 ms** OOXML write-back, **7.1 ms** rule refresh | `node web/tests/measure.mjs` |
| 100,000-char `.docx` engine latency | **26.9 ms** warm median audit, **6.3 ms** OOXML write-back | `node web/tests/measure.mjs` |
| WASM & offline bundle footprint | `ad_wasm_bg.wasm` **1,048.0 kB raw / 409.2 kB gzip** (−21.0% / −20.0% vs initial build); standalone offline HTML **1,780.3 KiB (`1.82 MB`)** | `pnpm --dir web run build:offline` |
| Frontend shell & 60fps long-doc UI | Zero runtime frameworks (**93.0 kB gzip** shell); 50k `.docx` **2,904** DOM nodes (sidebar virtualized to constant 22 rows / 115 nodes), verdict click p50 **1.8 ms JS / 8.1 ms TaskDuration** (100k: **2.0 ms / 9.4 ms**) | `pnpm --dir web run build` + `node web/tests/e2e.mjs` |
| `holdout v1–v5` (165 paired cases) | **165/165 (100% recall), 0% false positives, 0 leaks** (including 27 implicit paraphrases in v5) | `node fixtures/eval/holdout.mjs [--v2..--v5]` |
| Fact relations & bilingual evals | `fact_relations` **900/900 intercepted, 0 leaks**; `score_eval` (80 hard bilingual cases) **F1 = 100%, FPR = 0%**; 31,798-char real-world noise check **0.00 FP / 10k chars** | `fixtures/eval/{fact_relations,score_eval,real_world_check}.mjs` |
| Preview/export parity & OOXML fidelity | All **554** changes in 50k `.docx` match byte for byte; 128-case `proptest` torture suite covers nested/merged tables, existing `w:ins`/`w:del`, headers/footers/footnotes, OMML math, textboxes, legacy non-UTF-8 ZIP media names with zero XML corruption; Chrome E2E **17/17 passing, 0 console errors** | `preview_export_parity.mjs` + `cargo test` + `web/tests/e2e.mjs` |

For the full design rationale (deleting dual-pane diffs, frontend frameworks, and a backend, and drawing the boundary between deterministic local rules and optional external AI verification), read [docs/PRODUCT_THINKING.md](docs/PRODUCT_THINKING.md) (in Chinese) and the historical logs in [docs/architecture-measurements.md](docs/architecture-measurements.md).

---

## Architecture

```text
crates/
├── ad-core/     # Pure Rust engine: paragraph/atomic alignment, fact-relation frames, zero-unsafe streaming ZIP/OOXML patcher, SafeDefault merge
├── ad-wasm/     # Browser WebAssembly bindings ($0 backend local compute)
├── ad-cli/      # Command-line audit and .docx export utility
└── ad-mcp/      # Proof-carrying MCP gatekeeper server for AI agents
web/
├── src/         # Zero-dependency TypeScript workbench (single-surface prose sheet, 22-row virtualized rail, IndexedDB cross-tab lock)
├── public/      # Installable PWA manifest, same-origin Service Worker, SVG icon
├── scripts/     # build_offline.mjs (zero-dependency single-file offline HTML packer)
└── tests/       # e2e.mjs (17 Chrome CDP scenarios), byok.mjs (18 presets & multi-protocol suite), and long-document performance harnesses
fixtures/eval/   # holdout v1–v5, fact relations, bilingual evals, noise check, and 50k preview/export parity gates
```

---

## Local Build and Full Verification

Prerequisites: Rust stable, Node.js 22, pnpm 10, and Chrome / Chromium (override with `CHROME_BIN`).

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

Both the web bundle and standalone `verdict-margin-offline.html` emit to `web/dist/`. Commits to `main` deploy automatically to [GitHub Pages](https://timnie.github.io/verdict-margin/) after every CI verification gate passes.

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
node web/tests/byok.mjs
node fixtures/eval/score_eval.mjs
node fixtures/eval/real_world_check.mjs
node web/tests/e2e.mjs
```

---

## License and Further Reading

This repository (`timnie/verdict-margin`) is open source under the [MIT License](LICENSE).

Further reading: [Product & Architecture Essay (zh-CN)](docs/PRODUCT_THINKING.md) | [Living Spec](docs/SPEC.md) | [Architecture Measurements](docs/architecture-measurements.md) | [CHANGELOG.md](CHANGELOG.md) | [CONTRIBUTING.md](CONTRIBUTING.md) | [SECURITY.md](SECURITY.md) | [CI Workflow](.github/workflows/ci.yml)
