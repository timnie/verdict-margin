# Verdict Margin: Living Specification

Offline-first manuscript revision audit desk (Rust + WebAssembly + zero-framework TypeScript) for theses, research papers, and policy reports.

## 1. Product Goal & Design Constraints

- Help serious writers audit AI revisions at high speed and high confidence without drowning in diff noise or explanatory prose.
- **Zero-Backend, Local-First (`$0` infra)**: Default review and export never send manuscript content off-device. IndexedDB stores rounds and `.docx` baselines locally. Copying review material to an external AI or sending it through an optional direct API is a separate user action, not part of default review.
- **Clean-Slate Schema**: No v1/Python compatibility layers or legacy lexicon fallbacks.
- **Zero Meta-Prose**: Never generate AI explanatory paragraphs or redundant UI subtitles. Collapsed rows stay single-line; only the 1 active judgment/group expands in place.

## 2. Key Product Design

- **Default Landing**: Opens directly to a two-slot import screen (`原稿` / `AI 改稿`), with optional `继续上次` when local state exists and a separate `试用示例` entry.
- **WYSIWYG SafeDefault Parity**. Rust assigns each change a pending disposition after risk and structural checks. Only `Typography` authorizes a pending edit in the preview, clean Word, Markdown, text, next baseline and finalized cumulative view. `Review` prioritizes risk evidence. `Keep` preserves unproven wording until the author approves it. Missing proof and AI folding never authorize a revision. The wording sweep covers only pending `Keep` items in this draft, with explicit confirmation and one undo. Single-use checkout approval applies only to the requested download.
- **Fact evidence.** The local engine compares subject and value pairs, ratios, SI quantities, directed comparisons, population qualifiers, source placement and definitions with subsequent usage. Each supported change carries before and after evidence. Exact arithmetic, inverted equivalent comparisons and reordered independent pairs can suppress a false alarm. They still require the author to authorize the change. This analysis covers specific forms and cannot establish general semantic equivalence.
- **Review Rhythm & Direct Manipulation**:
  - On desktop, the left page shows the settled text. Hold `Space` in the manuscript for the original. The right pane shows the change list during normal review. `T` collapses it so the manuscript stays in focus; press `T` again to restore it. Selecting fragments previews them there until confirmation. Confirm, cancel and toolbar undo return focus to the sentence. `J` and `K` navigate pending changes.
  - At 760 px and below, keep the original, received and settled views and inline fragment controls. Moving back to desktop restores the settled text. Double-click a sentence for manual editing. Automatic advance is optional.
- **Finish, Multi-Round & Structural Safety**:
  - The topbar counts outstanding review items once each (`待审 N 处`). Protected wording is counted separately. Checkout includes both and names the number of remaining fragments in partial decisions. Only unresolved fragments may be included by the single-use override. Explicit keeps and independently typed fragments survive it. Opening the preview shows the final wording for each affected item. Changing the policy updates that wording. A partially reviewed group stays active until its remaining occurrences are settled.
  - Clicking `下载审定稿` downloads `.docx`/`.md` directly in one click when no protected edits or `.docx` structural changes remain; otherwise it opens the checkout dialog (single-use opt-in for unreviewed edits, plus explicit approval for footnotes/endnotes/media/headers/footers). Normal downloads never advance rounds or mutate the rulebook.
  - A download records the resolved text, clean Word baseline if available, approved notes, decisions, typography eligibility, policy, prior refusals, SHA-256 digests of text and clean Word when present, round, parent, algorithm and rulebook digest. Unchanged work uses this delivery for the finalized cumulative view and next round. After changes, the cumulative view uses the current safe projection. If the two drafts differ the author chooses the R2 baseline. Reusing a refusal requires a unique exact match with unchanged paragraph context and an explicit action. Similar relationships, duplicate text and changed neighboring paragraphs provide evidence for review.
  - Restore requires unique alignment keys against both exact documents and matching atomic layouts. Missing, duplicate or invalid anchors leave the affected choices pending. Unmatched decisions, notes and prior voting records remain available for local download across subsequent saves. Withdrawing a typography proof prevents automatic reuse of the previous delivery.
  - Starting the next round auto-populates the locked previous-round finalized `.docx`/text (`底稿：第 N 轮审定稿` + `更换底稿`). Cumulative view defaults to `初稿 → 第 N 轮审定版` with an explicit toggle for `收到改稿`.
- **Cross-Tab & Local Data Safety**: Atomic IndexedDB version checks (`putRoundIfCurrent`) + `BroadcastChannel`/`storage` sync block stale-tab writes and exports until synced. Permanent local-data clearing requires modal confirmation naming all lost categories and invalidates active sessions across tabs.

