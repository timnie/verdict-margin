# Review §8 measurements

The baseline and changed columns below describe the isolated architecture experiment with the supplied staged baseline at aa12120. Integrated measurements appear separately at the end. Both used locally rebuilt release WASM and the same synthetic fixtures. No worker, retained WASM session or zero-copy change was made.

## Reproduction

Run the README WASM, web and single-file builds in that order. Use the same harness against each build, with Node 26.13.0 and a local Playwright Core entry point and Chromium headless shell. The offline runner uses a pipe, disables networking and uses a single browser process because this sandbox denied loopback listeners and normal Chromium process rendezvous.

```sh
# Pipe mode also requires these two paths for the full E2E scenarios.
export PLAYWRIGHT_CORE=/path/to/playwright-core/index.js CHROME_BIN=/path/to/chrome-headless-shell
VM_PIPE=1 node web/tests/e2e.mjs
VM_PIPE=1 OFFLINE=1 node web/tests/e2e.mjs
node web/tests/measure.mjs
node web/tests/offline.mjs
node fixtures/eval/preview_export_parity.mjs
cargo test --offline --workspace
```

SHA-256 prefixes for the original and revised files in fixtures/generated are 3c3d2a5b4f56 and 4fce78aa1cc1 for 50k, e4e1496d3542 and f2722f791771 for 100k.

## §8.1 Engine

Six consecutive calls in one Node process per size, 50k first. The table shows the first call and median of calls 2–6 in milliseconds. Audit includes parsing the result. Clean Word export includes serializing the tape and pending decisions. No file I/O is timed. The JS tape payloads were 1,242,245 and 2,481,623 bytes.

| Build | Size | Audit first | Audit warm | Export first | Export warm |
|---|---|---:|---:|---:|---:|
| Baseline | 50k | 42.34 | 12.71 | 13.29 | 4.29 |
| Changed | 50k | 37.28 | 12.65 | 10.96 | 4.16 |
| Baseline | 100k | 26.47 | 25.81 | 8.04 | 7.93 |
| Changed | 100k | 25.84 | 24.96 | 7.79 | 7.68 |

## §8.2 Offline browser

One paired observation per build, 1280 × 800. Each size uses a fresh page in the same browser context. The phases include file selection through review rendering, one adoption, then opening checkout and requesting clean Word export. Each phase includes a 900 ms settling window. Times are milliseconds. Long tasks come from PerformanceObserver. Task is aggregate CDP TaskDuration, layout includes style recalculation, JSON sums instrumented calls of at least 10,000 UTF-16 code units. JS heap and backing storage are CDP samples in decimal MB. Elements counts attached elements. Each cell gives baseline → changed.

| Size and phase | Long tasks | Task | Layout | JSON | Elements | JS heap | Backing |
|---|---|---|---|---|---|---|---|
| 50k import | 57,69 → 57,68 | 186 → 179 | 19 → 19 | 3.3 → 5.6 | 4151 → 4151 | 9.17 → 9.52 | 6.38 → 6.39 |
| 50k adopt | none | 69 → 45 | 13 → 7 | 1.0 → 0.9 | 4149 → 4149 | 12.17 → 12.75 | 6.72 → 6.73 |
| 50k export | none | 29 → 29 | 8 → 8 | 1.1 → 1.1 | 4406 → 4406 | 9.98 → 10.22 | 6.74 → 6.75 |
| 100k import | 68 → 63 | 133 → 112 | 30 → 24 | 4.2 → 4.7 | 7804 → 7804 | 11.10 → 11.17 | 4.75 → 4.97 |
| 100k adopt | none | 62 → 45 | 8 → 8 | 8.6 → 2.5 | 7804 → 7804 | 12.40 → 12.73 | 5.43 → 5.65 |
| 100k export | none | 62 → 38 | 26 → 11 | 3.2 → 1.6 | 8295 → 8295 | 12.27 → 12.56 | 5.46 → 5.67 |

