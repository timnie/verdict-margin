<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/hero-header-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/hero-header-light.svg">
    <img alt="Verdict Margin" src="docs/hero-header-light.svg" width="100%">
  </picture>

  <p>
    <strong>中文</strong> · <a href="README.en.md">English</a>
  </p>

  <p>
    <a href="https://github.com/timnie/verdict-margin/actions/workflows/ci.yml"><img src="https://github.com/timnie/verdict-margin/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT"></a>
    <a href="#架构概览"><img src="https://img.shields.io/badge/Engine-Rust%20%2B%20WASM-d97706.svg" alt="Rust + WebAssembly"></a>
    <a href="SECURITY.md"><img src="https://img.shields.io/badge/Privacy-Local--First%20%7C%20%240%20Backend-059669.svg" alt="Local-First"></a>
  </p>

  <p>
    <strong>审定，必然能够伴随你的一切想法。</strong><br>
    AI 一秒钟能替你改完五万字，却不会替你承担一个被改错的结论。
  </p>

  <p>
    <a href="https://timnie.github.io/verdict-margin/"><strong>在线打开</strong></a> ·
    <a href="https://timnie.github.io/verdict-margin/?demo=partial"><strong>30 秒句内拆选体验</strong></a> ·
    <a href="https://timnie.github.io/verdict-margin/verdict-margin-offline.html"><strong>下载断网单文件版</strong></a> ·
    <a href="docs/PRODUCT_THINKING.md"><strong>产品思考长文</strong></a>
  </p>
</div>

把原稿和 AI 改稿拖进浏览器，本机 Rust/WASM 引擎在 14 毫秒内标出偷改的数字、引文、因果和范围外推。你在正文中逐处裁决，甚至在同一句话里拆开选；未亲手放行的改动，导出时一律留回原文。

<p align="center">
  <img alt="Verdict Margin 审阅流程演示：句内拆选、按住 Space 透视原稿、按 T 进入专注模式" src="docs/demo-flow.webp" width="100%">
</p>
<p align="center">
  <sub>句内只采纳 <code>68.4% → 74.2%</code>（保留原限定「尚不足以推断」）· 按住 <code>Space</code> 透视原稿 · 按 <code>T</code> 进入单面专注模式</sub>
</p>

<details>
<summary>查看浅色 / 深色界面高清截图（2× Retina）</summary>
<br>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/workbench-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/workbench-light.png">
  <img alt="Verdict Margin 单面审稿界面：左侧风险分层导航、居中正文内联修订与下方轻玻璃裁判条" src="docs/workbench-light.png" width="100%">
</picture>
<br><br>
<img alt="句内局部采纳抽屉：同一句中只采纳 74.2%，保留「尚不足以推断」" src="docs/demo-partial-adopt.png" width="100%">
</details>

---

## 为什么会做出 Verdict Margin

让大模型润色论文、研报或政策稿时，真正危险的很少是“整段写坏”。更常见的情况是它在同一句话里顺手夹带改动：一边帮你把 `68.4%` 订正成 `74.2%`，一边把谨慎的「尚不足以推断」悄悄换成「足以证明」。

Word 修订、Google Docs 建议和 ChatGPT Canvas 都押注在“乐观放行”上：只要你没点拒绝，改动就留在稿子里。五万字看下来，漏掉一处，被改错的结论就签着你的名字发出去了。

Verdict Margin 把默认方向翻过来，叫 **SafeDefault**。除了引擎能严格证明语义等价的排版调整（标点与空白规范化），所有未审改动在导出时一律留回原文；你在页面上读到的文字，和导出的 `.docx` 逐字节一致。哪怕你在同一句话里只勾选了一处数字、退回了另一处结论，回写进 Word 的也只动那一个词。

| 对比维度 | Word 比较 / 修订 | Google Docs 建议 / ChatGPT Canvas | **Verdict Margin** |
| :--- | :--- | :--- | :--- |
| 句内拆选 | 整段接受或按零碎词块点选 | 整块替换，不能同句拆开 | 同一句里只采纳 `74.2%`，同时把「尚不足以推断」留回原文 |
| 漏审时的默认结果 | 漏审容易混进终稿 | 未点拒绝即写入稿件 | **SafeDefault**：未确认一律保留原文，仅等价排版自动采纳 |
| 语义风险识别 | 按文档顺序平铺 | 无结构化风险分级 | 本地 Rust 引擎优先标出数字、引文、因果、否定、范围、删减与 AI 套话 |
| 隐私与服务器依赖 | 本地桌面软件 | 稿件需上传云端 / 登录账号 | 100% 浏览器本机 Rust/WASM，零上传、零账号、`$0` 后端 |
| 五万字 `.docx` 速度 | 数秒且易碰坏样式 | 云端延迟，长文易卡顿 | 全稿分析 **13.6 ms**，Word XML 手术回写 **3.5 ms**，单次点击 **8.1 ms** |
| 跨轮防复发 | 无记忆 | 下轮常把退回的措辞改回来 | 规则记入本地规则本，规则更新时同步至绑定的 `SKILL.md` 并拦截下轮复发 |