### Frontend UI and copy acceptance

Use Apple HIG as a reference for hierarchy, clear actions, and readability, not as a mandate to imitate native controls or add glass effects. Applies to the landing page, review desk, settings, and dialogs. See [Writing](https://developer.apple.com/design/human-interface-guidelines/writing), [Typography](https://developer.apple.com/design/human-interface-guidelines/typography), [Alerts](https://developer.apple.com/design/human-interface-guidelines/alerts), and [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility).

- **One job per surface.** The landing page gets users to import or try a sample; the review desk keeps the manuscript and current decision in view; settings hold optional controls. Give the current task one visually primary action. Keep the manuscript more prominent than its controls. Use spacing and type hierarchy before adding borders, nested cards, or badges. Show each status once in its most relevant place.
- **No standing helper copy by default.** Remove subtitles, gray captions, or tooltip-only instructions that repeat headings, labels, status, or buttons. Fix unclear labels or placement before adding an explanation. Keep optional help on demand. A persistent sentence earns its place only if removing it would hide a consequence, a prerequisite, or what to do next. Keep required information beside the action, at readable size and contrast.
- **Dialogs are for decisions.** Use a specific title and buttons that name the outcome, such as `下载审定稿` or `清除本地数据`. Describe only what changes, what is at risk, or how to recover. Use inline feedback for recoverable errors, and reserve blocking dialogs for decisions that require confirmation. For AI review, disclose the actual content categories before copying or sending: original and revised passages, and any pinned wording or prior rejections included. Make the exact payload inspectable before the action. A green test for reply parsing does not replace a test that the preview and clipboard payload match.
- **UI review gate, separate from automated CI.** For changed screens and dialogs, walk the task on desktop and at 390 px in light and dark mode, and at 125% desktop zoom. Verify readable text, no clipping or overlap, visible keyboard focus, and no meaning conveyed by color alone. On each default state, check that the next action and its consequence are clear without reading duplicated copy. For error or confirmation states, check that recovery and essential disclosures are visible before acting.

## 3. Executable Acceptance Standards (Enforced in CI)

All automated invariants run in `.github/workflows/ci.yml`:

| Gate | Enforcing Suite |
| --- | --- |
| Lossless round-trip, paragraph break conservation, UTF-8 span monotonicity, OOXML fidelity, undo/redo commutativity, atomic pill surgery, `SafeDefault` non-leakage, both-sides Word TOC & `PAGEREF`, N-to-1 merge & list numbering, `<6`-char standalone inserts, single-vote/2-round rulebook isolation, Sniper signed allowlist | `cargo test --workspace` (`crates/ad-core/tests/invariants.rs`, `crates/ad-mcp/tests/gatekeeper.rs`) + `cargo clippy` (native & `wasm32`) |
| Generated fact changes, conservative equivalences, typography, silent writes and scripted review decisions per 10,000 original Unicode code points | `node fixtures/eval/fact_relations.mjs` |
| Frozen synthetic holdout, alerts, false alarms, review load, per-10,000 labelled risks, repeated rounds | `node fixtures/eval/holdout.mjs` (v1 regression), `node fixtures/eval/holdout.mjs --v2` (v2 regression), `node fixtures/eval/holdout.mjs --v3` (typed regression), `node fixtures/eval/holdout.mjs --v4` (frozen relation pairs with per-family attribution) |
| Partial decisions, footnotes, delivery snapshots and R2 reimport | `node web/tests/versions.mjs` |
| TS preview `resolveChangeText` byte-for-byte parity with Rust `SafeDefault` merge & patched 50k `.docx` | `node fixtures/eval/preview_export_parity.mjs` |
| 80-item bilingual hard eval (`F1 = 100%`, `FPR = 0%`) & 31k-char noise harness (`<= 1.0 FP/10k`, slot pairing `4/4`) | `node fixtures/eval/score_eval.mjs` + `node fixtures/eval/real_world_check.mjs` |
| Live `.docx` 3-state parity, 1-click download vs footnote modal, 2-tab overwrite/export lock, confirmed clear invalidation, rapid-click persistence, 180+ char expand & non-color-only delta highlight, `390×844` zero overflow, 0 console errors | `node web/tests/e2e.mjs` |

## 4. Next Human Release Gate (Phase 2.3)

- Blind 5-writer pretest (real thesis `.docx` drafts, zero UI hints: import -> judge -> undo -> download -> next round -> ask *"without opening Word, which sentence is in your downloaded file?"*), followed by randomized Word Compare crossover validation. Tauri desktop shell stays deferred until real usage justifies it.