These are diagnostic samples. An intermediate build recorded 122 ms aggregate task time for 100k adoption without a long task. Scheduling, GC, the injected observers and single-process configuration limit comparisons. Heap samples exclude native DOM accounting and cannot establish peak memory. JSON timings exclude Rust serde, WASM boundary copies and IndexedDB cloning. Export timing does not measure disk completion.

**Next experiment.** Repeat each size in ordinary multiprocess Chromium with fresh profiles. Trace at least ten imports with marks around WASM initialization, audit, JSON parsing, first render and persistence. Compare the same precomputed tape rendered alone with audit alone. If rendering reproduces the long tasks, isolate DOM construction and layout first. Prototype a worker only if the engine independently blocks the main thread, then compare time to first actionable decision, long tasks, peak memory, offline startup and export parity on both sizes.

## §§8.3–8.4 Rule refresh

The second part of measure.mjs compares the previous normalized-text re-alignment with reclassification of the existing Word tape on the changed build. Both include JS input and output conversion with one synthetic rejected claim. Warm medians were 10.68 → 9.84 ms at 50k and 23.11 → 21.84 ms at 100k. This excludes UI state checks. The reason to retain the alignment is correctness. The Word automatic TOC test demonstrates a tier difference when Word structure is discarded. The refresh still scans every change, splits revised sentences for relocation and serializes the tape. It does not cache facts or perform selective invalidation.

Saved identity requires both exact normalized documents, both byte spans and paragraph positions, alignment kind, TOC status and atomic delta layout. Duplicate keys on either side, changed texts and missing keys leave sentence choices pending. Pre-change saves have no keys. The integrated build retains unverified choices and notes in the round, flags them for manual review and offers a local JSON download. Rule-only changes reuse the alignment. New imports and resumes still audit inputs. Integrate the new WASM export and web bundle together. Revisit the keys if atomic decisions or alignment metadata change.

## §8.5 Clipboard

The shared regression runs inside the standard browser suite and the offline runner. It covers both contract buttons and review material, missing API, synchronous throw, rejection, deferred success, repeat failure, close and reopen, exact selectable text and focus-triggered reply reads. Tests mock browser clipboard methods, leaving the system clipboard untouched. The offline checks use 1280 and 390 CSS pixels in light and dark modes. Physical touch, OS permission prompts and browser zoom remain unverified.

## Integrated build

Two sequential offline runs per build used the same synthetic Word files and harness described above. The first build already included the four lanes. The final build extracts normalized preview text directly, generates text and clean Word from one parsed WASM input, and builds the pending preview only when opened. The import phase parsed one large tape instead of three. The clean export phase serialized one large tape instead of two. Tracked export still requires another call to produce Word revisions.

| Corpus | Phase | Aggregate task ms before | Aggregate task ms after | Long tasks after, ms |
|---|---|---|---|---|
| 50k | Import | 270, 264 | 205, 190 | 67 + 69, 53 + 67 |
| 50k | Adopt | 123, 119 | 133, 122 | none |
| 50k | Export | 59, 63 | 54, 51 | none |
| 100k | Import | 195, 195 | 157, 157 | 75, 73 |
| 100k | Adopt | 135, 135 | 134, 133 | none |
| 100k | Export | 77, 78 | 66, 66 | none |

At 100k, both initial export runs recorded a 60 ms task. An intermediate build still recorded 51 ms on one run. The final samples cannot establish a latency guarantee. Import still blocks the UI. Adoption still serializes the tape twice in the observation window, including the delayed hash calculation. The 100k checkout contained 8,207 elements before opening the preview, down from 9,313. OS disk completion, physical touch and peak memory remain unmeasured.

The final Node harness measured audit with parsing at 13.41 and 26.68 ms warm medians for 50k and 100k. The standalone clean patch with serialization took 4.46 and 8.04 ms. These isolated patch calls exclude the delivery snapshot. Rule refresh took 10.21 and 22.37 ms versus 11.08 and 24.10 ms for full text re-alignment.

## Fact evidence and preview digest