---

## Human-in-the-Loop × Skill Creator 2.0 闭环

Anthropic 在 Skill Creator 2.0 中把一件事讲透了：不要把人类的纠错当成一次性的体力活，而要把反复出现的判断蒸馏成一份可读、可检查、能过评测的 `SKILL.md`，反过来约束下一轮模型输出。

Verdict Margin 把这套闭环直接搬进了长文审稿里，并且已经在代码中跑通：

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/hitl-loop-zh-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/hitl-loop-zh-light.svg">
  <img alt="Verdict Margin Human-in-the-Loop 与 Anthropic Skill Creator 2.0 双循环架构图" src="docs/hitl-loop-zh-light.svg" width="100%">
</picture>

具体机制都落在 `crates/ad-core/src/workspace.rs`、`web/src/dialogs.ts` 和 `web/src/engine.ts` 里，不靠提示词玄学：

- 同一类 AI 套话或表述被退回满 2 次，且退回次数高于采纳次数，才会升格为拦截词条；某处点「标为误报」会反向衰减权重。第二轮里临时改主意撤销裁决，也只扣除第二轮那一票，不会抹掉第一轮的记忆。
- 退回「删去限定」「因果升级」「范围外推」「内容删减」这类高风险改写时，记入规则后原句会自动存入论证边界（`pinned_boundaries`）；你也可以在正文中划词点「存为规则」立即锁定。
- 打开右上角 `⋯ -> 改稿规则…`，点击「绑定本地 `SKILL.md`」（基于浏览器 File System Access API）。每当你把本轮记入规则（点「将本轮记入规则」或进入下一轮）、点「标为误报」/「存为规则」，或在面板里编辑、导入规则时，系统都会自动把最新规则写回磁盘上的 `SKILL.md`；需要换工具时，也可直接导出 `SKILL.md`、`CLAUDE.md` 或 `.cursorrules`。
- 下一轮 AI 哪怕换了近义词重新塞回你退回过的主张，引擎会按字面与原句锚点把它直接顶到「内容风险」最前面，支持一键全部退回。

---

## 三种打开方式

### 1. 30 秒在浏览器试手感（不用准备稿件）

