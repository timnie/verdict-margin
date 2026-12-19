# Verdict Margin

[![CI](https://github.com/timnie/verdict-margin/actions/workflows/ci.yml/badge.svg)](https://github.com/timnie/verdict-margin/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust + WebAssembly](https://img.shields.io/badge/Engine-Rust%20%2B%20WASM-orange.svg)](#架构概览)
[![Local-First](https://img.shields.io/badge/Privacy-Local--First%20%7C%20%240%20Backend-2ea44f.svg)](SECURITY.md)

> **AI 改稿之后，逐处审定哪里改了原意，只把你亲手放行的改动写回 Word。**
>
> 专为论文、研报、政策文件与长文稿件打造的 **零后端、本地运行（Rust + WebAssembly）** 开源审稿工作台。

**In English:** *Verdict Margin* is a zero-backend, local-first editorial audit workbench (Rust + WebAssembly) for reviewing AI edits to `.docx`, `.md`, and `.txt` manuscripts before writing them back to Word. It detects semantic risks (numbers, citations, causality, negation, scope, deletions, AI clichés), supports **sub-sentence partial adoption**, and guarantees **SafeDefault export** — unreviewed edits stay untouched in the exported Word file while every approved change patches OOXML surgically on your own device.

<p>
  <a href="https://timnie.github.io/verdict-margin/"><strong>在线试用 / Live Demo</strong></a> ·
  <a href="https://timnie.github.io/verdict-margin/?demo=partial"><strong>直接体验句内局部采纳 / Partial-Adopt Demo</strong></a> ·
  <a href="https://timnie.github.io/verdict-margin/verdict-margin-offline.html"><strong>下载单文件离线版 HTML / Offline HTML</strong></a>（保存后断网双击可用）
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/workbench-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/workbench-light.png">
  <img alt="Verdict Margin single-surface editorial workbench showing inline tracked changes and floating verdict card" src="docs/workbench-light.png" width="100%">
</picture>

---

## 为什么需要 Verdict Margin？

AI 润色长文时，最危险的不是“改坏一整段”，而是**在同一句话里顺手夹带私货**：一边帮你把 `68.4%` 改成了正确的 `74.2%`，一边把谨慎的「尚不足以推断」偷偷升级成了「足以证明」。

| 能力维度 | Word 比较 / 修订 | Google Docs 建议 / ChatGPT Canvas | **Verdict Margin** |
| :--- | :--- | :--- | :--- |
| **句内原子级局部采纳** | 整段或按乱序碎片接受 | 整块替换，无法同句拆选 | **同一句里只采纳 `74.2%`，同时保留「尚不足以推断」** |
| **未审内容默认安全（SafeDefault）** | 容易漏审导致误放行 | 未点拒绝即留在稿中 | **未审改动默认保留原文**；仅可证明等价的排版自动采纳 |
| **语义风险优先排序** | 按文档顺序平铺，无风险识别 | 无结构化风险分层 | 本地 Rust 引擎自动识别**数字、引文、因果、否定、范围、删减、AI 套话** |
| **原稿隐私与运行成本** | 桌面本地 | 需上传云端 / 依赖账号 | **100% 浏览器本机 Rust/WASM，零上传、零账号、\$0 后端** |
| **5 万字 `.docx` 速度** | 数秒且易破坏样式 | 云端延迟 / 容易卡顿 | **13.6 ms 完成全稿审计，3.5 ms 回写 Word XML，单次审定 < 9 ms** |
| **多轮防复发记忆** | 无 | AI 下轮经常把退回的词改回来 | 本地改稿规则 + 跨轮复发检测，一键退回重复套话 |

---

## 核心工作流

1. **导入两版稿件**：拖入原稿与 AI 改稿的 `.docx` / `.md` / `.txt`，或直接粘贴文字。
2. **在正文中逐处审定**：
   - 左侧精简导航按「内容风险」「AI 套话（支持一键全部退回）」「措辞调整」分层，正文始终居中当主角。
   - 当前段落下方仅展开一张轻玻璃裁判条，支持整条**保留原文** / **采用修改**、**逐处选择**（句内只选其中几处）、**手动改写**，按住 `Space` 随时透视原稿，按 `T` 收起侧栏进入专注模式。
3. **所见即所得导出 Word**：
   - 界面中读到的正文与导出净稿严格逐字节一致（`SafeDefault` 守恒）。
   - 支持导出**审定净稿（`.docx` / `.md`）**、**Word 原生修订标记稿（`.docx`）**、**下轮 AI 反馈**与 **`SKILL.md` / `CLAUDE.md` / `.cursorrules` 改稿规则**。

<details>
<summary>查看句内局部采纳示例截图（点击展开）</summary>
<br>
<img alt="Sub-sentence partial adoption drawer previewing 74.2% adopted while keeping 尚不足以推断" src="docs/demo-partial-adopt.png" width="100%">
</details>

---

## 实测性能与质量门禁

以下数据均由仓库内置基准脚本实测生成，可随时本地复现：

- **引擎吞吐与体量**（`node web/tests/measure.mjs`，实测合成长篇 `.docx`）：
  - **50,000 字 `.docx`**：全稿比对与风险分析中位数 **13.6 ms**（冷启动 41.2 ms），Word XML 手术回写 **3.5 ms**，规则重跑 **7.1 ms**。
  - **100,000 字 `.docx`**：全稿分析中位数 **26.9 ms**，Word XML 手术回写 **6.3 ms**。
  - **WASM 与离线包体量**：Rust/WASM 引擎 `ad_wasm_bg.wasm` 为 **1,048.0 kB raw / 409.2 kB gzip**（较初版分别缩减 **21.0% / 20.0%**）；零依赖单文件离线包 `verdict-margin-offline.html` 完整内嵌引擎仅 **1,778.8 KiB**（`1.82 MB`）。
- **前端体量与长文响应**（Chrome 实测，支持侧栏虚拟化与正文增量局部补丁）：
  - 零前端框架（纯 TypeScript + CSS），首屏应用壳 **92.6 kB gzip**（HTML+CSS 25.2 kB + JS 67.5 kB）。
  - **50,000 字 `.docx`**：总 DOM **2,904 节点**（侧栏仅挂载 22 行 / 115 节点），载入挂载 **78.6 ms**，单次审定点击 p50 **1.8 ms JS / 8.1 ms TaskDuration**。
  - **100,000 字 `.docx`**：总 DOM **5,143 节点**（侧栏恒定 22 行 / 115 节点），载入挂载 **69.6 ms**，单次审定点击 p50 **2.0 ms JS / 9.4 ms TaskDuration**（稳居 16 ms 60fps 帧预算内）。
- **语义检测、复杂 Word 保真与零泄露门禁**（CI 强制执行）：
  - `holdout v1–v5`（全部 **165 组**危险/良性对照，含 v5 27 组高难度隐式改写）：**100% 召回（165/165），0% 误报，0 泄露**。
  - `fact_relations.mjs`（900 组结构化事实关系变动）：**900/900 拦截，0 泄露**。
  - `score_eval.mjs`（80 条中英双语高难样本）：**F1 = 100%，FPR = 0%**。
  - `real_world_check.mjs`（31,798 字真实长文噪音压测）：**0.00 误报 / 万字**，4/4 槽位配对通过。
  - `preview_export_parity.mjs`：50k `.docx` 全部 554 处改动的预览文本与导出净稿**逐字节一致**。
  - 复杂 OOXML 保真测试套件（`crates/ad-core/tests/invariants/ooxml_complex.rs`，含 128 轮 `proptest`）：覆盖嵌套/合并表格、原文既有修订（`w:ins`/`w:del`）、页眉/页脚/脚注/尾注、OMML 数学公式、文本框、传统非 UTF-8 ZIP 媒体名与 EOCD 尾随填充，零 XML 损毁；`web/tests/e2e.mjs` **13/13 场景通过，0 控制台错误**。

---

## 数据与隐私边界

默认审阅、比对、本地规则存储与 Word 导出 **100% 在浏览器本机完成**，不依赖账号、后端或 API Key。

- 仅当你主动打开侧栏底部的「复核原意」并手动复制粘贴到外部 AI，或在「高级：直连模型」中显式填写接口并点击发送时，所选片段才会离开浏览器；发送前可展开「查看完整复制内容」核对每一行材料，且外部 AI 的判断**绝不自动授权写入审定稿**。
- 详细安全与隐私承诺见 [SECURITY.md](SECURITY.md)。

---

## 架构概览

```text
crates/
├── ad-core/     # 纯 Rust 核心引擎：段落/原子对齐、事实关系比对、OOXML 手术级修补、SafeDefault 合并
├── ad-wasm/     # 面向浏览器的 WebAssembly 绑定（零后端本地算力）
├── ad-cli/      # 命令行审计与导出工具
└── ad-mcp/      # MCP 协议服务端
web/
├── src/         # 零框架 TypeScript 工作台（单面正文流、弹簧微动效、IndexedDB 多标签冲突锁）
├── scripts/     # build_offline.mjs（打包零依赖单文件离线 HTML）
└── tests/       # e2e.mjs（13 场景 Chrome CDP 全链路回归）与性能基准
fixtures/eval/   # 语义召回/误报、噪音压测与 50k .docx 预览导出一致率门禁
```

---

## 本地构建与全量验证

环境要求：Rust stable、Node.js 22、pnpm 10、Chrome / Chromium（可通过 `CHROME_BIN` 指定）。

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

网页与单文件离线包 `verdict-margin-offline.html` 均输出至 `web/dist/`；`main` 分支通过验证后由 GitHub Actions 自动部署至 [GitHub Pages](https://timnie.github.io/verdict-margin/)。

```sh
# 完整本地验证门禁（与 .github/workflows/ci.yml 一致）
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

## 开源许可、相关基线与贡献

- **本仓库（`timnie/verdict-margin`）**以 [MIT License](LICENSE) 完整开源，包含 Rust/WASM 引擎、工作台前端、评测集与 GitHub Pages 自动部署。
- **[`timnie/acceptance-desk-public`](https://github.com/timnie/acceptance-desk-public)** 是历史 v1 只读基线仓（归档对照用），仅用于历史回归与性能基准对照。
- 欢迎阅读 [贡献指南](CONTRIBUTING.md)、[产品规格与验收门禁](docs/SPEC.md)、[CI 配置](.github/workflows/ci.yml) 与 [安全与隐私说明](SECURITY.md)。