The following samples include fact evidence and selective rule refresh. The two builds differ in how they compute the storage digest. For variable paragraph gaps the updated preview returns the merged text and gaps from one Rust walk. A digest request can reuse that text only for the same tape, effective decisions and automatic typography IDs. Downloads still resolve their own snapshot.

| Corpus | Aggregate task ms before, import / adopt / export | After, same order | Long tasks after, ms |
|---|---|---|---|
| 50k | 203 / 131 / 50 | 195 / 136 / 54 | Import 59 and 73 |
| 100k | 158 / 129 / 66 | 150 / 124 / 66 | Import 80, export 50 |

In one offline run per build, large JSON stringifications during adoption went from two to one. Returning the merged text caused a large JSON parse at 100k. The mixed task times do not show a consistent latency improvement. Import still blocks the main thread. These are aggregate task durations over the harness observation windows. They do not measure time to paint or completion of a physical download.

Six consecutive Node runs on the updated build gave warm medians over runs 2–6 of 14.28 / 28.18 ms for audit plus parsing and 4.48 / 7.96 ms for patch plus serialization at 50k / 100k. Full text re-alignment took 12.10 / 25.71 ms and rule refresh took 6.78 / 13.38 ms. Rule refresh reuses unaffected sentence evidence and alignment. It still traverses the tape to evaluate term candidates, history and grouping.

## Sections 10 and 11. Paired release audit

### Reproduction

Use a separate copy of the pre-integration working tree and the current one. The local baseline used commit `aa12120` plus the saved pre-integration unstaged patch and untracked files, including the safe default fix. Use identical local dependencies in both copies. Build each with the same Rust wasm-release profile, wasm-bindgen flags and Vite offline packer. In the current tree, point `BEFORE` at the built earlier root and set the two browser variables above.

```sh
node fixtures/eval/holdout.mjs "$BEFORE"
node fixtures/eval/holdout.mjs
node web/tests/paired-browser.mjs "$BEFORE" > paired.jsonl
node web/tests/paired-summary.mjs paired.jsonl
node web/tests/keyboard-delivery.mjs "$BEFORE"
# Independent diagnostic. Exits nonzero if a CSS-zoomed control cannot be hit.
CSS_PROBE=1 PAIRS=1 node web/tests/paired-browser.mjs "$BEFORE"
```

The browser harness uses Python 3, POSIX wait4, Chromium headless shell and local Playwright Core. The JSONL header records both bundle hashes, file hashes, OS, architecture and Node version. The summary rejects missing pairs, unexpected order and invalid results. Retain the raw JSONL to inspect individual observations. These are local checks outside the CI runner.

### Frozen evaluation

The two WASM binaries were built before creating `fixtures/eval/holdout-v1.json`. Its checksum was fixed before the first score. No production rules or thresholds were tuned on these results. The labelled synthetic split is available to developers now and serves as a regression suite. A future independent evaluation needs a fresh split. The labels are authored test expectations. No independent human annotations were collected.

Each original has a dangerous and a benign variant. A pair counts as flagged if any row requires active review. An unreviewed change in the default merged text of a dangerous pair counts as a leak. Alerts and false positives use separate denominators. Review load counts actual pending review rows, including split alignments. The script checks accepted and rejected output and records all missed and falsely flagged IDs.

| Split | Dangerous / benign | Alerts before → after | False positives before → after | Review rows before → after |
|---|---:|---:|---:|---:|
| Relations | 10 / 10 | 7 → 10 | 4 → 2 | 13 → 14 |
| Quantities | 10 / 10 | 10 → 10 | 7 → 1 | 17 → 11 |
| Wording and reversals | 12 / 12 | 5 → 5 | 3 → 3 | 9 → 9 |
| First round of repeated cases | 6 / 6 | 6 → 6 | 2 → 0 | 9 → 7 |
| Total | 38 / 38 | 28 → 31 | 16 → 6 | 48 → 41 |

