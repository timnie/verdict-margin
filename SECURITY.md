# Security & Privacy Model

Verdict Margin is built as a **zero-backend, local-first** manuscript audit desk (`$0` server infrastructure).

## Core Data Boundaries

1. **Default Review & Export Stay 100% On-Device**
   - File parsing (`.docx` / `.md` / `.txt`), alignment, semantic risk scoring, partial adoption, and clean/tracked `.docx` export all execute locally inside the browser via compiled Rust WebAssembly (`ad-wasm`).
   - No account, login, telemetry, analytics script, or cloud API key is required or loaded.
   - Multi-round review history, personal editing rules, and `.docx` baselines are stored only in the browser's local IndexedDB and can be permanently wiped in one confirmed action (`⋯ -> 清除本机数据…`).
   - The standalone single-file build (`verdict-margin-offline.html`) embeds the WASM engine and runs completely air-gapped via `file://`.

2. **Explicit Opt-In for External AI Verification (`复核原意`)**
   - External AI verification is strictly opt-in and never runs automatically during import or review.
   - Before copying or sending anything, the dialog discloses every category included (selected original/revised excerpts, pinned wording, prior rejections) and allows inspecting the exact full payload (`查看完整复制内容`).
   - Results returned from an external AI are strictly validated against a signed batch allowlist (`SNIPER_BATCH_MISMATCH` / `SNIPER_BATCH_MISSING`) and **never** auto-authorize changes into the exported manuscript.
   - When using Direct API (BYOK), provider profiles and API keys are stored per preset in local browser storage by default. Enabling **Session-Only Key** switches key storage to `sessionStorage` (cleared when the tab closes) and immediately scrubs all saved keys from `localStorage`. Running **Clear Local Data** (`⋯ -> 清除本机数据…`) wipes IndexedDB, `localStorage`, and `sessionStorage` credentials together.

3. **SafeDefault Non-Leakage Invariant**
   - Unreviewed AI edits default to keeping the original manuscript text on export (`SafeDefault`). Only verified typography-equivalent adjustments auto-adopt.
   - Any single-use override to include unreviewed edits applies strictly to that single download action and resets immediately afterward.

## Reporting a Security or Privacy Issue

If you find a data-leakage bug, SafeDefault bypass, or XSS/OOXML injection issue, please report it privately via GitHub **Security → Report a vulnerability** ([open a private security advisory](https://github.com/timnie/verdict-margin/security/advisories/new)) rather than posting a public issue. Include the affected version/commit, minimal reproduction steps, and impact using synthetic examples only; never attach real manuscripts or credentials.
