---
trigger: always_on
---

# AI 助手规则 - belobog-stellar-grid

## 模块结构

```
src/
├── lib.rs                 # 仅模块声明和重导出，无业务逻辑
├── validation.rs          # 文件名安全校验 (validate_filename -> Result<(), String> / prepare_download_filename)
├── resource.rs            # Blob URL 生命周期与统一下载入口 (UrlGuard + schedule_url_revoke + trigger_*_download)
├── core/
│   ├── mod.rs             # 统一 WASM API 入口与协调（含选项解析子模块）
│   ├── style/             # Excel 导出样式模块 (三级样式体系：全局→列级→单元格)
│   ├── data_export/       # [核心] 纯数据导出 (嵌套表头/合并/树形拍平)
│   ├── table_extractor/   # DOM 数据提取 (隐藏行列与跨行跨列合并处理)
│   ├── export_csv.rs      # CSV 格式生成
│   ├── export_xlsx.rs     # XLSX 格式生成 (多 Sheet、样式、冻结窗格、纯文本 write_string 写入)
│   ├── excel_preflight/   # ZIP / OOXML 解压体积与真实坐标面积安全预检
│   ├── excel_reader/      # Excel 解析核心 (calamine 数据 + zip 样式维度 + 隐藏 Sheet/行/列 + 条件格式)
│   ├── excel_style/       # OOXML 样式 → CSS 映射引擎 (含主题色/数字格式/dxf 差异格式)
│   └── html_builder/      # HTML Table 拼装器 (合并单元格 + XSS 防护)
├── batch_export.rs        # CSV 异步分批处理
├── batch_export_xlsx.rs   # XLSX 异步分批处理（单表/多表）
├── streaming_export.rs    # 流式 CSV 数据导出 (分块异步提取编码 + Blob 拼接)
└── utils.rs               # 辅助工具函数（CSV 注入转义、进度回调、事件循环让出）

packages/
├── types/                 # @bsg-export/types — 严格 TypeScript 类型定义
├── worker/                # @bsg-export/worker — Web Worker 导出封装
├── react/                 # @bsg-export/react — React Hook + 组件 + Excel 预览
├── vue/                   # @bsg-export/vue — Vue 3 Composable + 组件 + Excel 预览
├── svelte/                # @bsg-export/svelte — Svelte Store + 组件 + Excel 预览
├── solid/                 # @bsg-export/solid — Solid.js Primitive + 组件 + Excel 预览
└── scripts/               # 子包发布准备脚本与框架回归测试
```

## 核心约束

- **输入验证**: 文件名必须在创建任何 Blob/URL 之前通过 `validate_filename()`（返回 `Result<(), String>`）/ `prepare_download_filename()` 验证
- **错误处理**: 公开 WASM API 使用 `Result<T, JsValue>`，生产代码严禁 `panic!`、`unwrap()` 或 `expect()`
- **本地化**: 错误消息与注释必须使用中文
- **资源管理**: 所有浏览器下载统一走 `resource::trigger_bytes_download` / `resource::trigger_blob_download`；`UrlGuard` 仅保护 `anchor.click()` 之前的异常提前退出，点击下载后必须移交给 `schedule_url_revoke` 延迟 10 秒释放以避免下载竞态
- **引用传递**: 参数优先使用 `&str` 引用 (WASM 边界除外)
- **数据流**: DOM 模式走 `table_extractor`，Data 模式走 `data_export`，预览模式走 `excel_preflight` → `excel_reader` → `html_builder`
- **安全**: 禁止路径遍历、危险字符、控制字符（含 Bidi 覆盖符），CSV 转义公式注入，XLSX 一律 `write_string` 纯文本写入

## 发布流程

```bash
just ci-release patch/minor/major  # CI 自动发布 (推荐，含主包与 6 子包)
just bump patch/minor/major        # 手动升级版本
just dry-run                        # 发布前测试
just publish latest/beta/next      # 手动发布主包到 npm
just build-packages                 # 按顺序构建 6 个子包 (types/worker/react/vue/svelte/solid)
just publish-packages               # 按顺序发布 6 个子包到 npm
```

## CHANGELOG 规范

- **已发布版本限制**：有版本号的部分是已经发布的版本，**禁止**往里面添加新的变更日志。
- **新变更位置**：所有尚未发布的新增、修复、优化等变更日志，必须统一添加到 `## [Unreleased]` 栏目下。

## 测试

```bash
cargo test --locked                       # 运行全部原生单元与集成测试
cargo test --test lib_tests               # DOM 基础功能测试
cargo test --test test_data_export        # 纯数据/树形/合并/表头测试
cargo test --test test_resource           # 资源管理测试
cargo test --test test_unified_api        # 统一 API 测试
cargo test --test test_security           # 安全测试（CSV 注入与文件名校验）
cargo test --test test_streaming_export   # 流式导出逻辑测试
cargo test --test test_excel_preview      # Excel 预览解析与预检安全测试
just test-wasm                            # Node WASM 数据与选项回归测试
just test-dom                             # Headless Chrome DOM 回归测试
just e2e                                  # Playwright 浏览器 E2E 测试
node --test packages/scripts/*.test.mjs   # 子包发布与框架回归测试
cargo test -- test_flatten_tree           # 按名称过滤单个测试
```

## 重要路径

- **核心 API**: `src/core/mod.rs` - 统一入口
- **纯数据逻辑**: `src/core/data_export/` - 核心算法
- **DOM 提取**: `src/core/table_extractor/` - DOM 解析
- **样式系统**: `src/core/style/` - 三级样式体系
- **验证**: `src/validation.rs` - 文件名安全检查
- **下载与 URL 生命周期**: `src/resource.rs` - `UrlGuard` / `schedule_url_revoke` / `trigger_*_download`
- **CSV 导出**: `src/core/export_csv.rs` - 格式生成
- **XLSX 导出**: `src/core/export_xlsx.rs` - Excel 生成
- **Excel 预检**: `src/core/excel_preflight/` - ZIP/OOXML 安全预检
- **Excel 解析**: `src/core/excel_reader/` - calamine 解析核心
- **Excel 样式**: `src/core/excel_style/` - OOXML → CSS 映射
- **HTML 构建**: `src/core/html_builder/` - HTML Table 拼装
- **分批处理**: `src/batch_export.rs` 和 `src/batch_export_xlsx.rs`
- **流式导出**: `src/streaming_export.rs` - 分块异步提取编码
- **辅助工具**: `src/utils.rs` - 通用工具
- **类型定义**: `packages/types/src/index.ts` - 严格 TS 类型
- **Worker 封装**: `packages/worker/src/` - `ExportWorker` 与主线程下载安全校验
- **框架封装**: `packages/{react,vue,svelte,solid}/src/` - 导出、Worker 与 Excel 预览封装

## 关键设计原则

1. **简洁至上** - 职责清晰、模块化拆分，避免巨石文件
2. **安全第一** - 先验文件名再建 URL、优雅错误处理、中文消息
3. **模块化** - 清晰的职责分离 (DOM vs Data vs Excel 预览)
4. **性能优化** - 零拷贝 + 分批/流式异步 + 延迟释放资源
5. **全面测试** - 原生单测 + WASM 回归 + Playwright E2E + 框架回归全链路覆盖
6. **易用性强** - 中文错误提示、严格 TS 类型和简洁的 API