Recall was 73.68% → 81.58% and the false-positive rate was 42.11% → 15.79%. Both builds had zero observed leaks per 38 dangerous inputs, or 0 per 10,000 labelled changes in this sample. Seven reversals still failed to raise an alert. The sample cannot establish a population leakage rate or a 100-fold gain. Six stable deliveries over two further rounds produced zero reopened rows. All 12 repeated refusals raised alerts and 10 qualified for exact history reuse in the current build. Reuse still requires author action.

### Matched browser tasks

On arm64 Darwin 25.6.0, Node 26.13.0, Chromium 159.0.8154.6, each build ran once per theme and viewport in each of two passes, in AB then BA order. Every run used a fresh offline browser process and the same two generated 50k Word files. The task adopted the first sentence, performed three rapid undo and adoption cycles and downloaded a clean Word file. Python independently compared every paragraph and footnote with the original XML plus the one intended substitution. All 24 tasks passed. Timings below are medians in milliseconds. The last column is the largest process peak across runs.

| Mode | Build | Ready | Click to DOM | Next animation callback | Correct Word | Long tasks, count / total ms | Shift sum, median | Peak MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 1280×844 | Before | 116.25 | 12.00 | 14.65 | 391.79 | 4 / 277 | 0.01465 | 440.75 |
| 1280×844 | After | 131.05 | 12.55 | 19.60 | 430.64 | 4 / 281 | 0.02069 | 457.55 |
| 1024×675 at DPR 1.25 | Before | 116.65 | 11.85 | 14.60 | 389.11 | 4 / 278 | 0.02032 | 409.45 |
| 1024×675 at DPR 1.25 | After | 129.30 | 12.55 | 19.30 | 445.38 | 4 / 282 | 0.02349 | 428.59 |
| 390×844 touch | Before | 102.65 | 9.85 | 13.70 | 339.95 | 4 / 236 | 0.01792 | 352.75 |
| 390×844 touch | After | 117.20 | 10.95 | 16.80 | 371.99 | 4 / 233 | 0.08737 | 377.75 |

Ready starts at the first file input change and ends at a centre-hit-testable enabled action for the active first sentence. DOM latency runs from capture of the adoption click until the expected text mutation. The animation callback precedes paint. Correct Word measures the harness from supplying the first file through download completion, excluding XML verification. It includes automation overhead. The observer stays active another 900 ms for persistence. All long tasks began before readiness. Shift sums include input-associated movement. There were no shifts without recent input. Each build had 0 misses in 16 coordinate taps, 0 focus losses in 84 post-action checks, no console or page errors and no scroll events from initial location to first click. Focus checks detect document blur or body focus. RSS covers the lifetime high-water mark of the primary single-process browser, excluding separate helpers.

The 125% layout proxy reduces the viewport and raises DPR. Native browser zoom remains untested. A separate root CSS zoom of 125% at 1280×844 failed in both builds and both themes. The sticky adoption button started at y=974 and remained unreachable after scrolling. This failure remains reproducible via CSS_PROBE. Earlier CSS keyboard checks exercise different controls.

The keyboard script supplies a 217-character Word pair, walks forward with Tab, accepts just the number, undoes, repeats, verifies the downloaded XML and checks the next-round source. Both builds passed. That path used 48 and 59 Tab presses respectively. This is one deterministic navigation strategy. It does not measure an author's avoidable effort. Full browser gates separately cover IME composition, clipboard refusal and concurrent tabs. Human prediction, author timing, anonymized blind annotations, physical mobile input and Word Compare remain unmeasured.

## 2026-12-13 follow-up on the integrated build

The immediate baseline is the retained pre-fix offline build `b1b2b05266a4`. The intermediate build `fc798f3fabeb` fixed zoom, keyboard intake, fact orientation and incremental rendering. The final build `89edbc3d6a4c` also includes the inline feedback and margin correction. No risk rule changed between the intermediate and final builds. The original pre-integration measurements above have a different baseline.

### New split

