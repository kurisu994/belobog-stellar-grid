# 当前任务 (main)

## 目标与结果

- 完成 `belobog-stellar-grid` **`v1.1.11`** 正式发布、代码与标签推送、npm 七包发布、GitHub Release 创建及 `gh-pages` / GitHub Pages 线上更新验收。
- 本版本包含：四域（`export-core`、`excel-preview`、`packages-fe`、`infra-docs`）全量审查修复与高内聚模块化拆分、`MITNC-1.0` 许可证切换、以及发版前排雷（移除 `justfile` `bump-core` 改写 `peerDependencies` 锁文件死锁）。
- 发布标签：`v1.1.11` 指向 `0c7b96f47671c641417074df63b64e2f5432b478`；后续 `main` 仅增加 CI Runner 适配提交 `7239696`（`browser-test` 固定 `ubuntu-24.04` 兼容 Playwright 1.58），未移动或篡改已发布标签。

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

## v1.1.11 发布、CI 与 gh-pages 验收结果（2026-12-26）

- **版本与标签**：
  - `0b3fe47`：修复 `justfile` `bump-core` 改写未发布 `peerDependencies` 引发 `--frozen-lockfile` 死锁，并同步 `examples/README.md` 版本号。
  - `0c7b96f`：`🔖 chore(release): 升级版本至 v1.1.11`（标签 `v1.1.11` 锁定于此提交）。
  - `7239696`：`🔧 ci(e2e): 固定浏览器测试 Runner 为 ubuntu-24.04 以兼容 Playwright`（因 `ubuntu-latest` 升级至 `ubuntu-26.04`，Playwright 1.58 暂不支持 26.04）。
- **远端 CI 与 npm 七包发布**：
  - `main` 门禁 CI `51889937867` 与固定 `v1.1.11` 标签补发 CI `51889963013` 均**全绿通过**（包含 Rust 1.85 MSRV、代码检查、WASM 与 Headless Chrome DOM 回归、`ubuntu-24.04` Playwright E2E、6 子包构建与 83 项脚本测试）。
  - `51889963013` 的 `publish-npm` job (`160430863582`) 一次性完成主包与 6 个 `@bsg-export/*` 子包的 `1.1.11` 发布；已逐一核验公开 npm registry 全部 7 个包 `1.1.11` 返回 HTTP 200 且许可证均为 `SEE LICENSE IN LICENSE`。
- **GitHub Release**：
  - <https://github.com/kurisu994/belobog-stellar-grid/releases/tag/v1.1.11> 已公开创建，附带绿色 CI `51889963013` 构建并经 `wasm-opt -Oz` 优化的 `.wasm` / `.js` / `.d.ts` 三个产物。
- **`gh-pages` 与 GitHub Pages**：
  - 标签触发的 `Benchmark` 工作流 `51889615661`（`Rust Benchmark`、`WASM 体积追踪`、`部署示例页面`）及 `pages-build-deployment` `51890187097` 均绿色成功。
  - `origin/gh-pages` 已自动更新至 `7eba7c8`（含基准提交 `770f6c8`，`dev/bench/` 历史数据完整保留）；已核验 `origin/gh-pages:pkg/package.json` 为 `1.1.11`、`origin/gh-pages:examples/cdn-export.html` 为 `@1.1.11`。
  - 绿色 CI `wasm-package` 与 `origin/gh-pages:pkg/belobog_stellar_grid_bg.wasm` 的 SHA-256 比特级一致：`e4ee5deb85f87ea7c52173c0b7f2c40a91ce1d367c6d90f83181efdcf76ac7ed`。

## 当前阻塞与下一步

1. **当前无阻塞**：`v1.1.11` 的 `main` 分支、标签、npm 7 包、GitHub Release 与 `gh-pages` / GitHub Pages 均已全部发布并验收完毕。
2. 后续可在升级支持 `ubuntu-26.04` 的 `@playwright/test` 版本后，再评估是否将 `ci.yml` 中 `browser-test` 放回 `ubuntu-latest`。

## 未排期事项

- 评估本机升级 pnpm v12 后是否为 `packages/vue` 配置 `esbuild` 构建审批或统一 workspace 策略。
- 补充大数据量端到端基准追踪。
- 如接入 Codex / OpenCode，再按平台规范补装记忆银行注入 hook。
