# Engineering Charter

> Read-only baseline oracle (v1): `https://github.com/timnie/acceptance-desk-public` (use for historical regressions and benchmarks only, never as an architecture or UX ceiling).

## Core Principles

- **Own the Problem, Not the First Draft**: Push back candidly when a proposed design is suboptimal, over-engineered, or reinvents a wheel. Back counter-proposals with runnable prototypes, counterexamples, or empirical measurements, never abstract essays.
- **Prove Empirically**: Never claim "faster", "cleaner", or "fixed" without reproducible command output. UI changes require live desktop + `390px` verification with zero console errors; performance claims require before/after measurements on the 50k `.docx` corpus.
- **Anti-Piling & Ruthless Subtraction**: Reject dictionary/regex piling and compatibility shims. Prefer structural invariants, zero-backend local compute (`$0` infra), and deleting dead code/exports before adding new code.
- **Property Tests Over Examples**: Every fixed bug becomes a `proptest` or automated regression test (`crates/ad-core/tests/invariants.rs`, `fixtures/eval/preview_export_parity.mjs`, or `web/tests/e2e.mjs`), not a one-off example.
- **UI Restraint**: Zero explanatory subtitles or AI meta-prose in the UI; ground web changes in `Modern Web Guidance`, `web-design-guidelines`, and real shipped product craft.
- **Collaboration Rhythm**: Give concise plain-language debriefs calling out remaining gaps and next choices; pause only on irreversible forks; **never run `git push` without explicit user approval**.