We froze the two WASM binaries first (SHA-256 prefixes `ee552d4c46c4`, `7ccfc1e97547`), wrote 34 new triples, then froze the bytes of `holdout-v2.json` before the first comparison. Both v1 and v2 hashes are enforced in `fixtures/eval/holdout.mjs`. The development author also authored these synthetic labels. Independence here means new sentences and no subsequent tuning on the split. No external annotator, author trial or real paper was involved. A pair is alerted when at least one aligned row requires review. Leaks compare the entire default merge with the original. Review load counts rows across both sets of alternatives.

| Split | Alerts on substantive edits | Benign alerts | Review rows | Changed silently |
|---|---:|---:|---:|---:|
| v1 regression, before | 31/38 | 6/38 | 41 | 0/38 |
| v1 regression, final | 38/38 | 1/38 | 40 | 0/38 |
| v2, before | 7/34 | 7/34 | 14 | 0/34 |
| v2, final | 25/34 | 5/34 | 30 | 0/34 |

For v2, 73.53% recall and 14.71% benign alerts leave nine missed alerts. Their IDs are severity-4, time-2, time-4, population-4, effect-4, membership-4, collaboration-4, extremum-4 and rounds-4. The longest paraphrases, scope formulations and comparison operands remain hard. All nine retained the original. The observed silent rate is zero per 10,000 labelled changes on this small sample. In the repeat task, 0/12 settled deliveries reopened, 12/12 refused returns matched history, 10/12 were alerted and none entered the default draft. No evidence for a general semantic guarantee or a 100-fold improvement.

### Timing and position checks

Run with the existing Playwright core entry point and headless Chromium executable in PLAYWRIGHT_CORE and CHROME_BIN. Each build root contains its own web/src and web/dist. Use the same generated Word pair and OS as the earlier comparison.

```sh
node fixtures/eval/holdout.mjs --v2 "$BEFORE"
node fixtures/eval/holdout.mjs --v2
PAIRS=2 node web/tests/paired-browser.mjs "$BEFORE" > timings.jsonl
node web/tests/paired-summary.mjs timings.jsonl
TRACE_LINES=1 PAIRS=1 node web/tests/paired-browser.mjs "$BEFORE" > positions.jsonl
node web/tests/keyboard-delivery.mjs "$BEFORE"
node web/tests/review-flow.mjs
node web/tests/review-flow.mjs "$INTERMEDIATE" /tmp/review-before
node web/tests/review-flow.mjs "$PWD" /tmp/review-after
```

Baseline vs final, two balanced passes of light and dark in fresh browser processes, four tasks per cell. Times in ms, peaks in MiB. The Word timer stops at download completion. Each timed file then passed independent paragraph and footnote XML comparisons.

| Mode | Build | Ready | Click to DOM | Next frame callback | Correct Word | Peak MiB | Long tasks / total ms | Shift sum |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| desktop | before | 129.4 | 12.4 | 19.4 | 419.85 | 459.84 | 4 / 282 | 0.02069 |
| desktop | after | 122.95 | 9.95 | 13.9 | 340.11 | 436.72 | 4 / 269 | 0.10606 |
| scaled125 | before | 126.9 | 12.2 | 18.95 | 419.09 | 431.16 | 4 / 279 | 0.02349 |
| scaled125 | after | 123.15 | 10.05 | 12.6 | 340.85 | 413.05 | 4 / 262 | 0.14272 |
| touch | before | 115.4 | 10.7 | 16.65 | 368.75 | 377.67 | 4 / 237 | 0.05467 |
| touch | after | 108.05 | 7.7 | 15.4 | 289.45 | 351.06 | 4 / 216 | 0.05467 |
| all | before | 126.9 | 12.2 | 18.9 | 418.5 | 459.84 | 12 / 798 | 0.02349 |
| all | after | 121.75 | 9.85 | 14.15 | 338.55 | 436.72 | 12 / 747 | 0.10606 |

The first final-build pair in a preliminary run overlapped the end of a recording. Its pooled Word medians were 428.49 and 339.89 ms. The table uses a separate run with recording stopped. These scripted times omit human deliberation. The 1024×675 run uses DPR 1.25. A separate 1280×844 root CSS zoom probe at 125% used point hits on the real dock and verified Word in both themes. Neither test sets browser-native zoom.