直接点开 [句内拆选示例](https://timnie.github.io/verdict-margin/?demo=partial)，页面会停在一句同时改了数字和结论的话上：

1. 页面会自动展开首句下方的「逐处选择…」抽屉；只勾选 `68.4% → 74.2%`，让「尚不足以推断 → 足以证明」保持未勾选，点确认。
2. 按住 `Space` 不松手，整段立刻透视成原稿；松开回到当前审定稿。
3. 按 `T` 收起左侧待审列表，体验单面纸张的专注审稿视图。
4. 点击右上角「下载审定稿」打开导出确认面板（示例稿中其余待审项默认按 SafeDefault 留回原文），导出 `.md` 后核对刚改过的那一句，与页面所见完全一致。

### 2. 3 分钟跑完真实 Word 论文闭环

打开 [在线版](https://timnie.github.io/verdict-margin/)，把原稿和 AI 改稿的 `.docx`（也支持 `.md` / `.txt` 或直接粘贴）拖进首页胶囊，进入审阅台后可以全程不碰鼠标：

| 按键 | 作用 | 按键 | 作用 |
| :--- | :--- | :--- | :--- |
| `R` / `−` | 保留原文 | `E` | 在正文原地手动改写 |
| `A` / `+` | 采用修改 | `Space`（按住） | 透视对照原稿 |
| `J` / `K` 或 `↑` / `↓` | 切换待审 / 逐条移动 | `T` | 收起或展开侧栏（专注模式） |
| `Enter` | 展开句内「逐处选择…」或聚焦裁判条 | `Z` / `⌘Z` | 撤销（`⇧⌘Z` 重做） |
| `⌘↵` / `Ctrl+↵` | 定位到「下载审定稿」 | `?` / `Esc` | 查看快捷键 / 关闭抽屉 |

审完点击「下载审定稿」：若全文已没有待审改动（包括内容风险、AI 套话与默认保留的措辞调整），且文档无脚注、页眉等结构变动，一键直出审定净稿 `.docx`；否则会先打开导出确认面板。展开「更多导出与下一轮」还能下载带 Word 原生修订痕迹的 `*-tracked.docx`、下轮反馈清单，或点击「用此版本开始下一轮」把刚才的审定稿锁定为 R2 底稿。

### 3. 开发者与 Agent 接入（CLI · MCP · 离线 PWA）

#### 命令行审计（`ad-cli`）

`ad-cli` 支持任意 `.docx` / `.md` / `.txt` 组合，可直接做终端统计、CI 脚本门禁或导出 Word 文件：

```sh
# 对比两份稿件并输出风险分层摘要
cargo run --release -p ad-cli -- fixtures/examples/original.txt fixtures/examples/revised.txt

# 输出机器可读 JSON（含 tier1/tier2/tier3 计数与风险分类明细）
cargo run --release -p ad-cli -- orig.docx revised.docx --locale zh-CN --json

# 导出 SafeDefault 审定净稿，或带原生修订痕迹的 Word（需原稿为 .docx）
cargo run --release -p ad-cli -- orig.docx revised.docx \
  --export-clean settled-clean.docx \
  --export-tracked review-tracked.docx \
  --author "Verdict Margin"
```

完整参数：`ad-cli <orig> <rev> [--repeat N] [--locale zh-CN|zh-TW|en] [--json] [--export-clean <path>] [--export-tracked <path>] [--author <name>]`。

#### 接入 Cursor / Claude Code（`ad-mcp`）

`ad-mcp` 是一个基于 stdio 的 JSON-RPC 2.0 MCP 守门服务（协议版本 `2024-11-05`），让 AI 在把改稿交给你之前，先过一遍你的本地 `SKILL.md` 和 Rust 规则检查：

```sh
# 初始化 ~/.verdict-margin/SKILL.md、跑自检，并打印 MCP 配置（加 --write 可自动写入 ~/.cursor/mcp.json 和 ~/.claude.json）
cargo run --release -p ad-mcp -- init --write
```

暴露的两个工具：

- **`get_guardrails`**（参数：`skill_md_path?`, `locale?`）：读取本地 `SKILL.md`（默认 `~/.verdict-margin/SKILL.md`），返回编译好的防偷换改稿契约（`contract`）、禁用词表（`blocked_terms`）和锁定论证边界（`pinned_boundaries`）。
- **`audit_revision`**（参数：`orig`/`orig_path`, `rev`/`rev_path`, `skill_md_path?`, `attempt?`, `locale?`, `authorized_changes?`）：在 Rust 侧执行预检。凡是命中 AI 套话、防御套话或历史退回项直接硬拦截；实质性 Tier-1 语义改动除非附带能在原稿中逐字匹配（不少于 6 字符）的 `orig_quote`，否则返回 `REJECT_AND_REWRITE` 要求模型重写；`attempt >= 2` 时自动触发熔断（`circuit_breaker_triggered: true`）并转交人类审阅，避免 Agent 死循环。

#### 断网与涉密环境（PWA / 单文件离线版）

在 Chrome、Edge 或 Safari 打开[线上页面](https://timnie.github.io/verdict-margin/)后可以直接安装成离线 PWA，同源 Service Worker 会缓存完整应用壳与 WASM 引擎，断网照常打开。涉密或纯内网机器也可以直接下载 [`verdict-margin-offline.html`](https://timnie.github.io/verdict-margin/verdict-margin-offline.html)（内嵌全部 Rust/WASM 引擎，单文件 1.82 MB），拷贝过去双击即可审稿并导出 Word。

---

## 实测数据与质量门禁

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmarks-zh-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/benchmarks-zh-light.svg">
  <img alt="Verdict Margin 50,000 字 Word 实测性能与质量门禁图表" src="docs/benchmarks-zh-light.svg" width="100%">
</picture>

下面所有数字均来自仓库内置评测与基准脚本（v0.3.0 实测，可在本机逐条复现）：

| 门禁 / 基准 | 实测结果 | 复现命令 |
| :--- | :--- | :--- |
| 50,000 字 `.docx` 引擎耗时 | 全稿分析 **13.6 ms**（冷启动 41.2 ms），OOXML 回写 **3.5 ms**，规则重跑 **7.1 ms** | `node web/tests/measure.mjs` |
| 100,000 字 `.docx` 引擎耗时 | 全稿分析 **26.9 ms**，OOXML 回写 **6.3 ms** | `node web/tests/measure.mjs` |
| WASM 与离线包体量 | `ad_wasm_bg.wasm` **1,048.0 kB raw / 409.2 kB gzip**（较初版缩减 21.0% / 20.0%）；离线单文件 **1,780.3 KiB (`1.82 MB`)** | `pnpm --dir web run build:offline` |
| 前端壳体与 60fps 长文交互 | 零前端框架（**93.0 kB gzip**）；50k 总 DOM **2,904 节点**（侧栏恒定虚拟化为 22 行 / 115 节点），单次裁决点击 p50 **1.8 ms JS / 8.1 ms TaskDuration**（100k 为 **2.0 ms / 9.4 ms**） | `pnpm --dir web run build` + `node web/tests/e2e.mjs` |
| `holdout v1–v5`（165 组对照） | **165/165（100% 召回），0% 误报，0 泄露**（含 v5 27 组高难度隐式改写） | `node fixtures/eval/holdout.mjs [--v2..--v5]` |
| 结构化事实关系与双语评测 | `fact_relations` **900/900 拦截，0 泄露**；`score_eval` 80 条中英样本 **F1 = 100%，FPR = 0%**；31,798 字真实长文噪音压测 **0.00 误报 / 万字** | `fixtures/eval/{fact_relations,score_eval,real_world_check}.mjs` |
| 预览与导出一致性 + 复杂 OOXML | 50k `.docx` 全部 **554 处改动逐字节一致**；128 轮 `proptest` 覆盖嵌套/合并表格、既有 `w:ins`/`w:del`、页眉/脚注、OMML 公式、文本框与非 UTF-8 ZIP 媒体名，零 XML 损毁；Chrome E2E **16/16 场景通过，0 控制台错误** | `preview_export_parity.mjs` + `cargo test` + `web/tests/e2e.mjs` |

关于我们为什么删掉双栏、前端框架和后端，以及确定性本地规则和外部 AI 复核怎么划清界线，都在 [产品与架构思考手记](docs/PRODUCT_THINKING.md) 里摊开写了；历史分阶段性能与对比记录见 [架构实测日志](docs/architecture-measurements.md)。

---

## 数据与隐私边界

默认审阅、比对、个人规则存储（浏览器本地 IndexedDB）以及 Word 导出 **100% 在你本机完成**，不需要账号、服务器或 API Key。

- 只有当你主动打开侧栏底部的「复核原意」，手动复制片段发给外部 AI，或在「高级：直连模型」里自己填好接口（支持 DeepSeek、Gemini Flash、OpenAI、本地 Ollama 或自定义地址）并点击发送时，被选中的大块改写片段才会离开浏览器。
- 发送前可展开查看完整原文载荷；收回的外部 AI 结果受批次哈希签名（`VM-BATCH`）与原句逐字引用校验约束，即便外部模型判某句“忠实”，**也绝不会自动授权写入你的导出稿**。
- 完整安全模型与漏洞报告方式见 [SECURITY.md](SECURITY.md)。

---

## 架构概览

```text
crates/
├── ad-core/     # 纯 Rust 核心引擎：段落与句内原子对齐、事实关系比对、零 unsafe 流式 ZIP/OOXML 手术回写、SafeDefault 合并
├── ad-wasm/     # 浏览器 WebAssembly 绑定（本地零后端算力）
├── ad-cli/      # 命令行审计与 .docx 导出工具
└── ad-mcp/      # 面向 Agent 的带证明预检 MCP 服务端
web/
├── src/         # 零运行时依赖 TypeScript 工作台（单面正文流、22 行虚拟化侧栏、IndexedDB 多标签冲突锁）
├── public/      # 离线 PWA manifest、同源 Service Worker 与品牌图标
├── scripts/     # build_offline.mjs（内嵌 WASM 的零依赖单文件离线 HTML 打包脚本）
└── tests/       # e2e.mjs（16 场景 Chrome CDP 回归）与长文性能基准
fixtures/eval/   # holdout v1–v5、事实关系、双语评测、长文噪音与 50k 预览导出一致率门禁
```

---

## 本地构建与全量验证

环境要求：Rust stable、Node.js 22、pnpm 10、Chrome / Chromium（可用 `CHROME_BIN` 指定路径）。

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

构建产物（含单文件 `verdict-margin-offline.html`）输出至 `web/dist/`；`main` 分支通过全量验证后由 GitHub Actions 自动部署至 [GitHub Pages](https://timnie.github.io/verdict-margin/)。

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

## 开源许可与相关文档

- 本仓库（`timnie/verdict-margin`）以 [MIT License](LICENSE) 完整开源。
- 延伸阅读：[产品与架构思考手记](docs/PRODUCT_THINKING.md) · [产品规格与验收门禁](docs/SPEC.md) · [架构实测日志](docs/architecture-measurements.md) · [更新日志](CHANGELOG.md) · [贡献指南](CONTRIBUTING.md) · [安全与隐私说明](SECURITY.md) · [CI 配置](.github/workflows/ci.yml)
