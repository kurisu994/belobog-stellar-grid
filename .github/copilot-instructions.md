# Copilot Instructions — belobog-stellar-grid

Rust WebAssembly 库，在浏览器端将 HTML 表格或 JS 数据导出为 CSV/XLSX 文件，并支持 Excel 在线预览。

**所有注释、文档、错误消息必须使用中文。** 变量/函数名使用英文。

## 命令

```bash
# 构建
wasm-pack build --target web          # 或 just build

# 测试
cargo test --locked                   # 全部原生单元与集成测试
cargo test --test lib_tests           # DOM 基础功能
cargo test --test test_data_export    # 纯数据/树形/合并/表头
cargo test --test test_resource       # 资源管理
cargo test --test test_unified_api    # 统一 API
cargo test --test test_security       # 安全测试（CSV 注入与文件名校验）
cargo test --test test_streaming_export # 流式导出逻辑
cargo test --test test_excel_preview  # Excel 预览与安全预检
just test-wasm                        # Node WASM 数据与选项回归测试
just test-dom                         # Headless Chrome DOM 回归测试
just e2e                              # Playwright 浏览器 E2E 测试
node --test packages/scripts/*.test.mjs # 子包发布与框架回归测试
cargo test -- test_flatten_tree       # 按名称过滤单个测试

# 检查
cargo clippy --locked --all-targets -- -D warnings
cargo fmt -- --check

# 发布
just build-packages                   # 按 types -> worker -> react/vue/svelte/solid 顺序构建 6 子包
just ci-release patch|minor|major     # CI 自动发布（推荐）
```

## 架构

`lib.rs` 仅做模块声明和重导出，不含业务逻辑。

三条数据通路：
- **DOM 模式** (`export_table`): `table_extractor/` 解析 HTML → `export_csv/xlsx` 生成文件
- **Data 模式** (`export_data`): `data_export/` 处理 JS 数据（二维数组 / 对象+列配置 / 树形结构 / 合并单元格）→ 同上
- **预览模式** (`parseExcelToHtml/Json`): `excel_preflight/` 安全预检 → `excel_reader/` 解析 Excel → `html_builder/` 生成 HTML 或 JSON

关键模块：
- `src/core/mod.rs` — 统一入口：`export_table`、`export_data`、`export_tables_xlsx`、`generate_data_bytes`、`parseExcelToHtml`、`parseExcelToJson`、`getExcelSheetList`（含选项解析子模块）
- `src/core/data_export/` — 核心算法：嵌套表头解析、树形拍平、合并单元格处理
- `src/core/table_extractor/` — DOM 提取，含容器查找与隐藏行列/跨行跨列合并处理
- `src/core/style/` — 三级样式体系（全局→列级→单元格）与颜色归一化
- `src/core/export_csv.rs` / `export_xlsx.rs` — 格式生成器（XLSX 一律 `write_string` 纯文本防注入）
- `src/core/excel_preflight/` — ZIP/OOXML 解压体积、共享字符串与真实坐标面积安全预检
- `src/core/excel_reader/` — Excel 解析核心（calamine 数据 + zip 样式维度 + 隐藏 Sheet/行/列检测 + 条件格式）
- `src/core/excel_style/` — OOXML 样式 → CSS 映射引擎（主题色、数字格式、边框、dxf 差异格式）
- `src/core/html_builder/` — HTML Table 拼装器（合并单元格 + XSS 净化）
- `src/batch_export.rs` / `batch_export_xlsx.rs` — 大数据量异步分批导出
- `src/streaming_export.rs` — 流式 CSV 导出（分块异步提取编码 + Blob 拼接）
- `src/validation.rs` — 文件名安全验证（`validate_filename` 返回 `Result<(), String>`，`prepare_download_filename` 校验并补齐扩展名）
- `src/resource.rs` — 统一下载入口（`trigger_bytes_download` / `trigger_blob_download`）与 Blob URL 生命周期（`UrlGuard` + `schedule_url_revoke`）

## 约束

1. **错误处理**：公开 WASM API 必须用 `Result<T, JsValue>`，生产代码严禁 `panic!` / `unwrap()` / `expect()`
2. **文件名验证**：创建任何 Blob/URL 之前必须先调用 `validate_filename()`（返回 `Result<(), String>`）/ `prepare_download_filename()`
3. **资源管理**：浏览器下载统一走 `resource::trigger_bytes_download` / `resource::trigger_blob_download`；`UrlGuard` 仅用于保护 `anchor.click()` 之前的异常提前退出，点击下载后必须将 URL 移交给 `schedule_url_revoke` 延迟 10 秒释放，避免下载竞态
4. **零拷贝**：参数优先 `&str`，WASM 边界除外
5. **中文错误**：`Err(JsValue::from_str("未找到文件"))` 而非英文
6. **新函数**：标记 `#[wasm_bindgen]`，在 `lib.rs` 中重导出，附中文文档注释
7. **wasm32 测试**：`JsValue::from_f64()` 等在非 wasm32 会 panic，须加 `#[cfg(target_arch = "wasm32")]`

## 测试

测试文件在 `tests/`、`e2e/tests/`、`packages/scripts/` 目录。Rust 集成测试命名规范：`test_<模块>_<函数>_<场景>`。

| 测试文件 | 测试内容 |
| -------- | -------- |
| `tests/lib_tests.rs` | DOM 基础功能 |
| `tests/test_data_export.rs` | 纯数据/树形/合并/表头 |
| `tests/test_streaming_export.rs` | 流式导出逻辑 |
| `tests/test_excel_preview.rs` | Excel 预览解析与预检安全 |
| `tests/test_resource.rs` | 资源管理 |
| `tests/test_unified_api.rs` | 统一 API 接口 |
| `tests/test_security.rs` | 安全测试（CSV 注入与文件名校验） |
| `tests/test_data_regressions.rs` / `test_options_regressions.rs` / `test_dom_regressions.rs` | WASM JS/选项/DOM 回归测试 |
| `e2e/tests/*.spec.ts` | Playwright Chromium 浏览器 E2E 测试 |
| `packages/scripts/*.test.mjs` | 子包发布准备与四大框架回归测试 |

新功能必须添加测试，覆盖：正常输入、边界值、Unicode、恶意输入。每次修改后运行 `cargo fmt -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked`。