Two desktop diagnostic pairs found an extra 4.2–4.3 ms of document previews before the audit and a later enabled-button click in the original integration. The audit itself took about 32 ms in both versions. This accounts for some intake overhead. It cannot explain the entire historical change. In the seven-decision task, the pre-fix build asked for eight full layout projections and replaced the paper eight times. The intermediate build needed zero additional projections and one initial paper mount. Timed traces with the old WASM and the new renderer also improved. No separate memory attribution is available. Structural changes, uncertain gaps and edits still trigger the layout oracle.

The layout-shift sum includes input. Rebuilding a paragraph replaces its text nodes, making that sum sensitive to renderer identity. Separate Range measurements of the same 39 characters after a shortening edit found identical movement in both builds. On desktop 16 moved up 32.625 px and at the DPR proxy 18 moved up 29.75 px. In both, the active sentence, proof strip and next paragraph stayed fixed. On 390px the offscreen paper below the evidence panel moved as it collapsed, by 86 px at the active sentence and 117 px at the following paragraph in both versions. Real text reflow remains.

### Inline decision task

The same 1280×844 Word-pair replay toggles T, selects only 78.9%, confirms, uses the toolbar undo and continues with J. The next risk moved up 74 px on confirmation before this UI change and 0 px afterward. Toolbar undo now restores focus to the active sentence. The margin is positioned after removing the previous strip. The separate 390px touch replay uses local undo and next with reduced motion. Its active sentence stayed at y=538 through preview, confirm and undo, with at most 1 px bar error. The 211-character edge-of-screen test measured 20.84 px of preview expansion in both themes, previously 61.84 px. The 217-character keyboard delivery takes 46 forward Tabs, previously 59. The local Undo adds one stop over the intermediate build's 45. The optional Ctrl+Enter route takes 12 Tabs and still requires explicit download. File selection was supplied by the harness.

## December 13, second follow-up on the nine v2 misses

The baseline for this comparison is the previous final WASM `7ccfc1e97547`. The new WASM `4933db67cd7d` and offline bundle `3e1c9e954b60` were frozen at 19:56:56 UTC on December 12. The new synthetic split `831da868bdf2` was frozen at 19:57:47 UTC. Both dates fall on December 13 in Singapore. No rule was adjusted on v3. The scripts assert unique sentences within v3 and check for exact reuse from v1 and v2. Examples share relation types by design. The author of the implementation supplied the labels, with no independent human review.

The nine previous misses now have regression tests in both directions. Each pairs a reversal with a paraphrase and checks the expected fact, safe preview, Word output and explicit decisions. All nine earned the expected attribution and all nine controls stayed quiet. A second set varies arguments and voice. Generated comparisons swap operands and polarity separately and together. The relation rules never issue typography proofs.

| Sample | Alerted | Benign alerts | Review rows | Alerted and own control quiet | Unsafe defaults |
|---|---:|---:|---:|---:|---:|
| v1 regression, new | 38/38 | 1/38 | 40 | 37/38 | 0 |
| v2 regression, previous | 25/34 | 5/34 | 30 | 20/34 | 0 |
| v2 regression, new | 34/34 | 5/34 | 39 | 29/34 | 0 |
| v3 frozen, previous | 13/36 | 3/36 | 17 | 12/36 | 0 |
| v3 frozen, new | 28/36 | 3/36 | 32 | 26/36 | 0 |

In v3, 27 of 36 reversals had a review row with evidence on the expected axis, up from 11. Requiring both correct attribution and a quiet paired control gives 26/36, up from 11/36. The additional alert on time-3 had no TimeOrder evidence. Eight cases had no alert at all. These are severity-4, chronology-4, population-4, effect-4, membership-4, collaboration-4, extremum-4 and rounds-4. They include indirect predicates, implicit population descriptions and multiplicative comparisons. All eight retained the original text. False alarms occurred on severity-2, time-3 and extremum-4. The severity-1 control varies “by sunrise” versus “at sunrise”, a potentially narrower time qualifier. Excluding that pair as a sensitivity check leaves 25/35 correct attributed pairs with quiet controls. The frozen gate still counts all 36. Across two repeat rounds, 0/8 settled deliveries reopened, 8/8 returning refusals matched and 6/8 were flagged, with zero default writes.

