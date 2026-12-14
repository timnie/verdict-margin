# Verdict Margin

AI 改稿后，逐处核对哪里改了原意，决定哪些改动写回 Word。适合论文、研报和其他不能把数字、结论或限定条件改错的稿件。

**[在线试用](https://timnie.github.io/verdict-margin-preview/)** · [直接看局部采纳示例](https://timnie.github.io/verdict-margin-preview/?demo=partial) · [单文件离线版](https://timnie.github.io/verdict-margin-preview/verdict-margin-offline.html)（另存网页后，断网也能打开）

## 一句话里，也能只改一处

假设 AI 把同一句里的 `68.4%` 改成 `74.2%`，也把「尚不足以推断」改成了「足以证明」。在「局部采纳」里只选数字，预览后确认。下载的 Word 会写入 `74.2%`，保留「尚不足以推断」。

1. **导入两版稿件**：选择原稿和改稿的 `.docx`，也可以粘贴文字。
2. **核对改动**：工作台把可能改变数字、引文、范围或结论的改动排在前面。可以保留原文、采用改稿，或只确认一句里的某几处。桌面按住 `Space` 看原稿，按 `T` 切换专注模式。
3. **下载审定稿**：可导出净稿或带 Word 原生修订标记的 `.docx`。多轮改稿时可用本轮导出的稿件作底稿，复核再次出现的退回表述。

## 默认怎么处理未审内容

只有能确认等价的排版改动会自动采用。其他未确认的改动默认保留原文，即使系统没有提示风险。局部采纳只写入你确认的片段；如果你主动选择把未审改稿一并写入，这项选择只对那一次导出生效。风险提示用来帮你排序，不能替代审阅。复杂 Word 排版建议导出后实开检查。

## 哪些数据会离开浏览器

导入、比对、裁决和 Word 导出都在浏览器本机处理，不需要账号或 API Key。审阅记录保存在当前浏览器中。

想请外部 AI 帮忙时，打开「复核原意」，先在「查看完整复制内容」里确认要带出的内容。里面可能有原稿和改稿片段、固定原文与过去退回的表述。复制不会发送；把材料粘贴到外部 AI，或在「高级：直连模型」里明确点击发送，内容才会交给你选的服务。复核结果不会自动写进审定稿。

## 本地构建与验证

需要 Rust stable、Node.js 22、pnpm 10。浏览器回归使用 Chrome / Chromium，可通过 `CHROME_BIN` 指定路径。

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

网页与离线 HTML 均输出到 `web/dist/`。GitHub Pages 只托管静态产物；源码和构建说明在本仓库。

提交前检查默认净稿与预览的一致性，并实际跑浏览器导出。完整 Rust、语义样本和 Word 回归命令见 [CI](.github/workflows/ci.yml)，产品边界见 [规格](docs/SPEC.md)。

```sh
python3 fixtures/gen_corpus.py
cargo test --workspace
node fixtures/eval/preview_export_parity.mjs
node web/tests/e2e.mjs
```

## 贡献与许可

[贡献指南](CONTRIBUTING.md) · [安全报告](SECURITY.md) · [MIT 许可证](LICENSE)
