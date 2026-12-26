# 当前任务 (main)

## 目标与结果

- 完成 `belobog-stellar-grid` 全仓库四域（`export-core`、`excel-preview`、`packages-fe`、`infra-docs`）全量审查修复、高内聚模块化拆分与全链路集成验收。
- 所有改动已按独占白名单审查并通过 `git cherry-pick` 零冲突合入本地 `main`（均位于 `51775c9` 许可证切换提交之上），全链路静态检查、Rust 原生/WASM 测试、WASM 构建、六大前端子包构建与脚本回归、以及 Chromium Playwright 全量 E2E 全部通过。
- 前置里程碑：`1.1.10` 的 GitHub Release、Pages 与七个 npm 包发布均已完成；`51775c9` 已完成许可证由 `MIT OR Apache-2.0` 切换为 `MITNC-1.0`。

## 合入记录（本地 main）

| 序号 | 域 | 合入提交（main） | 核心内容 |
| ---- | -- | ---------------- | -------- |
| 1 | `infra-docs` | `81a61e1` + `b5a6588` | `justfile`/CI 日常门禁与 `wasm-opt -Oz`、示例页修复、E2E 去 `waitForTimeout` 与新增回归（含弹窗死锁与隐藏开关定位增量修复）、文档及 `memory-bank/` 共识纠偏、清理旧脚手架 |
| 2 | `packages-fe` | `e314f3a` | `@bsg-export/worker` 文件名校验与视图归一化、四框架复用 Worker 与卸载/并发/SSR/Solid Signal/预览代际竞态修复、`@bsg-export/types` 补全与 `prepare-publish.mjs` 加固 |
| 3 | `export-core` | `a1b0e25` | DOM 隐藏行列跨行/跨列与 $O(\text{cells})$ 可见性上下文、JS 稀疏数组/`is_array`/列宽/包装格/防重叠合并、XLSX 100% 进度（保留纯文本 `write_string` 契约）、颜色/CSV 注入/文件名/`UrlGuard`/真分块流式导出、模块化拆分与测试去水 |
| 4 | `excel-preview` | `b75114f` | `quick-xml 0.37 -> 0.39` 消除双版本、封堵非 `PK` 前导字节/ODS 重复展开/`GeneralRef`/`uniqueCount` 绕过、跨边界合并投影与 0-based `mergedCells`、OOXML 样式/维度/格式化修复、模块化拆分与测试补强 |

## 模块化结构现状

- Rust 源码共 40 个 `.rs` 文件（32 个生产源码文件 + 8 个独立 `tests.rs` 单测子模块，共 13,597 行）。
- 全部 32 个生产源码文件均 ≤582 行（最大 `src/core/excel_style/parser.rs` 582 行，其余 31 个 ≤516 行），生产路径零 `unwrap()`/`expect()`/`panic!()`：
  - `src/core/mod.rs`（331 行）+ `src/core/options.rs`（277 行）
  - `src/core/data_export/{mod,columns,rows,tests}.rs`
  - `src/core/table_extractor/{mod,row_processor,span,tests}.rs`
  - `src/core/style/{mod,parser,tests}.rs`
  - `src/core/excel_preflight/{mod,ods,sheet_scan,tests}.rs`
  - `src/core/excel_reader/{mod,sheet_xml,conditional_format,merge_grid,types,tests}.rs`
  - `src/core/excel_style/{mod,parser,number_format,datetime_format,color,tests}.rs`
  - `src/core/html_builder/{mod,tests}.rs`

## 全链路验证结果（2026-12-26 实测）

- **Rust 静态门禁**：`cargo fmt -- --check` 通过；`cargo clippy --locked --all-targets -- -D warnings` 0 错误、0 警告。
- **Rust 原生测试**：`cargo test --locked` **174 passed, 0 failed**（`lib` 146 + `lib_tests` 8 + `test_data_export` 6 + `test_unified_api` 4 + `test_security` 4 + `test_excel_preview` 3 + `test_streaming_export` 2 + `test_resource` 1；已清理原有不调用库函数的空壳测试）。
- **Rust WASM 编译与 Node 回归**：
  - `cargo test --locked --target wasm32-unknown-unknown --no-run` 全部 11 个测试目标编译通过（含 `test_dom_regressions`、`test_excel_preview`）。
  - `just test-wasm` **28 passed, 0 failed**（`lib` 6 + `test_data_regressions` 17 + `test_options_regressions` 5）；其余 Node WASM 集成测试 **9 passed, 0 failed**（`test_data_export` 1 + `test_excel_preview` 2 + `test_resource` 1 + `test_streaming_export` 5），合计 **37 passed, 0 failed**。
  - 本机未安装 `chromedriver`，未直接执行 `just test-dom`（wasm32 编译已验证，浏览器行为由 Playwright 覆盖，CI 将运行真实 Headless Chrome DOM 回归）。
- **依赖重复校验**：`cargo tree -d` 确认 `quick-xml` 双版本已彻底消除（仅余上游传递依赖 `syn`、`zip`）。
- **WASM 核心包构建**：`just build` 成功（含 `wasm-opt` 优化），`pkg/belobog_stellar_grid_bg.wasm` 体积 `2,045,667` 字节（~1.95 MiB < 2 MiB）；`pkg/belobog_stellar_grid.d.ts` 确认 `parseExcelToHtml` / `parseExcelToJson` 签名已为 `options?: any | null`。
- **六大前端子包构建与脚本回归**：
  - 按 `types -> worker -> react -> vue -> svelte -> solid` 顺序 6 子包构建全部 0 错误通过（注：本机使用 pnpm `12.30.1`，因 v12 默认 `strictDepBuilds: true` 对 `packages/vue` 的 `esbuild@0.25.12` 报错，验证时使用 `pnpm_config_strict_dep_builds=false just build-packages` 并清理自动生成的未跟踪 `packages/vue/pnpm-workspace.yaml`；CI 固定 pnpm 10 无此影响）。
  - `node --test packages/scripts/prepare-publish.test.mjs packages/scripts/framework-regressions.test.mjs`：**83 passed, 0 failed**。
- **浏览器全量 E2E**：`PLAYWRIGHT_HTML_OPEN=never just e2e`（Chromium）**69 passed, 0 failed**（14.7s），覆盖新增的流式 CSV、Worker XLSX、进度条失败恢复、样式 `xl/styles.xml` 校验、Excel 预览隐藏表默认不曝光与 JSON `maxRows` 截断及全部既有场景。

## 当前阻塞与下一步

1. **当前无阻塞**：全部变更已提交至本地 `main` 分支（未执行 `git push`），等待用户检视后决定推送或规划下一版本（如 `1.1.11` / `1.2.0`）发布。
2. 推送到 GitHub 后，新版 `ci.yml` 将在 `main` 上自动运行完整门禁（含 Rust 1.85 MSRV 与 Headless Chrome `test_dom_regressions`），且不会触发 npm/Release 发布。

## 未排期事项

- 评估本机升级 pnpm v12 后是否为 `packages/vue` 配置 `esbuild` 构建审批或统一 workspace 策略。
- 补充大数据量端到端基准追踪。
- 如接入 Codex / OpenCode，再按平台规范补装记忆银行注入 hook。
