# Changelog

All notable changes to **Verdict Margin** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- 18-preset, 5-protocol BYOK engine (`Auto`, `OpenAI Chat`, `OpenAI Responses`, `Anthropic`, `Gemini Native`) covering global clouds, Chinese clouds, Azure OpenAI, local Ollama / LM Studio, and custom relays, with smart Base URL normalization, reasoning-model `thinking` / `<think>` block stripping, bounded `429`/`502`/`503`/`529` backoff, live model discovery, latency probing, per-preset profile storage, Session-Only Key (`sessionStorage`) isolation, and automated coverage in `web/tests/byok.mjs`.

### Fixed
- Persisted **False positive** (`标为误报`) updates reliably across page reloads.
- Resolved a `drainPersistQueue` race condition during rapid consecutive state saves.
- Added an offline WASM SHA-256 fallback for environments without `crypto.subtle` (such as `file://` or non-HTTPS origins).
- Enabled Header/Footer diff preview in the structural review drawer and ensured schema-valid textbox XML generation on `.docx` write-back, verified across 17/17 Chrome E2E scenarios (`verdict-margin-offline.html` `1,816.2 KiB` / `1.86 MB`; `ad_wasm_bg.wasm` `1,048.0 kB` raw / `409.3 kB` gzip).

## [0.3.0] - 2026-12-19

### Added
- **Single-Surface Editorial Workbench**: Centered manuscript sheet with inline tracked changes (strictly preserving `span.textContent === exportedText` via CSS `::after`), collapsible 256 px triage rail (`内容风险` / `AI 套话` with 1-click reject-all / `措辞调整`), single floating `.verdict-card`, progressive partial-adoption drawer, `Space` original X-ray, `T` focus mode, and responsive `390px` slide-over drawer + bottom glass nav bar.
- **100% Structural Semantic Recall Across `holdout v1–v5`**: Generalized implicit semantic relation frames in `crates/ad-core` (separating severity valence vs intensity scales, constraining Chinese population groups, VO/SV temporal rotations, active/passive phrasal relations, distributive-singular ↔ collective-plural collaboration, and multiplicative reciprocals), lifting `holdout v5` recall from `70.37% (19/27)` to **`100% (27/27)`** (`165/165` across `v1–v5`, `0%` false positives, `0` leaks) and enforcing the `100%` v5 gate in CI.
- **Complex Word OOXML & Legacy ZIP Torture Suite**: Added `crates/ad-core/tests/invariants/ooxml_complex.rs` (including a 128-case `proptest`) verifying lossless handling of nested/merged tables, pre-existing `w:ins`/`w:del` tracked changes, OMML math (`m:oMath`), `mc:AlternateContent` textboxes, headers/footers/footnotes/endnotes, legacy non-UTF-8 (CP437/GBK) ZIP media entry names, trailing EOCD padding, and DEFLATE uncompressed-size validation.
- **Zero-Dependency Offline-First PWA & Social Metadata**: Installable web app manifest (`manifest.webmanifest`), same-origin service worker (`sw.js`, skipped cleanly on `file://` and single-file offline bundles), crisp brand icon (`icon.svg`), and OpenGraph / Twitter Card preview (`og-preview.png`).
- **Open-Source Documentation & Governance**: Added native-English [README.en.md](README.en.md) with bilingual toggle, GitHub Issue Forms & PR template (`.github/ISSUE_TEMPLATE/`, `.github/PULL_REQUEST_TEMPLATE.md`), [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) private advisory link, and consolidated public hosting by archiving the legacy `verdict-margin-preview` repository with redirect.

### Changed
- **−21% WASM Footprint & Zero-Unsafe Streaming ZIP**: Replaced heavyweight `zip`/`toml` dependencies in `crates/ad-core` with a zero-unsafe streaming PKWARE/ZIP64/data-descriptor reader + raw-passthrough writer and `basic-toml`, shrinking `ad_wasm_bg.wasm` from `1,326.6 kB` (`511.8 kB` gzip) to **`1,048.0 kB` raw / `409.2 kB` gzip** (`−21.0%` / `−20.0%`) and `verdict-margin-offline.html` to **`1,780.3 KiB`** while maintaining `13.6 ms` (50k) / `26.9 ms` (100k) `.docx` audit latency.
- **60fps Virtualized Sidebar & Incremental Proofsheet Patching**: Virtualized `#margin-rail` to a constant 22 mounted rows (115 DOM nodes, `−95.1%` on 50k / `−97.6%` on 100k), added incremental layout patching (`computeSafeLayoutGaps` verified byte-identical to Rust across 50k/100k profiles), and pruned dead CSS, cutting live Chrome verdict click latency to p50 **`1.8 ms` JS / `8.1 ms` TaskDuration** (50k) and **`2.0 ms` JS / `9.4 ms` TaskDuration** (100k).
- **Accessibility & CI Reliability**: Fixed heading hierarchy (`h1` count) and ARIA labels in `web/index.html`, preserved isolated Chrome process-group cleanup in `web/tests/e2e.mjs`, and unified GitHub Pages deployment into `.github/workflows/ci.yml` (`deploy-pages`, `needs: verify`, including `verdict-margin-offline.html`).

## [0.2.0] - 2026-12-14

### Added
- Initial public MIT open-source release of **Verdict Margin** (`timnie/verdict-margin`).
- Pure Rust/WebAssembly local-first manuscript audit engine (`ad-core`, `ad-wasm`, `ad-cli`, `ad-mcp`) with zero-backend execution (`$0` infra).
- **SafeDefault Non-Leakage Invariant**: Unreviewed AI edits default to keeping original manuscript text on export; only provably equivalent typography auto-adopts.
- Sub-sentence atomic partial adoption, surgical OOXML write-back (clean `.docx` and native Word Track Changes `.docx`), and byte-for-byte preview/export parity (`preview_export_parity.mjs`).
- Structured fact-relation analysis (`holdout v1–v4` 100% recall / 0% FP / 0 leaks, `score_eval` F1 100% / FPR 0%, `real_world_check` `0.00 FP/10k`).
- Multi-round review state with atomic IndexedDB cross-tab conflict lock, personal editing rulebook (`SKILL.md` / `CLAUDE.md` / `.cursorrules`), optional opt-in external AI verification (`复核原意`) with signed batch allowlist, and standalone single-file `verdict-margin-offline.html`.
- Automated CI verification pipeline and GitHub Pages deployment (`https://timnie.github.io/verdict-margin/`).
