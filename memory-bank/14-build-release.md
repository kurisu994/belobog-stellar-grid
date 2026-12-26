---
name: 14-build-release
description: 工具链、依赖版本、编译配置、构建发布命令与 CI 流程
paths:
  - "justfile"
  - "Cargo.toml"
  - ".cargo/config.toml"
  - ".github/workflows/**"
  - "packages/**"
  - "packages/scripts/**"
---

# 构建与发布 (Build & Release)

> 改依赖、`justfile`、子包或 CI 前先读这里。以下均为仓库实际文件的事实快照。

## 工具链

| 项 | 值 | 来源 |
| -- | -- | ---- |
| Rust edition | 2024 | `Cargo.toml` |
| rust-version | 1.85.0 | `Cargo.toml` |
| crate-type | `cdylib`, `rlib` | `Cargo.toml` |
| 构建工具 | `wasm-pack`（`--target web`） | `justfile` |
| 体积优化 | `wasm-opt -Oz`（binaryen） | `justfile optimize`, `.github/workflows/ci.yml` |
| 本地服务器 | `basic-http-server` | `justfile dev` |
| E2E | Playwright（Chromium，Node 22+ / pnpm 10+） | `justfile e2e`, `e2e/` |
| CI 验证栈 | Node 22 + pnpm 10 + Playwright Chromium + `basic-http-server` + `wasm-pack test`（Node & Headless Chrome）+ `binaryen`（`wasm-opt -Oz`） | `.github/workflows/ci.yml` |

## Rust 依赖

| crate | 版本 | 用途 |
| ----- | ---- | ---- |
| `wasm-bindgen` | 0.2.106 | JS 互操作 |
| `wasm-bindgen-futures` | 0.4 | async → Promise |
| `web-sys` | 0.3.83 | DOM / Blob / URL |
| `js-sys` | 0.3.83 | JS 内建类型 |
| `csv` | 1.4.0 | CSV 编码 |
| `rust_xlsxwriter` | 0.69.0（feature `wasm`） | XLSX 写入 |
| `calamine` | 0.34 | Excel 解析（预览） |
| `zip` | 2（`default-features = false`, `deflate`） | xlsx 解包 |
| `quick-xml` | 0.39 | OOXML 解析（与 `calamine 0.34` 对齐单版本） |
| `serde` / `serde_json` | 1 | JSON 输出 |
| `console_error_panic_hook` | 0.1.7（默认 feature） | panic 可读化 |

**dev-dependencies**

| crate | 版本 | 备注 |
| ----- | ---- | ---- |
| `wasm-bindgen-test` | 0.3.56 | — |
| `criterion` | 0.5 | 仅 `cfg(not(target_arch = "wasm32"))`，因依赖 rayon 无法编译到 wasm32 |

## 编译配置

`.cargo/config.toml`：

```toml
[target.wasm32-unknown-unknown]
runner = "wasm-bindgen-test-runner"

[profile.release]
lto = true
opt-level = "z"
codegen-units = 1
```

> 注意：release **未开启** `overflow-checks`，因此上限判断必须用 `checked_mul` / `checked_add` 等显式检查。

## justfile 命令

| 命令 | 作用 |
| ---- | ---- |
| `just check-tools` | 检查 wasm-pack / basic-http-server / wasm-opt / cargo-set-version |
| `just build` | `wasm-pack build --target web --out-dir pkg` |
| `just dev` | 构建后启动本地静态服务器 |
| `just fmt` / `just lint` / `just check` | `cargo fmt` / `cargo clippy --locked --all-targets -- -D warnings` / 两者 |
| `just test` | `cargo test --locked` |
| `just test-wasm` / `just test-dom` | Node / Headless Chrome 的 `wasm-pack test` 回归 |
| `just e2e` / `just e2e-headed` | 构建后跑 Playwright（Chromium） |
| `just optimize` | `wasm-opt -Oz` |
| `just build-packages` | 按 `types -> worker -> react -> vue -> svelte -> solid` 顺序构建 6 个 TS 子包 |
| `just publish-packages` | 通过 `packages/scripts/prepare-publish.mjs` 准备发布目录并按依赖顺序发布 6 子包 |
| `just ci-release <level>` | 升级版本、校验后提交中文 `🔖 chore(release): 升级版本至 v<new>` 并推送标签触发 CI |
| `cargo bench --locked --bench export_benchmarks` | Criterion 基准 |
| `cargo check --locked --target wasm32-unknown-unknown` | 验证 wasm 目标可编译 |