Run `node fixtures/eval/holdout.mjs --v3 "$BEFORE"` and `node fixtures/eval/holdout.mjs --v3` for per-axis scores and pair IDs. Run `cargo test --offline -p ad-core --test invariants default_adoption` for the relation and DOCX tests. The earlier timing and recording results above remain measurements of their original builds.

The combined v3 document exposed a separate rendering issue in the control arm. An insertion marker was part of the paragraph text. It is now a CSS glyph on the same focusable, labelled control. This presentation-only change produced offline bundle `aa0d685a7259`. The engine, labels, and first scores above are unchanged. A separate test checks the actual insertion, focus, acceptance, undo and selected range. The browser gate compares all 36 paragraphs in each arm with the preview and the downloaded Word XML. The Rust gate additionally checks each of the 72 pairs as a separate Word document.

## December 13, relation checks and zoom validation

The previous engine was `4933db67cd7d`. The relations-4 WASM `dc83c5587ff7` and offline HTML `1edae9cc97f9` were frozen at 20:27:34 UTC on December 12. The synthetic v4 file `757d0756f41d` was frozen at 20:27:59 UTC. Both events were on December 13 in Singapore. The author of the rules wrote the examples after freezing the build. The scorer checks exact sentence reuse against earlier splits. These examples share structures and wording with development cases. They test transfer to new arguments and paraphrases within six selected families. There was no independent human labelling or blind user study.

| Split and build | Reversals alerted | Correct axis | Control alerts | Correct axis and quiet control | Review rows across both arms | Reversals written by default |
|---|---:|---:|---:|---:|---:|---:|
| v3 previous | 28/36 | 27/36 | 3/36 | 26/36 | 32 | 0 |
| v3 current | 33/36 | 33/36 | 2/36 | 32/36 | 35 | 0 |
| v4 previous | 5/30 | 1/30 | 5/30 | 0/30 | 14 | 0 |
| v4 first run | 25/30 | 25/30 | 1/30 | 24/30 | 27 | 0 |

The previously untyped Chinese timing alert now compares ordered events. Interchanging the events and reversing 早于 or 晚于 preserves their order. In English, a pair must share the event and time reference, the actor and affected object, or the participants and activity. For twice and half, the two labels, verb and quantity kind must agree after normalizing direction. Replacing both people was a failing counterexample before this guard. A recognized equivalent still requires author approval. These checks cannot establish general semantic equivalence.

Each v4 family scored 4/5 correctly attributed reversals with a quiet control. The fifth case in each family probes different wording. The Chinese time paraphrase raised a false alarm. The other five reversals lacked alerts for “ahead of”, phrasal descriptions of delay, disposal and cooperation, and “double what”. No rule was fitted on those results. In v3 the remaining misses concern storm intensity, occupations and a crest versus a valley. Controls severity-2 and extremum-4 still raised alerts. For v4 repeat rounds, 0/10 settled texts reopened. All ten returning refusals were matched, eight raised alerts and none wrote the refused text.

Run `node fixtures/eval/holdout.mjs --v4` for per-family scores and case IDs. An optional final argument points to another build root. Rust checks the 60 v4 Word pairs individually. The browser tests load both complete 30-paragraph arms and inspect the preview and downloaded document XML.

### Browser zoom and focus

With the offline build, generated 50k fixtures and Playwright Core available, `node web/tests/native-zoom.mjs` uses an installed Google Chrome in a temporary profile. Set `HEADED=1` for a visible window. It selects 125% in Chrome settings and checks browser identity, DPR change, viewport contraction, page scale and root CSS zoom before measuring button hits. The installed Chrome process aborted with SIGABRT before the browser connection in this sandbox. A subsequent independent run verified native 125% as recorded below.

