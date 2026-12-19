# 贡献指南 / Contributing

感谢关注 **Verdict Margin**！本仓库采用 [MIT License](LICENSE) 开源，欢迎提交 Issue、评测样本与 Pull Request。

Thank you for contributing to **Verdict Margin**. Please follow the engineering boundaries in [AGENTS.md](AGENTS.md) and [docs/SPEC.md](docs/SPEC.md).

## 报告问题 / Reporting Issues

- 请附带版本或 commit SHA、最短复现步骤、预期结果与实际结果。
- 涉及稿件问题时，**请使用合成的 `.docx` 或短句复现**，不要上传真实未公开稿件、作者批注或 API Key。
- 涉及稿件泄露、SafeDefault 绕过或 XSS/OOXML 安全问题，请勿发公开 Issue，请参阅 [SECURITY.md](SECURITY.md) 私下报告。

## 开发与提交流程 / Pull Requests

1. **遵循核心原则**（见 [AGENTS.md](AGENTS.md)）：
   - 拒绝词表/正则堆砌与兼容垫片；优先使用结构化语义建模与通用不变量。
   - 每个修复的缺陷都应补充自动化属性测试或回归测试（`crates/ad-core/tests/invariants.rs`、`fixtures/eval/preview_export_parity.mjs` 或 `web/tests/e2e.mjs`）。
2. **本地构建与验证**（按 [README.md](README.md#本地构建与全量验证) 准备 Rust stable + Node 22 + pnpm 10）：
   ```sh
   python3 fixtures/gen_corpus.py
   cargo test --workspace
   cargo clippy --workspace --all-targets -- -D warnings
   cargo clippy --target wasm32-unknown-unknown -p ad-wasm -- -D warnings
   pnpm --dir web install --frozen-lockfile
   pnpm --dir web run build:wasm
   pnpm --dir web run build
   pnpm --dir web run build:offline
   node fixtures/eval/preview_export_parity.mjs
   node web/tests/e2e.mjs
   ```
   完整门禁命令见 [.github/workflows/ci.yml](.github/workflows/ci.yml)。
3. **导出与界面验收**：
   - 修改审阅或导出逻辑时，务必验证实际导出的 `.docx`：未确认改动默认保留原文（`SafeDefault`），局部采纳仅写入已选片段，撤销后恢复原文。
   - 修改界面时，请在桌面端与 `390px` 移动端（浅色/深色模式）实测，确认无横向溢出且浏览器控制台零错误。
4. 不要提交构建产物（`target/`、`web/dist/`、`web/src/wasm/`）或个人本地配置。