## TypeScript 子包

全部位于 `packages/`，版本与主库保持一致（当前 `1.1.11`），构建与发布顺序固定为 `types -> worker -> react -> vue -> svelte -> solid`（框架包复用 `@bsg-export/worker`）：

| 包名 | 说明 |
| ---- | ---- |
| `@bsg-export/types` | 共享类型定义（`CellStyle`、`Column`、`MergeCellValue`、`SheetInfo`、`ParsedWorkbook` 等） |
| `@bsg-export/worker` | Web Worker 封装（含主线程下载文件名安全校验） |
| `@bsg-export/react` | React 封装（导出、Worker、Excel 预览） |
| `@bsg-export/vue` | Vue 3 封装（导出、Worker、Excel 预览） |
| `@bsg-export/svelte` | Svelte 封装（导出、Worker、Excel 预览，含 SSR 守卫） |
| `@bsg-export/solid` | Solid.js 封装（导出、Worker、Excel 预览） |

发版流程由 `justfile` 的 `bump-core` 统一驱动，它会同步并校验生效：

1. `Cargo.toml` 与 `Cargo.lock` 版本（`cargo set-version --bump`）
2. `README.md` 中的 `version-` 徽章与 `belobog-stellar-grid@<version>` CDN 链接
3. `examples/cdn-export.html` 与 `examples/README.md` 中的 `belobog-stellar-grid@<version>` CDN 链接
4. 6 个 `packages/*/package.json` 的 `version`（5 个子包的 `peerDependencies["belobog-stellar-grid"]` 保持最低兼容基线 `>=1.1.10`，不随补丁版本改写以避免触发 `pnpm-lock.yaml` 冲突）
5. `CHANGELOG.md`：`## [Unreleased]` 下插入 `## [新版本] - 日期`

`ci-release` 取消发布或无 TTY（且未设 `CI=true`）时会完整回滚以上全部文件。

## CI

`.github/workflows/`（顶层均遵循最小权限 `permissions: contents: read`，仅写操作 job 局部声明 `contents: write`）：

- `ci.yml` — 支持 `push`（`main` 分支与 `v*` 标签）、`pull_request` 及 `workflow_dispatch`：
  - 日常 `main` 推送与 PR 仅运行门禁（`fmt`/`clippy`/`cargo test`、MSRV 1.85、`wasm-pack test` Node & Chrome DOM 回归、`wasm-pack build` + `wasm-opt -Oz` + 2 MiB 体积检查、Playwright E2E、6 子包构建及 `packages/scripts/*.test.mjs` 回归），**绝不触发 npm 发布或 GitHub Release**；
  - 仅在 `v*` 标签推送或 `workflow_dispatch` 显式传入非空 `release_tag` 时发布 npm（主包 + 6 子包按 `types -> worker -> 框架包` 顺序），仅 `v*` 标签推送创建 GitHub Release。
- `benchmark.yml` — `v*` 标签触发，含 `--locked` Criterion 基准、`wasm-opt -Oz` 后的 WASM 体积追踪（与 `ci.yml` 统一 2 MiB = `2,097,152` 字节阈值）、示例页部署到 GitHub Pages。

> 测试分层与本地测试命令见 `13-testing.md`；依赖升级与安全审计规范见 `~/develop/Agent/rules/dependencies.md`。
