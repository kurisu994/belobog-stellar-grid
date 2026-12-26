---
name: 13-testing
description: 测试分层、命名规范、wasm32 测试标记与运行命令
paths:
  - "tests/**"
  - "benches/**"
  - "e2e/**"
---

# 测试 (Testing)

> 新增或修改测试前先读这里。

## 测试分层

| 层 | 位置 | 运行器 | 覆盖内容 |
| -- | ---- | ------ | -------- |
| 原生单元 / 集成 | `src/` 内子模块 `tests.rs` / `#[cfg(test)]`、`tests/*.rs` | `cargo test --locked` | 纯逻辑、边界、安全校验、预检与 OOXML 解析 |
| WASM 回归 | `tests/test_data_regressions.rs` / `test_options_regressions.rs` / `test_dom_regressions.rs` | `wasm-pack test --node` / `--headless --chrome` | 真实 `JsValue` / 选项校验 / 浏览器 DOM 提取 |
| 子包脚本回归 | `packages/scripts/*.test.mjs` | `node --test` | 6 子包发布准备脚本、Worker 下载校验、四大框架回归 |
| 浏览器 E2E | `e2e/tests/*.spec.ts` | Playwright（Chromium） | 真实下载内容校验、样式 XML、流式/Worker/预览示例回归 |
| 基准 | `benches/export_benchmarks.rs` | Criterion | 导出吞吐与体积 |

## 命名与组织

- 集成测试文件：`test_<领域>.rs`（放 `tests/`）
- 测试函数：`test_<模块>_<函数>_<场景>`
- 现有 Rust 测试文件：`lib_tests.rs` / `test_data_export.rs` / `test_excel_preview.rs` / `test_resource.rs` / `test_security.rs` / `test_streaming_export.rs` / `test_unified_api.rs` / `test_data_regressions.rs` / `test_options_regressions.rs` / `test_dom_regressions.rs`
- E2E 用例：`array-export` / `basic-export` / `benchmark` / `container-export` / `example-regressions` / `multi-sheet-export` / `style-export` / `tree-export` / `wasm-init`
- 禁止用硬编码 `waitForTimeout(...)` 充当 WASM/DOM 就绪等待，统一使用确定性的 DOM 状态或初始化日志断言

## 硬性要求

- 新功能必须覆盖四类输入：**正常输入、边界值、Unicode、恶意输入**；项目维持 100% 覆盖目标
- 仅 wasm32 安全的 `JsValue` 测试必须显式标记 `#[cfg(target_arch = "wasm32")]`
- `wasm-bindgen-test` 是 wasm 侧测试依赖；原生侧用它会在编译期报错
- `criterion` 必须留在 `cfg(not(target_arch = "wasm32"))` 段：
  它依赖 rayon，放进通用 `dev-dependencies` 会让整个 dev 依赖图无法为 wasm32 解析，
  连带 `#[cfg(target_arch = "wasm32")]` 测试块永远不被检查

## 常用命令

| 命令 | 作用 |
| ---- | ---- |
| `cargo test --locked` / `just test` | 原生单元与集成测试（默认入口） |
| `cargo test --test test_security` | 定向跑某个集成测试文件 |
| `cargo test test_flatten_tree` | 定向跑某个测试函数 |
| `just test-wasm` | Node 下运行真实 JS 数据与选项 WASM 回归测试 |
| `just test-dom` | Headless Chrome 下运行真实 DOM WASM 回归测试 |
| `cargo test --locked --target wasm32-unknown-unknown --no-run` | 验证 wasm32 测试目标可编译 |
| `node --test packages/scripts/*.test.mjs` | 子包发布准备与四大框架回归测试 |
| `just e2e` | 先 `just build` 再跑 Playwright（Chromium） |
| `just e2e-headed` | 同上，带浏览器界面 |
| `cargo bench --locked --bench export_benchmarks` | Criterion 基准（native only） |

E2E 依赖：Node.js 22+、pnpm 10+、Playwright、`basic-http-server`。

> 构建、发布与 CI 流程见 `14-build-release.md`。