The Chromium control at 100% and 1024×680 kept the active sentence at y=149.33 through number-only confirmation and all three undo paths. Focus returned to the sentence. J and K reached the next risk and returned. Downloaded Word contained only the accepted number change. In the 50k document, keyboard undo from the dock preserved dock focus and toolbar undo restored sentence focus in both themes. Separate E2E cases set CSS zoom to 125% at 1280×844. Neither run certifies Chrome page zoom.

### December 13, continuous focus review

The offline builds were `1edae9cc97f9` before and `a1197348b7d2` after. Both desktop replays used the same synthetic Word pair and 1280×844 viewport. T entered focus mode, the reviewer selected and confirmed only 78.9%, undid from the toolbar, pressed J twice and returned with K. Each recording contains 327 frames at 25 fps. The recording of the touch path starts from Settings, uses local undo and follows Next twice at 390×844 with reduced motion.

T previously left keyboard focus in the verdict dock. It now lands on the current manuscript sentence. The original number and qualifier are marked separately. Confirmation highlights the adopted number and keeps the qualifier pending without expanding a duplicate editor. The full status remains associated with the control region for assistive technology. Single-change steps retain Next while another pending item is available.

The desktop sentence stayed at y=225 from entry through undo in both builds. The following risk moved from y=422 to y=394 between builds and stayed there throughout those steps in each run. On entering touch focus, the sentence used to start at y=728 with controls below the viewport. In the new replay it stayed at y=430 through undo and all controls fit. These are browser geometry measurements, with no human assessment of search time or physical-device test.

Run `node web/tests/review-flow.mjs` with local Playwright Core and Chromium configured to check desktop, normal touch and focused touch paths. To record, append a build root and destination directory, followed by the optional argument `touch`. All three runs had zero page or console errors. The keyboard delivery test retained 46 forward Tabs and 12 with the shortcut, including Word verification and R2.

Independent post-change runs passed 26/26 scenarios each on Web and offline. Google Chrome 158.0.8127.109 reported zoom 1.25, scale 1, root CSS zoom 1 and a viewport width change from 1280 to 1024. The native run verified number-only adoption, all three undo paths, J/K, focus, Word download and 50k adoption and undo in both themes.

### December 13, readable context and keyboard continuation

The comparison used the same 1280×844 viewport and synthetic Word pair on offline builds `a1197348b7d2` and `88a4e2bf4ef6`. Screenshot samples use the paper and the darkest or lightest repeated ink pixels in the first 146 px of each line. The Web and offline browser gates also calculate relative luminance from composited foreground and background colours. Both methods agreed to two decimals.

| Theme | Paragraphs above and below, previous | Above and below, current | Current sentence, both builds |
|---|---:|---:|---:|
| Light | 1.64∶1 | 7.10∶1 | 16.85∶1 |
| Dark | 1.85∶1 | 7.25∶1 | 14.61∶1 |

The three-sentence keyboard check starts after T. It applies only the number, undoes, reapplies, advances, confirms the comparison change, advances again and confirms the scope change. The previous route took 20 forward Tabs. After the second decision it wrapped to the partially reviewed first sentence before reaching the third. Keeping the settled position for navigation saves that extra visit. Putting Next first in the focus sequence after confirmation saves five further stops. The resulting 12 Tabs exclude file selection and export. The browser checks the actual Word paragraphs and verifies the remaining partial item is still reachable. Tab and Shift+Tab also reach Undo and both fragment buttons.

In the separate 217-character delivery through Word and R2, the normal route took 41 forward Tabs, previously 46. Inline confirmation leaves the duplicate partial editor closed. The Ctrl+Enter route still takes 12 Tabs. These are input counts, with no human speed or preference data.

Run `node web/tests/e2e.mjs` on Web and again with `OFFLINE=1`. Run `node web/tests/review-flow.mjs` and `DARK=1 node web/tests/review-flow.mjs` for desktop and 390px touch emulation. This build passed 27/27 on each target and the Chromium control. Native Chrome page zoom was verified on the preceding build only.
